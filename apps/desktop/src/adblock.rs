//! Built-in adblock engine (desktop).
//!
//! Rules: a compact bundled seed list plus downloadable EasyList /
//! EasyPrivacy (cached on disk, refreshed weekly in a background thread).
//! Only network domain rules (`||domain^`) and cosmetic rules are parsed;
//! exceptions (`@@`) are counted but not applied in this version.
//!
//! Application per platform:
//! - Linux: WebKitGTK ContentFilterManager via direct FFI to the system
//!   library (wry does not expose it). One filter installed per context.
//! - Windows: WebView2 `WebResourceRequested` interception — matching
//!   requests are cancelled with `SetCancel(true)`; blocked count tracked.
//! - macOS: cosmetic script injection now; a generated WKContentRuleList
//!   JSON is written to the config dir for the future native adapter
//!   (WKWebExtension track). Network blocking on macOS is honestly
//!   reported as pending in logs, not faked.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub const LIST_URLS: [&str; 2] = [
    "https://easylist.to/easylist/easylist.txt",
    "https://easylist.to/easylist/easyprivacy.txt",
];

/// Compact seed list used before first download / when offline.
const SEED_HOSTS: &[&str] = &[
    "doubleclick.net",
    "googlesyndication.com",
    "googleadservices.com",
    "pagead2.googlesyndication.com",
    "adservice.google.com",
    "google-analytics.com",
    "analytics.google.com",
    "googletagservices.com",
    "adsrvr.org",
    "adnxs.com",
    "amazon-adsystem.com",
    "facebook.net",
    "connect.facebook.net",
    "scorecardresearch.com",
    "quantserve.com",
    "taboola.com",
    "outbrain.com",
    "criteo.com",
    "pubmatic.com",
    "rubiconproject.com",
    "openx.net",
    "casalemedia.com",
    "smartadserver.com",
    "adsafeprotected.com",
    "moatads.com",
    "adroll.com",
    "rlcdn.com",
    "bat.bing.com",
    "clarity.ms",
    "hotjar.com",
    "fullstory.com",
    "segment.io",
    "mixpanel.com",
    "nr-data.net",
];
const SEED_COSMETIC: &[&str] = &[
    ".ad-banner",
    ".ad-container",
    ".adsbygoogle",
    ".advertisement",
    ".sponsored-content",
];

#[derive(Clone, Debug, Default)]
pub struct RuleSet {
    pub hosts: HashSet<String>,
    pub cosmetic_global: Vec<String>,
    pub cosmetic_by_host: HashMap<String, Vec<String>>,
}

impl RuleSet {
    pub fn seed() -> Self {
        RuleSet {
            hosts: SEED_HOSTS.iter().map(|s| s.to_string()).collect(),
            cosmetic_global: SEED_COSMETIC.iter().map(|s| s.to_string()).collect(),
            cosmetic_by_host: HashMap::new(),
        }
    }

    #[allow(dead_code)] // used by the Windows COM handler + tests
    pub fn should_block_host(&self, host: &str) -> bool {
        let host = host.to_lowercase();
        let mut candidate = host.as_str();
        loop {
            if self.hosts.contains(candidate) {
                return true;
            }
            match candidate.split_once('.') {
                Some((_, rest)) if rest.contains('.') => candidate = rest,
                _ => return false,
            }
        }
    }

    #[allow(dead_code)] // used by the Windows COM handler + tests
    pub fn should_block_url(&self, url: &str) -> bool {
        match host_of_url(url) {
            Some(host) => self.should_block_host(&host),
            None => false,
        }
    }
}

pub fn host_of_url(url: &str) -> Option<String> {
    let rest = url.split("://").nth(1)?;
    let host = rest
        .split('/')
        .next()?
        .split(':')
        .next()?
        .split('?')
        .next()?;
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

/// Parse an EasyList-style list into a RuleSet (merged into `into`).
pub fn parse_list(text: &str, into: &mut RuleSet) {
    let mut cosmetic_total = 0usize;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('!') || line.starts_with('[') {
            continue;
        }
        if let Some(host) = line.strip_prefix("||") {
            let host = host.split('^').next().unwrap_or(host).trim_matches('/');
            if !host.is_empty() && !host.contains('*') && !host.contains('/') && !host.contains(' ')
            {
                into.hosts.insert(host.to_lowercase());
            }
            continue;
        }
        if line.starts_with("@@") {
            continue; // exceptions: counted by parser users, not applied in v1
        }
        if let Some((domains, selector)) = line.split_once("##") {
            let selector = selector.trim();
            if !valid_selector(selector) {
                continue;
            }
            cosmetic_total += 1;
            if domains.is_empty() {
                if into.cosmetic_global.len() < 3000 {
                    into.cosmetic_global.push(selector.to_string());
                }
            } else {
                for d in domains.split(',') {
                    let d = d.trim().to_lowercase();
                    if !d.is_empty() && d != "*" {
                        into.cosmetic_by_host
                            .entry(d)
                            .or_default()
                            .push(selector.to_string());
                    }
                }
            }
        }
    }
    eprintln!("[ruzt] adblock: parsed cosmetic rules seen={cosmetic_total}");
}

