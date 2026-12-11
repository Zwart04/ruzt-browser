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
//!   `tabs.query/get/create`, `runtime.onMessage` no-op sink) is bridged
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

#[derive(Clone, Debug, Default)]
pub struct ContentScript {
    pub matches: Vec<String>,
    pub js: Vec<String>,
    /// CSS files are recorded (counted in logs) but not injected in this
    /// runtime version — content-script CSS support is a tracked gap.
    pub css: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ExtensionInfo {
    pub dir_name: String,
    pub path: PathBuf,
    pub manifest_name: Option<String>,
    pub manifest_version: Option<String>,
    pub content_scripts: Vec<ContentScript>,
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
    let content_scripts = manifest
        .get("content_scripts")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .map(|entry| ContentScript {
                    matches: entry
                        .get("matches")
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|s| s.as_str().map(|s| s.to_string()))
                                .collect()
                        })
                        .unwrap_or_default(),
                    js: entry
                        .get("js")
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|s| s.as_str().map(|s| s.to_string()))
                                .collect()
                        })
                        .unwrap_or_default(),
                    css: entry
                        .get("css")
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|s| s.as_str().map(|s| s.to_string()))
                                .collect()
                        })
                        .unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default();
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
        path,
        manifest_name: get_str("name"),
        manifest_version: get_str("version"),
        content_scripts,
        background,
    }
}

/// Chrome match-pattern check (subset: `*://…`, `<all_urls>`, exact scheme,
/// `*.host` suffix hosts, `*` path glob). Deliberately conservative:
/// anything unparsable does not match.
pub fn match_pattern(pattern: &str, url: &str) -> bool {
    if pattern == "<all_urls>" {
        return url.starts_with("http://") || url.starts_with("https://");
    }
    let Some((p_scheme, p_rest)) = pattern.split_once("://") else {
        return false;
    };
    let Some((u_scheme, u_rest)) = url.split_once("://") else {
        return false;
    };
    if p_scheme != "*" && p_scheme != u_scheme {
        return false;
    }
    if p_scheme == "*" && !(u_scheme == "http" || u_scheme == "https") {
        return false;
    }
    let (p_host, p_path) = split_host_path(p_rest);
    let (u_host, u_path) = split_host_path(u_rest);
    if !host_matches(p_host, u_host) {
        return false;
    }
    glob_match(p_path.unwrap_or("/*"), u_path.unwrap_or("/"))
}

fn split_host_path(rest: &str) -> (&str, Option<&str>) {
    match rest.find('/') {
        Some(i) => (&rest[..i], Some(&rest[i..])),
        None => (rest, None),
    }
}

fn host_matches(pattern_host: &str, url_host: &str) -> bool {
    // Compare hostname parts; an explicit :port in the pattern must match
    // the URL's port (defaulting by scheme when the URL omits it is handled
    // by the caller-visible subset: portless URL = no port requirement
    // mismatch only when the pattern also has no port).
    let (p_host, p_port) = split_port(pattern_host);
    let (u_host, u_port) = split_port(url_host);
    if let Some(pp) = p_port {
        if u_port != Some(pp) {
            return false;
        }
    }
    if p_host == "*" {
        return true;
    }
    if let Some(suffix) = p_host.strip_prefix("*.") {
        return u_host == suffix || u_host.ends_with(&format!(".{suffix}"));
    }
    p_host == u_host
}

fn split_port(host: &str) -> (&str, Option<&str>) {
    match host.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => (h, Some(p)),
        _ => (host, None),
    }
}

