//! Desktop extension support (Windows/macOS/Linux only — Android has no
//! extension runtime by platform design and Ruzt does not fake one there).
//!
//! Per-platform reality (wry 0.57):
//! - Windows: WebView2 *native* extensions —
//!   `WebViewBuilderExtWindows::with_browser_extensions_enabled(true)` +
//!   `with_extensions_path(<dir>)` (unpacked extension per subfolder).
//!   Requires WebView2 Runtime ≥ 120.0.2210.55.
//! - macOS / Linux: **Ruzt Extension Runtime** (built here, same injection
//!   approach as the Search reference's extension shims): manifest
//!   `content_scripts` are injected as engine user scripts when their
//!   match patterns apply, and a `chrome.*` subset (`storage.local/session`,
//!   `tabs.query/get/create`) is bridged
//!   from JS to Rust over IPC. Background pages/service workers are NOT
//!   supported in this runtime — documented, never faked.
//! - All: background/service-worker execution, `webRequest` blocking and
//!   native-message hosts remain unsupported in the injected runtime.

use std::path::PathBuf;

/// Per-OS extensions directory (unpacked extensions live here, one
/// subfolder per extension). Override with `RUZT_EXTENSIONS_DIR`.
pub fn extensions_dir() -> PathBuf {
    if let Ok(v) = std::env::var("RUZT_EXTENSIONS_DIR") {
        if !v.trim().is_empty() {
            return PathBuf::from(v);
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("Ruzt").join("extensions");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join("Library/Application Support/Ruzt/extensions");
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            if !xdg.is_empty() {
                return PathBuf::from(xdg).join("ruzt/extensions");
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(".local/share/ruzt/extensions");
        }
    }
    PathBuf::from("ruzt-extensions")
}

fn storage_dir() -> PathBuf {
    extensions_dir().join("storage")
}

#[cfg(any(not(target_os = "windows"), test))]
#[derive(Clone, Debug, Default)]
pub struct ContentScript {
    pub matches: Vec<String>,
    pub js: Vec<String>,
    pub css: Vec<String>,
    pub exclude_matches: Vec<String>,
    pub run_at: String,
}

#[derive(Clone, Debug)]
pub struct ExtensionInfo {
    pub dir_name: String,
    #[cfg(not(target_os = "windows"))]
    pub path: PathBuf,
    pub manifest_name: Option<String>,
    pub manifest_version: Option<String>,
    #[cfg(any(not(target_os = "windows"), test))]
    pub content_scripts: Vec<ContentScript>,
    pub script_count: usize,
    /// Declared background entry (service_worker or page), if any.
    /// Presence is reported; execution is unsupported in this runtime.
    pub background: Option<String>,
}

/// Discover unpacked extensions: immediate subdirectories containing a
/// `manifest.json`. Sorted by directory name for deterministic output.
pub fn discover_extensions(dir: &std::path::Path) -> Vec<ExtensionInfo> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<ExtensionInfo> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .filter(|p| p.join("manifest.json").is_file())
        .map(parse_extension_dir)
        .collect();
    out.sort_by(|a, b| a.dir_name.cmp(&b.dir_name));
    out
}

fn parse_extension_dir(path: PathBuf) -> ExtensionInfo {
    let dir_name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let manifest_text = std::fs::read_to_string(path.join("manifest.json")).unwrap_or_default();
    let manifest: serde_json::Value =
        serde_json::from_str(&manifest_text).unwrap_or(serde_json::Value::Null);
    let get_str = |key: &str| {
        manifest
            .get(key)
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
    };
    let scripts = manifest.get("content_scripts").and_then(|v| v.as_array());
    #[cfg(any(not(target_os = "windows"), test))]
    let content_scripts = scripts
        .into_iter()
        .flatten()
        .map(|entry| {
            let paths = |key: &str| {
                entry
                    .get(key)
                    .and_then(|v| v.as_array())
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            };
            ContentScript {
                matches: paths("matches"),
                js: paths("js"),
                css: paths("css"),
                exclude_matches: paths("exclude_matches"),
                run_at: entry
                    .get("run_at")
                    .and_then(|v| v.as_str())
                    .unwrap_or("document_idle")
                    .into(),
            }
        })
        .collect();
    let background = manifest
        .get("background")
        .and_then(|b| {
            b.get("service_worker")
                .and_then(|v| v.as_str())
                .or_else(|| b.get("page").and_then(|v| v.as_str()))
        })
        .map(|s| s.to_string());
    ExtensionInfo {
        dir_name,
        #[cfg(not(target_os = "windows"))]
        path,
        manifest_name: get_str("name"),
        manifest_version: get_str("version"),
        #[cfg(any(not(target_os = "windows"), test))]
        content_scripts,
        script_count: scripts.map_or(0, Vec::len),
        background,
    }
}