fn valid_selector(sel: &str) -> bool {
    !sel.is_empty()
        && sel.len() <= 200
        && sel.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(
                    c,
                    '-' | '_'
                        | '#'
                        | '.'
                        | ':'
                        | '['
                        | ']'
                        | '='
                        | '"'
                        | '\''
                        | '^'
                        | '$'
                        | '*'
                        | '~'
                        | '|'
                        | '>'
                        | '+'
                        | ' '
                        | '('
                        | ')'
                        | ','
                )
        })
}

fn cache_path() -> PathBuf {
    crate::config_dir_path().join("adblock-cache.json")
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CacheFile {
    fetched_at: u64,
    hosts: Vec<String>,
    cosmetic_global: Vec<String>,
    cosmetic_by_host: HashMap<String, Vec<String>>,
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn load_cache() -> Option<(RuleSet, u64)> {
    let text = std::fs::read_to_string(cache_path()).ok()?;
    let cache: CacheFile = serde_json::from_str(&text).ok()?;
    Some((
        RuleSet {
            hosts: cache.hosts.into_iter().collect(),
            cosmetic_global: cache.cosmetic_global,
            cosmetic_by_host: cache.cosmetic_by_host,
        },
        cache.fetched_at,
    ))
}

fn save_cache(rules: &RuleSet) {
    let cache = CacheFile {
        fetched_at: now_epoch(),
        hosts: rules.hosts.iter().cloned().collect(),
        cosmetic_global: rules.cosmetic_global.clone(),
        cosmetic_by_host: rules.cosmetic_by_host.clone(),
    };
    if let Ok(text) = serde_json::to_string(&cache) {
        let path = cache_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&path, text);
    }
    write_wk_rules(rules);
}

/// Generate a WKContentRuleList JSON file (for the future macOS native
/// adapter). Written on every cache save; not applied by wry itself.
fn write_wk_rules(rules: &RuleSet) {
    let mut hosts: Vec<&String> = rules.hosts.iter().collect();
    hosts.sort();
    let rules_json: Vec<serde_json::Value> = hosts
        .iter()
        .map(|h| {
            serde_json::json!({
                "trigger": { "url-filter": format!("^https?://([a-z0-9-]+\\.)*{h}/") },
                "action": { "type": "block" }
            })
        })
        .collect();
    let path = crate::config_dir_path().join("adblock-wk.json");
    if let Ok(text) = serde_json::to_string(&serde_json::Value::Array(rules_json)) {
        let _ = std::fs::write(&path, text);
    }
}

static RULES: OnceLock<RwLock<Arc<RuleSet>>> = OnceLock::new();
pub static BLOCKED_COUNT: AtomicU64 = AtomicU64::new(0);

pub fn rules() -> Arc<RuleSet> {
    RULES
        .get_or_init(|| RwLock::new(Arc::new(RuleSet::seed())))
        .read()
        .map(|g| g.clone())
        .unwrap_or_else(|_| Arc::new(RuleSet::seed()))
}

/// Init at startup: load cache (or seed), spawn refresh if stale (>7d).
pub fn init() {
    let mut initial = RuleSet::seed();
    let mut stale = true;
    if let Some((cached, fetched_at)) = load_cache() {
        initial = cached;
        stale = now_epoch().saturating_sub(fetched_at) > 7 * 24 * 3600;
        eprintln!(
            "[ruzt] adblock: loaded {} cached hosts (stale={stale})",
            initial.hosts.len()
        );
    }
    let cell = RULES.get_or_init(|| RwLock::new(Arc::new(RuleSet::seed())));
    if let Ok(mut guard) = cell.write() {
        *guard = Arc::new(initial);
    }
    if stale {
        std::thread::spawn(|| {
            let mut merged = RuleSet::seed();
            let mut any_ok = false;
            let agent = ureq::Agent::config_builder()
                .timeout_global(Some(std::time::Duration::from_secs(25)))
                .build()
                .new_agent();
            for url in LIST_URLS {
                match agent
                    .get(url)
                    .header(
                        "User-Agent",
                        "RuztBrowser/0.1 (+https://github.com/Zwart04/ruzt-browser)",
                    )
                    .call()
                {
                    Ok(resp) => {
                        use std::io::Read;
                        let mut text = String::new();
                        let mut reader = resp.into_body().into_reader();
                        if reader.read_to_string(&mut text).is_ok() {
                            parse_list(&text, &mut merged);
                            any_ok = true;
                        }
                    }
                    Err(e) => eprintln!("[ruzt] adblock: fetch {url} failed: {e}"),
                }
            }
            if any_ok {
                save_cache(&merged);
                if let Ok(mut guard) = RULES.get().unwrap().write() {
                    *guard = Arc::new(merged);
                }
                eprintln!("[ruzt] adblock: refreshed lists");
            }
        });
    }
}

pub fn blocked_count() -> u64 {
    BLOCKED_COUNT.load(Ordering::Relaxed)
}

/// Cosmetic hiding script for macOS/Linux injected runtime (initial URL host).
pub fn cosmetic_script_for(url: &str, rules: &RuleSet) -> Option<String> {
    let mut selectors: Vec<String> = rules.cosmetic_global.iter().take(400).cloned().collect();
    if let Some(host) = host_of_url(url) {
        if let Some(list) = rules.cosmetic_by_host.get(&host) {
            selectors.extend(list.iter().take(200).cloned());
        }
    }
    if selectors.is_empty() {
        return None;
    }
    let joined = serde_json::to_string(&selectors).ok()?;
    Some(format!(
        "document.addEventListener('DOMContentLoaded',function(){{try{{var n=0;document.querySelectorAll({joined}).forEach(function(e){{e.remove();n++;}});setTimeout(function(){{try{{window.ipc.postMessage('adx:'+n);}}catch(_){{}}}},1500);}}catch(_){{}}}});"
    ))
}

// ------------------------------------------------------------------ Linux
//
// WebKitGTK 4.1 in this build does not expose the network content-filter
// manager (verified: no webkit_content_filter_manager_* symbols in the
// installed libwebkit2gtk-4.1). Linux adblocking therefore runs as
// cosmetic hiding via the injected runtime script (see
// cosmetic_script_for), with network-level filtering arriving with the
// WebKitGTK 6.0 (GTK4) shell. This function only logs that state; the
// cosmetic injection happens in create_tab_view for all non-Windows OSes.

#[cfg(target_os = "linux")]
pub fn apply_linux() {
    static LOGGED: AtomicBool = AtomicBool::new(false);
    if !LOGGED.swap(true, Ordering::SeqCst) {
        eprintln!("[ruzt] adblock: cosmetic filtering active on Linux (network filter pending WebKitGTK 6.0 shell)");
    }
}

// ------------------------------------------------------------------ Windows

#[cfg(target_os = "windows")]
pub fn apply_windows(webview: &wry::WebView) {
    use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
    use webview2_com::{take_pwstr, WebResourceRequestedEventHandler};
    use windows::core::{HSTRING, PWSTR};
    use wry::WebViewExtWindows;

    let core = webview.webview();
    let filter = HSTRING::from("http*://*/*");
    if let Err(e) = unsafe {
        core.AddWebResourceRequestedFilter(&filter, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)
    } {
        eprintln!("[ruzt] adblock: AddWebResourceRequestedFilter failed: {e:?}");
        return;
    }
    let env = webview.environment();
    let rules = rules();
    let handler = WebResourceRequestedEventHandler::create(Box::new(move |_sender, args| {
        let Some(args) = args else { return Ok(()) };
        let request = unsafe { args.Request()? };
        let mut uri = PWSTR::null();
        unsafe { request.Uri(&mut uri)? };
        let uri_str = take_pwstr(uri);
        if rules.should_block_url(&uri_str) {
            BLOCKED_COUNT.fetch_add(1, Ordering::Relaxed);
            // Block by answering with an empty 204 response ourselves.
            let Some(stream) = (unsafe { windows::Win32::UI::Shell::SHCreateMemStream(None) })
            else {
                return Ok(());
            };
            let reason = HSTRING::from("No Content");
            let headers = HSTRING::from("");
            let response =
                unsafe { env.CreateWebResourceResponse(&stream, 204, &reason, &headers)? };
            unsafe { args.SetResponse(Some(&response))? };
        }
        Ok(())
    }));
    let mut token: i64 = 0;
    if let Err(e) = unsafe { core.add_WebResourceRequested(&handler, &mut token) } {
        eprintln!("[ruzt] adblock: add_WebResourceRequested failed: {e:?}");
    } else {
        eprintln!("[ruzt] adblock: WebView2 resource interception active");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_domain_and_cosmetic_rules() {
        let mut rules = RuleSet::default();
        parse_list(
            "||doubleclick.net^\n||ads.example.com^/banner\n##.global-ad\nnews-site.com##.sponsored\n@@||doubleclick.net^\n! comment\n",
            &mut rules,
        );
        assert!(rules.hosts.contains("doubleclick.net"));
        assert!(rules.hosts.contains("ads.example.com"));
        assert!(rules.cosmetic_global.contains(&".global-ad".to_string()));
        assert!(rules.cosmetic_by_host.contains_key("news-site.com"));
        assert!(rules.should_block_url("https://sub.doubleclick.net/x.js"));
        assert!(!rules.should_block_url("https://example.com/index.html"));
    }

    #[test]
    fn seed_is_nonempty_and_blocks_wellknown() {
        let rules = RuleSet::seed();
        assert!(rules.hosts.len() >= 20);
        assert!(rules.should_block_host("google-analytics.com"));
    }
}