/// Wildcard match where `*` matches any sequence (path globs only).
fn glob_match(pattern: &str, text: &str) -> bool {
    let (p, t): (Vec<char>, Vec<char>) = (pattern.chars().collect(), text.chars().collect());
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut retry) = (usize::MAX, 0usize);
    while ti < t.len() {
        if pi < p.len() && p[pi] == t[ti] {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = pi;
            retry = ti;
            pi += 1;
        } else if star != usize::MAX {
            pi = star + 1;
            retry += 1;
            ti = retry;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Read JS content-script files whose match patterns apply to `url`.
/// Returns (extension dir name, js source) pairs, in discovery order.
pub fn content_scripts_for(url: &str, exts: &[ExtensionInfo]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for ext in exts {
        for cs in &ext.content_scripts {
            if !cs.matches.iter().any(|m| match_pattern(m, url)) {
                continue;
            }
            for js_file in &cs.js {
                match std::fs::read_to_string(ext.path.join(js_file)) {
                    Ok(src) => out.push((ext.dir_name.clone(), src)),
                    Err(e) => eprintln!(
                        "[ruzt] extension {}: cannot read content script {js_file}: {e}",
                        ext.dir_name
                    ),
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------- storage

fn sanitize_id(id: &str) -> String {
    let cleaned: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "default".to_string()
    } else {
        cleaned
    }
}

fn load_storage(ext_id: &str) -> serde_json::Map<String, serde_json::Value> {
    let path = storage_dir().join(format!("{}.json", sanitize_id(ext_id)));
    let Ok(text) = std::fs::read_to_string(&path) else {
        return serde_json::Map::new();
    };
    // Encrypted (ML-KEM-768 hybrid) at rest; legacy plaintext files are
    // read transparently and re-encrypted on the next save (migration).
    let plain_text: String = if crate::security::is_wrapped(&text) {
        match crate::security::decrypt_for_device(&text) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(e) => {
                eprintln!("[ruzt] security: cannot decrypt storage for {ext_id}: {e}");
                return serde_json::Map::new();
            }
        }
    } else {
        text
    };
    serde_json::from_str::<serde_json::Value>(&plain_text)
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn save_storage(ext_id: &str, map: &serde_json::Map<String, serde_json::Value>) {
    let dir = storage_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join(format!("{}.json", sanitize_id(ext_id)));
    let plain = serde_json::Value::Object(map.clone()).to_string();
    // Encrypt at rest (post-quantum hybrid). On crypto failure, fall back
    // to plaintext rather than losing extension data, and log loudly.
    let stored = match crate::security::encrypt_for_device(plain.as_bytes()) {
        Ok(wrapped) => wrapped,
        Err(e) => {
            eprintln!("[ruzt] security: encryption failed ({e}); storing plaintext for {ext_id}");
            plain
        }
    };
    let _ = std::fs::write(path, stored);
}

/// Apply one storage operation (JSON payload from the JS shim) and return
/// the JSON reply for the callback. `area` is "local" or "session";
/// session storage shares the same file for this runtime version (named
/// limitation — values persist like local unless the user clears data).
pub fn storage_apply(ext_id: &str, area: &str, payload: &str) -> String {
    let req: serde_json::Value = serde_json::from_str(payload).unwrap_or(serde_json::Value::Null);
    let op = req.get("op").and_then(|v| v.as_str()).unwrap_or("");
    let mut store = load_storage(&format!("{ext_id}-{area}"));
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
                _ => result = store.clone(), // null/omitted: whole store
            }
            serde_json::Value::Object(result)
        }
        "set" => {
            if let Some(values) = req.get("values").and_then(|v| v.as_object()) {
                for (k, v) in values {
                    store.insert(k.clone(), v.clone());
                }
                save_storage(&format!("{ext_id}-{area}"), &store);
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
            save_storage(&format!("{ext_id}-{area}"), &store);
            serde_json::Value::Null
        }
        "clear" => {
            store.clear();
            save_storage(&format!("{ext_id}-{area}"), &store);
            serde_json::Value::Null
        }
        _ => serde_json::Value::Null,
    };
    reply.to_string()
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
    } else if cfg!(target_os = "macos") {
        "macOS: Ruzt Extension Runtime ACTIVE (injected content scripts + \
         chrome.storage/tabs subset; background/service-worker unsupported)"
    } else if cfg!(target_os = "linux") {
        "Linux: Ruzt Extension Runtime ACTIVE (injected content scripts + \
         chrome.storage/tabs subset; background/service-worker unsupported)"
    } else {
        "unknown desktop platform — extensions not loaded"
    };
    eprintln!(
        "[ruzt] extensions dir: {} ({} extension(s) found)",
        dir.display(),
        found.len()
    );
    for ext in &found {
        let css_files: usize = ext.content_scripts.iter().map(|c| c.css.len()).sum();
        eprintln!(
            "[ruzt]   - {} ({}) v{} content_scripts={} css_files={} (css not injected yet) background={:?}",
            ext.dir_name,
            ext.manifest_name.as_deref().unwrap_or("unnamed"),
            ext.manifest_version.as_deref().unwrap_or("?"),
            ext.content_scripts.len(),
            css_files,
            ext.background.as_deref().unwrap_or("-")
        );
    }
    eprintln!("[ruzt] extensions runtime: {runtime}");
    found
}

/// Apply platform extension configuration to a tab WebView builder.
/// Windows: real WebView2 extension loading. macOS/Linux: builder
/// unchanged here — the injected runtime is applied in `create_tab_view`.
#[cfg(target_os = "windows")]
pub fn apply_extension_config(builder: wry::WebViewBuilder) -> wry::WebViewBuilder {
    use wry::WebViewBuilderExtWindows;
    builder
        .with_browser_extensions_enabled(true)
        .with_extensions_path(extensions_dir())
}

#[cfg(not(target_os = "windows"))]
pub fn apply_extension_config(builder: wry::WebViewBuilder) -> wry::WebViewBuilder {
    builder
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

    #[test]
    fn match_patterns() {
        assert!(match_pattern("<all_urls>", "https://a.com/x"));
        assert!(!match_pattern("<all_urls>", "chrome-extension://a/x"));
        assert!(match_pattern(
            "*://*.example.com/*",
            "https://sub.example.com/foo"
        ));
        assert!(match_pattern("*://*.example.com/*", "http://example.com/"));
        assert!(!match_pattern("*://*.example.com/*", "https://other.com/"));
        assert!(!match_pattern(
            "https://example.com/*",
            "http://example.com/"
        ));
        assert!(match_pattern(
            "https://example.com/a*",
            "https://example.com/abc"
        ));
        assert!(!match_pattern(
            "https://example.com/a*",
            "https://example.com/b"
        ));
        assert!(match_pattern(
            "http://127.0.0.1:8000/*",
            "http://127.0.0.1:8000/"
        ));
        assert!(!match_pattern(
            "http://127.0.0.1:8000/*",
            "http://127.0.0.1:9000/"
        ));
    }

    #[test]
    fn storage_roundtrip_uses_temp_ext_dir() {
        let _guard = crate::security::ENV_LOCK.lock().unwrap();
        // storage_apply honours RUZT_EXTENSIONS_DIR through extensions_dir().
        let base = std::env::temp_dir().join("ruzt-storage-test");
        let _ = std::fs::remove_dir_all(&base);
        std::env::set_var("RUZT_EXTENSIONS_DIR", &base);
        let r = storage_apply("ext1", "local", r#"{"op":"set","values":{"k":"v"}}"#);
        assert_eq!(r, "null");
        let got = storage_apply("ext1", "local", r#"{"op":"get","keys":["k","missing"]}"#);
        assert_eq!(got, r#"{"k":"v"}"#);
        let all = storage_apply("ext1", "local", r#"{"op":"get","keys":null}"#);
        assert_eq!(all, r#"{"k":"v"}"#);
        let _ = storage_apply("ext1", "local", r#"{"op":"remove","keys":["k"]}"#);
        let got2 = storage_apply("ext1", "local", r#"{"op":"get","keys":["k"]}"#);
        assert_eq!(got2, "{}");
        std::env::remove_var("RUZT_EXTENSIONS_DIR");
        let _ = std::fs::remove_dir_all(&base);
    }
}