#[cfg(any(not(target_os = "windows"), test))]
fn escape_regex(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if matches!(
            c,
            '.' | '+' | '(' | ')' | '[' | ']' | '{' | '}' | '^' | '$' | '?' | '|' | '\\' | '*'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Convert a Chrome match pattern to an anchored JS RegExp source.
/// Returns None for patterns we cannot translate (no `://`).
#[cfg(any(not(target_os = "windows"), test))]
pub fn pattern_to_regex(pattern: &str) -> Option<String> {
    let p = pattern.trim();
    if p == "<all_urls>" {
        return Some("^https?://.*$".to_string());
    }
    let (scheme, rest) = p.split_once("://")?;
    let scheme_re = if scheme == "*" {
        "https?".to_string()
    } else {
        escape_regex(scheme)
    };
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/*"),
    };
    let host_re = if host == "*" {
        "[^/]*".to_string()
    } else if let Some(suffix) = host.strip_prefix("*.") {
        format!(
            "(?:[^/]+\\.)?{}",
            suffix
                .split('.')
                .map(escape_regex)
                .collect::<Vec<_>>()
                .join("\\.")
        )
    } else {
        host.split('.')
            .map(|label| {
                if label == "*" {
                    "[^.]*".to_string()
                } else {
                    escape_regex(label)
                }
            })
            .collect::<Vec<_>>()
            .join("\\.")
    };
    let path_re = escape_regex(path).replace("\\*", ".*");
    Some(format!("^{scheme_re}://{host_re}{path_re}$"))
}

/// Initialization scripts for all extensions: every content script is
/// registered on every tab, wrapped in a `location.href` guard built
/// from its match patterns. Selecting scripts by the tab's *creation*
/// URL (the previous approach) meant extensions never ran after
/// in-tab navigation; the guard makes them apply per navigation.
#[cfg(not(target_os = "windows"))]
pub fn injected_scripts(ext: &ExtensionInfo, key: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(root) = ext.path.canonicalize() else {
        return out;
    };
    for cs in &ext.content_scripts {
        let regexes: Vec<String> = cs
            .matches
            .iter()
            .filter_map(|m| pattern_to_regex(m))
            .collect();
        if regexes.is_empty() {
            continue;
        }
        let Some(exclusions) = cs
            .exclude_matches
            .iter()
            .map(|m| pattern_to_regex(m))
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        let read_files = |paths: &[String]| {
            let mut out = String::new();
            for file in paths {
                let path = root.join(file).canonicalize().ok()?;
                if !path.starts_with(&root) || !path.is_file() {
                    return None;
                }
                out.push_str(&std::fs::read_to_string(path).ok()?);
                out.push('\n');
            }
            Some(out)
        };
        let (Some(src), Some(css)) = (read_files(&cs.js), read_files(&cs.css)) else {
            continue;
        };
        if src.is_empty() && css.is_empty() {
            continue;
        }
        let guard = crate::js_str(&regexes.join("|"));
        let mut wrapped = format!("(function(){{if(!/^https?:$/.test(location.protocol)||!new RegExp({guard}).test(location.href))return;");
        if !exclusions.is_empty() {
            wrapped.push_str(&format!(
                "if(new RegExp({}).test(location.href))return;",
                crate::js_str(&exclusions.join("|"))
            ));
        }
        if !css.is_empty() {
            wrapped.push_str(&format!("{{const apply=()=>{{const style=document.createElement('style');style.textContent={};document.documentElement.append(style)}};if(document.documentElement)apply();else document.addEventListener('DOMContentLoaded',apply,{{once:true}});}}",crate::js_str(&css)));
        }
        if !src.is_empty() {
            let shim = include_str!("../assets/extension_shim.js");
            wrapped.push_str(&format!(
                "const chrome=({shim})({},{});const run=function(){{\n",
                crate::js_str(key),
                crate::js_str(&ext.dir_name)
            ));
            wrapped.push_str(&src);
            wrapped.push_str("\n};");
            wrapped.push_str(match cs.run_at.as_str() {
                "document_start" => "run();",
                "document_end" => "if(document.readyState!=='loading')run();else document.addEventListener('DOMContentLoaded',run,{once:true});",
                _ => "if(document.readyState!=='loading')setTimeout(run,0);else document.addEventListener('DOMContentLoaded',()=>setTimeout(run,0),{once:true});",
            });
        }
        wrapped.push_str("})();");
        out.push(wrapped);
    }
    out
}

// ------------------------------------------------------- CRX install-by-ID

/// Chrome Web Store extension IDs are 32 letters in a-p.
pub fn valid_ext_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b))
}

fn u32le(b: &[u8], off: usize) -> Option<usize> {
    b.get(off..off + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize)
}

/// Offset of the ZIP payload inside a CRX2/CRX3 file (or a raw ZIP).
pub fn crx_zip_offset(bytes: &[u8]) -> Result<usize, String> {
    if bytes.starts_with(b"PK\x03\x04") {
        return Ok(0);
    }
    if !bytes.starts_with(b"Cr24") || bytes.len() < 12 {
        return Err("not a CRX file".to_string());
    }
    let version = u32le(bytes, 4).ok_or("truncated CRX header")?;
    if version == 2 {
        let key_len = u32le(bytes, 8).ok_or("truncated CRX header")?;
        let sig_len = u32le(bytes, 12).ok_or("truncated CRX header")?;
        let off = 16usize
            .checked_add(key_len)
            .and_then(|o| o.checked_add(sig_len))
            .ok_or("CRX header overflow")?;
        if off > bytes.len() {
            return Err("CRX header beyond end of file".to_string());
        }
        Ok(off)
    } else if version == 3 {
        let hdr_len = u32le(bytes, 8).ok_or("truncated CRX header")?;
        let off = 12usize.checked_add(hdr_len).ok_or("CRX header overflow")?;
        if off > bytes.len() {
            return Err("CRX header beyond end of file".to_string());
        }
        Ok(off)
    } else {
        Err(format!("unsupported CRX version {version}"))
    }
}

fn find_eocd(data: &[u8]) -> Option<usize> {
    // End Of Central Directory: sig PK\x05\x06, last 64KiB + 22.
    if data.len() < 22 {
        return None;
    }
    let start = data.len() - 22 - 65536.min(data.len().saturating_sub(22));
    let mut i = data.len() - 22;
    loop {
        if data[i..i + 4] == [0x50, 0x4b, 0x05, 0x06] {
            return Some(i);
        }
        if i == start {
            return None;
        }
        i -= 1;
    }
}

/// Extract a ZIP archive (stored/deflated entries, central-directory
/// driven) into `dest`. Guards: no absolute or `..` entry paths, entry
/// count and total-size caps. Returns the number of files written.
pub fn extract_zip(data: &[u8], dest: &std::path::Path) -> Result<usize, String> {
    use std::io::Read as _;
    let eocd = find_eocd(data).ok_or("ZIP end-of-central-directory not found")?;
    let total = data
        .get(eocd + 10..eocd + 12)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .ok_or("truncated ZIP")? as usize;
    let cd_off = u32le(data, eocd + 16).ok_or("truncated ZIP")?;
    const MAX_ENTRIES: usize = 2000;
    const MAX_TOTAL: u64 = 100 * 1024 * 1024;
    if total > MAX_ENTRIES {
        return Err(format!("too many ZIP entries ({total})"));
    }
    let mut pos = cd_off;
    let mut written = 0usize;
    let mut total_out: u64 = 0;
    for _ in 0..total {
        let header = data
            .get(pos..pos + 46)
            .ok_or("truncated ZIP entry header")?;
        if header[..4] != [0x50, 0x4b, 0x01, 0x02] {
            return Err("corrupt ZIP central directory".to_string());
        }
        let method = u16::from_le_bytes([header[10], header[11]]);
        let comp_size = u32le(header, 20).ok_or("truncated ZIP entry")?;
        let name_len = u16::from_le_bytes([header[28], header[29]]) as usize;
        let extra_len = u16::from_le_bytes([header[30], header[31]]) as usize;
        let comment_len = u16::from_le_bytes([header[32], header[33]]) as usize;
        let local_off = u32le(header, 42).ok_or("truncated ZIP entry")?;
        let name_bytes = data
            .get(pos + 46..pos + 46 + name_len)
            .ok_or("truncated ZIP entry name")?;
        let name = String::from_utf8_lossy(name_bytes).into_owned();
        pos += 46 + name_len + extra_len + comment_len;
        // Path safety: entry must stay inside dest.
        if name.is_empty()
            || name.starts_with('/')
            || name.contains('\\')
            || name.contains(':')
            || name.split('/').any(|c| c == ".." || c == ".")
        {
            return Err(format!("unsafe ZIP entry path: {name}"));
        }
        let out_path = dest.join(&name);
        if name.ends_with('/') {
            std::fs::create_dir_all(&out_path)
                .map_err(|e| format!("cannot create directory for {name}: {e}"))?;
            continue;
        }
        let local = data
            .get(local_off..local_off + 30)
            .ok_or("truncated ZIP local header")?;
        if local[..4] != [0x50, 0x4b, 0x03, 0x04] {
            return Err("corrupt ZIP local header".to_string());
        }
        let l_name_len = u16::from_le_bytes([local[26], local[27]]) as usize;
        let l_extra_len = u16::from_le_bytes([local[28], local[29]]) as usize;
        let data_start = local_off + 30 + l_name_len + l_extra_len;
        let comp = data
            .get(data_start..data_start + comp_size)
            .ok_or("truncated ZIP entry data")?;
        let plain = match method {
            0 => std::borrow::Cow::Borrowed(comp),
            8 => {
                let mut plain = Vec::new();
                flate2::read::DeflateDecoder::new(comp)
                    .take(MAX_TOTAL - total_out + 1)
                    .read_to_end(&mut plain)
                    .map_err(|e| format!("deflate failed for {name}: {e}"))?;
                std::borrow::Cow::Owned(plain)
            }
            _ => return Err(format!("unsupported ZIP compression method {method}")),
        };
        total_out += plain.len() as u64;
        if total_out > MAX_TOTAL {
            return Err("extension exceeds 100 MiB extracted size cap".to_string());
        }
        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create directory for {name}: {e}"))?;
        }
        std::fs::write(&out_path, plain.as_ref())
            .map_err(|e| format!("cannot write {name}: {e}"))?;
        written += 1;
    }
    Ok(written)
}

/// Download a CRX from the Chrome Web Store update service
/// (Omaha `update2/crx` redirect endpoint) by extension ID.
pub fn fetch_crx(id: &str) -> Result<Vec<u8>, String> {
    use std::io::Read as _;
    if !valid_ext_id(id) {
        return Err("invalid extension ID (32 letters a-p)".to_string());
    }
    let url = format!(
        "https://clients2.google.com/service/update2/crx?response=redirect&prodversion=120.0.6099.56&acceptformat=crx3&x=id%3D{id}%26installsource%3Dondemand%26uc"
    );
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(60)))
        .build()
        .new_agent();
    let resp = agent
        .get(&url)
        .header(
            "User-Agent",
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36",
        )
        .call()
        .map_err(|e| format!("download failed: {e}"))?;
    let status = resp.status().as_u16();
    let mut buf = Vec::new();
    resp.into_body()
        .into_reader()
        .take(64 * 1024 * 1024 + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("download read failed: {e}"))?;
    if buf.len() > 64 * 1024 * 1024 {
        return Err("extension download exceeds 64 MiB cap".to_string());
    }
    if buf.is_empty() {
        return Err(format!(
            "Chrome Web Store update service returned no download (HTTP {status}); \
             it can be unavailable from some networks. Download the CRX from the \
             store page, unzip it, and put its folder in the extensions folder instead"
        ));
    }
    if !buf.starts_with(b"Cr24") && !buf.starts_with(b"PK\x03\x04") {
        return Err(format!(
            "unexpected response from the update service (HTTP {status})"
        ));
    }
    Ok(buf)
}

/// Install into a private staging directory before replacing a live install.
pub fn install_crx_bytes(bytes: &[u8], id: &str) -> Result<(usize, String), String> {
    if !valid_ext_id(id) {
        return Err("invalid extension ID (32 letters a-p)".to_string());
    }
    let off = crx_zip_offset(bytes)?;
    let root = extensions_dir();
    let dest = root.join(id);
    let mut staging_name = root
        .file_name()
        .ok_or("extensions directory must have a name")?
        .to_os_string();
    staging_name.push(".staging");
    let staging = root.with_file_name(staging_name);
    let stage = staging.join(id);
    let backup = staging.join(format!("{id}.backup"));
    std::fs::create_dir_all(&root).map_err(|e| format!("cannot create extensions folder: {e}"))?;
    std::fs::create_dir_all(&staging)
        .map_err(|e| format!("cannot create extension staging area: {e}"))?;
    std::fs::create_dir(&stage).map_err(|e| format!("cannot stage extension: {e}"))?;
    let result = (|| {
        let count = extract_zip(&bytes[off..], &stage)?;
        let manifest_text = std::fs::read_to_string(stage.join("manifest.json"))
            .map_err(|e| format!("cannot read extension manifest: {e}"))?;
        let manifest: serde_json::Value = serde_json::from_str(&manifest_text)
            .map_err(|e| format!("invalid extension manifest: {e}"))?;
        let name = manifest
            .get("name")
            .and_then(|v| v.as_str())
            .filter(|name| !name.is_empty())
            .ok_or("extension manifest has no name")?;
        if backup.exists() {
            return Err(format!(
                "recover previous install from {} first",
                backup.display()
            ));
        }
        let replacing = dest.exists();
        if replacing {
            std::fs::rename(&dest, &backup)
                .map_err(|e| format!("cannot back up extension: {e}"))?;
        }
        if let Err(err) = std::fs::rename(&stage, &dest) {
            if replacing {
                std::fs::rename(&backup, &dest).map_err(|rollback| {
                    format!(
                        "cannot install ({err}) or restore ({rollback}); previous files kept at {}",
                        backup.display()
                    )
                })?;
            }
            return Err(format!("cannot install extension: {err}"));
        }
        if replacing {
            if let Err(err) = std::fs::remove_dir_all(&backup) {
                eprintln!(
                    "failed to remove replaced extension backup {}: {err}",
                    backup.display()
                );
            }
        }
        Ok((count, name.to_owned()))
    })();
    if result.is_err() {
        if let Err(err) = std::fs::remove_dir_all(&stage) {
            eprintln!(
                "failed to clean extension staging directory {}: {err}",
                stage.display()
            );
        }
    }
    result
}

// ---------------------------------------------------------------- storage

fn sanitize_id(id: &str) -> std::borrow::Cow<'_, str> {
    if id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return id.into();
    }
    // Keep regular extension IDs readable, encode unusual folder names without collisions.
    use base64::Engine as _;
    format!(
        "~{}",
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(id)
    )
    .into()
}

type Storage = serde_json::Map<String, serde_json::Value>;

fn load_storage(path: &std::path::Path) -> Result<Storage, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Storage::new()),
        Err(e) => return Err(e.to_string()),
    };
    let bytes = if crate::security::is_wrapped(&text) {
        crate::security::decrypt_for_device(&text)?
    } else {
        text.into_bytes()
    };
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

fn save_storage(path: &std::path::Path, map: &Storage) -> Result<(), String> {
    let plain = serde_json::to_vec(map).map_err(|e| e.to_string())?;
    let encrypted = crate::security::encrypt_for_device(&plain)?;
    std::fs::create_dir_all(storage_dir()).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, encrypted).map_err(|e| e.to_string())?;
    std::fs::rename(tmp, path).map_err(|e| e.to_string())
}

/// Never overwrite a store we couldn't read, authenticate or encrypt.
pub fn storage_apply(ext_id: &str, area: &str, payload: &str) -> Result<String, String> {
    let req: serde_json::Value = serde_json::from_str(payload).map_err(|e| e.to_string())?;
    let op = req.get("op").and_then(|v| v.as_str()).unwrap_or("");
    if !matches!(area, "local" | "session") {
        return Err("Unknown storage area".into());
    }
    if area == "session" {
        // The injected runtime dispatches on the desktop UI thread. Session
        // values are shared across tabs, never serialized or restored.
        thread_local! {
            static SESSION: std::cell::RefCell<std::collections::HashMap<String, Storage>> = std::cell::RefCell::new(std::collections::HashMap::new());
        }
        return SESSION.with_borrow_mut(|areas| {
            storage_op(areas.entry(ext_id.to_owned()).or_default(), &req, op)
        });
    }
    let path = storage_dir().join(format!("{}-local.json", sanitize_id(ext_id)));
    let mut store = load_storage(&path)?;
    let reply = storage_op(&mut store, &req, op)?;
    if op != "get" {
        save_storage(&path, &store)?;
    }
    Ok(reply)
}

fn storage_op(store: &mut Storage, req: &serde_json::Value, op: &str) -> Result<String, String> {
    let reply = match op {
        "get" => {
            let mut result = serde_json::Map::new();
            match req.get("keys") {
                Some(serde_json::Value::Array(keys)) => {
                    for k in keys {
                        if let Some(ks) = k.as_str() {
                            if let Some(v) = store.get(ks) {
                                result.insert(ks.to_string(), v.clone());
                            }
                        }
                    }
                }
                Some(serde_json::Value::String(key)) => {
                    if let Some(v) = store.get(key) {
                        result.insert(key.clone(), v.clone());
                    }
                }
                _ => return serde_json::to_string(store).map_err(|e| e.to_string()),
            }
            serde_json::Value::Object(result)
        }
        "set" => {
            if let Some(values) = req.get("values").and_then(|v| v.as_object()) {
                for (k, v) in values {
                    store.insert(k.clone(), v.clone());
                }
            }
            serde_json::Value::Null
        }
        "remove" => {
            let keys: Vec<String> = match req.get("keys") {
                Some(serde_json::Value::Array(a)) => a
                    .iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect(),
                Some(serde_json::Value::String(s)) => vec![s.clone()],
                _ => Vec::new(),
            };
            for k in keys {
                store.remove(&k);
            }
            serde_json::Value::Null
        }
        "clear" => {
            store.clear();
            serde_json::Value::Null
        }
        _ => return Err("Unknown storage operation".into()),
    };
    Ok(reply.to_string())
}

/// Create the extensions dir if needed and log the platform truth.
pub fn init_extensions() -> Vec<ExtensionInfo> {
    let dir = extensions_dir();
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("[ruzt] extensions: cannot create {}: {e}", dir.display());
        return Vec::new();
    }
    let found = discover_extensions(&dir);
    let runtime = if cfg!(target_os = "windows") {
        "Windows: WebView2 NATIVE extensions enabled for unpacked folders in this dir"
    } else {
        "Injected content scripts and limited chrome.* APIs; background workers unsupported"
    };
    eprintln!(
        "[ruzt] extensions dir: {} ({} extension(s) found)",
        dir.display(),
        found.len()
    );
    for ext in &found {
        eprintln!(
            "[ruzt]   - {} ({}) v{} content_scripts={} background={:?}",
            ext.dir_name,
            ext.manifest_name.as_deref().unwrap_or("unnamed"),
            ext.manifest_version.as_deref().unwrap_or("?"),
            ext.script_count,
            ext.background.as_deref().unwrap_or("-")
        );
    }
    eprintln!("[ruzt] extensions runtime: {runtime}");
    found
}

/// Apply platform extension configuration to a tab WebView builder.
/// Windows: real WebView2 extension loading for unpacked folders.
#[cfg(target_os = "windows")]
pub fn apply_extension_config(builder: wry::WebViewBuilder) -> wry::WebViewBuilder {
    use wry::WebViewBuilderExtWindows;
    builder
        .with_browser_extensions_enabled(true)
        .with_extensions_path(extensions_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_only_dirs_with_manifest_and_parses_content_scripts() {
        let base = std::env::temp_dir().join("ruzt-ext-test");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("alpha")).unwrap();
        std::fs::write(
            base.join("alpha/manifest.json"),
            r#"{"name":"Alpha Ext","version":"1.2.3","manifest_version":3,
                "content_scripts":[{"matches":["https://*.example.com/*"],"js":["content.js"],"css":["style.css"]}],
                "background":{"service_worker":"bg.js"}}"#,
        )
        .unwrap();
        std::fs::create_dir_all(base.join("empty-dir")).unwrap();
        let found = discover_extensions(&base);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].manifest_name.as_deref(), Some("Alpha Ext"));
        assert_eq!(found[0].content_scripts.len(), 1);
        assert_eq!(
            found[0].content_scripts[0].js,
            vec!["content.js".to_string()]
        );
        assert_eq!(found[0].background.as_deref(), Some("bg.js"));
        let _ = std::fs::remove_dir_all(&base);
    }

    fn stored_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::new();
        let mut central: Vec<u8> = Vec::new();
        for (name, data) in files {
            let off = out.len() as u32;
            out.extend(0x0403_4b50u32.to_le_bytes());
            out.extend(20u16.to_le_bytes()); // version needed
            out.extend(0u16.to_le_bytes()); // flags
            out.extend(0u16.to_le_bytes()); // method: stored
            out.extend(0u16.to_le_bytes()); // time
            out.extend(0u16.to_le_bytes()); // date
            out.extend(0u32.to_le_bytes()); // crc (not verified by extractor)
            out.extend((data.len() as u32).to_le_bytes());
            out.extend((data.len() as u32).to_le_bytes());
            out.extend((name.len() as u16).to_le_bytes());
            out.extend(0u16.to_le_bytes()); // extra len
            out.extend(name.as_bytes());
            out.extend(*data);
            central.extend(0x0201_4b50u32.to_le_bytes());
            central.extend(20u16.to_le_bytes());
            central.extend(20u16.to_le_bytes());
            central.extend(0u16.to_le_bytes());
            central.extend(0u16.to_le_bytes());
            central.extend(0u16.to_le_bytes());
            central.extend(0u16.to_le_bytes());
            central.extend(0u32.to_le_bytes());
            central.extend((data.len() as u32).to_le_bytes());
            central.extend((data.len() as u32).to_le_bytes());
            central.extend((name.len() as u16).to_le_bytes());
            central.extend(0u16.to_le_bytes());
            central.extend(0u16.to_le_bytes());
            central.extend(0u16.to_le_bytes());
            central.extend(0u16.to_le_bytes());
            central.extend(0u32.to_le_bytes());
            central.extend(off.to_le_bytes());
            central.extend(name.as_bytes());
        }
        let cd_off = out.len() as u32;
        let cd_size = central.len() as u32;
        out.extend(central);
        out.extend(0x0605_4b50u32.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((files.len() as u16).to_le_bytes());
        out.extend(cd_size.to_le_bytes());
        out.extend(cd_off.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out
    }

    #[test]
    fn ext_id_and_crx_offsets() {
        assert!(valid_ext_id("cjpalhdlnbpafiamejdnhcphjbkeiagm"));
        assert!(!valid_ext_id("abc"));
        assert!(!valid_ext_id("cjpalhdlnbpafiamejdnhcphjbkeiagz"));
        // CRX2: magic + version + key_len(4) + sig_len(3) + 7 bytes -> 23
        let mut v2 = b"Cr24".to_vec();
        v2.extend(2u32.to_le_bytes());
        v2.extend(4u32.to_le_bytes());
        v2.extend(3u32.to_le_bytes());
        v2.extend(vec![0u8; 7]);
        v2.extend(b"PK\x03\x04");
        assert_eq!(crx_zip_offset(&v2).unwrap(), 23);
        // CRX3: magic + version + header_len(5) + 5 bytes -> 17
        let mut v3 = b"Cr24".to_vec();
        v3.extend(3u32.to_le_bytes());
        v3.extend(5u32.to_le_bytes());
        v3.extend(vec![0u8; 5]);
        v3.extend(b"PK\x03\x04");
        assert_eq!(crx_zip_offset(&v3).unwrap(), 17);
        assert_eq!(crx_zip_offset(b"PK\x03\x04rest").unwrap(), 0);
        assert!(crx_zip_offset(b"garbage-data").is_err());
    }

    #[test]
    fn extract_zip_stored_roundtrip_and_traversal() {
        let base = std::env::temp_dir().join("ruzt-zip-test");
        let _ = std::fs::remove_dir_all(&base);
        let dest = base.join("out");
        let zip = stored_zip(&[("a.txt", b"hello"), ("sub/b.txt", b"world")]);
        assert_eq!(extract_zip(&zip, &dest).unwrap(), 2);
        assert_eq!(std::fs::read(dest.join("a.txt")).unwrap(), b"hello");
        assert_eq!(std::fs::read(dest.join("sub/b.txt")).unwrap(), b"world");
        let evil = stored_zip(&[("../evil.txt", b"x")]);
        assert!(extract_zip(&evil, &dest).is_err());
        let windows_path = stored_zip(&[("C:/escape.txt", b"x")]);
        assert!(extract_zip(&windows_path, &dest).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn install_crx_roundtrip() {
        let _guard = crate::security::ENV_LOCK.lock().unwrap();
        let base = std::env::temp_dir().join("ruzt-crx-test");
        let _ = std::fs::remove_dir_all(&base);
        std::env::set_var("RUZT_EXTENSIONS_DIR", &base);
        let manifest = br#"{"name":"Synthetic Ext","version":"9.9","manifest_version":3,"content_scripts":[{"matches":["https://example.com/*"],"js":["a.js"]}]}"#;
        let zip = stored_zip(&[("manifest.json", manifest), ("a.js", b"console.log(1);")]);
        // CRX3 wrapper: magic + version 3 + header len + dummy header + zip.
        let mut crx = b"Cr24".to_vec();
        crx.extend(3u32.to_le_bytes());
        crx.extend(5u32.to_le_bytes());
        crx.extend(vec![0u8; 5]);
        crx.extend(&zip);
        let (count, name) = install_crx_bytes(&crx, "cjpalhdlnbpafiamejdnhcphjbkeiagm").unwrap();
        assert_eq!(count, 2);
        assert_eq!(name, "Synthetic Ext");
        let dest = base.join("cjpalhdlnbpafiamejdnhcphjbkeiagm");
        assert!(dest.join("manifest.json").is_file());
        assert!(dest.join("a.js").is_file());
        let incomplete = stored_zip(&[("manifest.json", b"not JSON")]);
        assert!(install_crx_bytes(&incomplete, "cjpalhdlnbpafiamejdnhcphjbkeiagm").is_err());
        assert_eq!(std::fs::read(dest.join("manifest.json")).unwrap(), manifest);
        assert!(dest.join("a.js").is_file());
        // Bad ID rejected before touching disk.
        assert!(install_crx_bytes(&crx, "nope").is_err());
        std::env::remove_var("RUZT_EXTENSIONS_DIR");
        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(base.with_extension("staging"));
    }

    #[test]
    fn pattern_to_regex_covers_common_forms() {
        assert_eq!(
            pattern_to_regex("<all_urls>").as_deref(),
            Some("^https?://.*$")
        );
        let r = pattern_to_regex("http://127.0.0.1:8765/*").unwrap();
        assert_eq!(r, "^http://127\\.0\\.0\\.1:8765/.*$");
        let r = pattern_to_regex("*://*.example.com/*").unwrap();
        assert_eq!(r, "^https?://(?:[^/]+\\.)?example\\.com/.*$");
        let r = pattern_to_regex("https://example.com/a*").unwrap();
        assert_eq!(r, "^https://example\\.com/a.*$");
        assert!(pattern_to_regex("example.com").is_none());
    }

    #[test]
    fn storage_roundtrip_uses_temp_ext_dir() {
        let _guard = crate::security::ENV_LOCK.lock().unwrap();
        // storage_apply honours RUZT_EXTENSIONS_DIR through extensions_dir().
        let base = std::env::temp_dir().join("ruzt-storage-test");
        let _ = std::fs::remove_dir_all(&base);
        std::env::set_var("RUZT_EXTENSIONS_DIR", &base);
        std::env::set_var("RUZT_PQ_KEY_PATH", base.join("seed"));
        let apply = |payload| storage_apply("ext1", "local", payload);
        storage_apply(
            "ext1",
            "session",
            r#"{"op":"set","values":{"token":"temp"}}"#,
        )
        .unwrap();
        assert_eq!(
            storage_apply("ext1", "session", r#"{"op":"get"}"#).unwrap(),
            r#"{"token":"temp"}"#
        );
        assert_eq!(
            storage_apply("ext2", "session", r#"{"op":"get"}"#).unwrap(),
            "{}"
        );
        assert_eq!(apply(r#"{"op":"get"}"#).unwrap(), "{}");
        assert!(!storage_dir().exists());
        apply(r#"{"op":"set","values":{"k":"v"}}"#).unwrap();
        assert_eq!(
            apply(r#"{"op":"get","keys":["k","missing"]}"#).unwrap(),
            r#"{"k":"v"}"#
        );
        assert_eq!(
            apply(r#"{"op":"get","keys":null}"#).unwrap(),
            r#"{"k":"v"}"#
        );
        apply(r#"{"op":"remove","keys":["k"]}"#).unwrap();
        assert_eq!(apply(r#"{"op":"get","keys":["k"]}"#).unwrap(), "{}");
        let path = storage_dir().join("ext1-local.json");
        let encrypted = std::fs::read_to_string(&path).unwrap();
        assert!(crate::security::is_wrapped(&encrypted));
        std::fs::write(base.join("seed"), b"damaged").unwrap();
        assert!(apply(r#"{"op":"set","values":{"k":"other"}}"#).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), encrypted);
        std::env::remove_var("RUZT_PQ_KEY_PATH");
        std::env::remove_var("RUZT_EXTENSIONS_DIR");
        let _ = std::fs::remove_dir_all(&base);
    }
}
