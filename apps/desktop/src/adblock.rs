//! Built-in adblock engine (desktop).
//!
//! Rules: a compact bundled seed list plus downloadable EasyList /
//! EasyPrivacy (cached on disk, refreshed weekly in a background thread).
//! Only whole-host network rules are imported. Skip downloaded domain blocks
//! that overlap a hostname exception rather than stripping its conditions.
//!
//! Application per platform:
//! Windows uses WebView2. Linux compiles third-party network rules
//! with WebKitGTK. Linux and macOS also apply cosmetic selectors.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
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

pub struct RuleSet {
    engine: brave_adblock::Engine,
    pub host_count: usize,
    pub cosmetic_global: Vec<String>,
}

#[derive(Default)]
struct RuleSource {
    hosts: HashSet<String>,
    cosmetic_global: Vec<String>,
    cosmetic_by_host: HashMap<String, Vec<String>>,
    exceptions: HashSet<String>,
    unhide: Vec<String>,
}

impl RuleSource {
    fn seed() -> Self {
        Self {
            hosts: if cfg!(any(target_os = "windows", test)) {
                SEED_HOSTS.iter().map(|s| s.to_string()).collect()
            } else {
                HashSet::new()
            },
            cosmetic_global: SEED_COSMETIC.iter().map(|s| s.to_string()).collect(),
            ..Self::default()
        }
    }

    fn compile(self) -> RuleSet {
        use std::fmt::Write;
        let host_count = self.hosts.len();
        let mut text = String::new();
        for host in self.hosts {
            let _ = writeln!(text, "||{host}^");
        }
        for rule in self.unhide {
            let _ = writeln!(text, "{rule}");
        }
        for (host, selectors) in self.cosmetic_by_host {
            for selector in selectors {
                let _ = writeln!(text, "{host}##{selector}");
            }
        }
        let mut set = brave_adblock::FilterSet::new(false);
        set.add_filter_list(text, Default::default());
        RuleSet {
            engine: brave_adblock::Engine::new_with_filter_set(set),
            host_count,
            cosmetic_global: self.cosmetic_global,
        }
    }
}

impl RuleSet {
    #[cfg(any(target_os = "windows", test))]
    pub fn should_block_url(&self, url: &str) -> bool {
        brave_adblock::request::Request::new(url, "", "other", "get")
            .is_ok_and(|req| self.engine.check_network_request(&req).should_block())
    }

    #[cfg(not(target_os = "windows"))]
    pub fn selectors(&self, url: &str) -> Vec<std::borrow::Cow<'_, str>> {
        use std::borrow::Cow;
        let site = self.engine.url_cosmetic_resources(url);
        self.cosmetic_global
            .iter()
            .filter(|s| !site.exceptions.contains(*s))
            .map(|s| Cow::Borrowed(s.as_str()))
            .chain(site.hide_selectors.into_iter().take(200).map(Cow::Owned))
            .collect()
    }
}

fn valid_host(host: &str) -> bool {
    host.len() <= 253
        && host.contains('.')
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

impl RuleSource {
    fn respect_exceptions(&mut self) {
        // Also exempt a parent block if the exception is for one subdomain.
        let mut parents = HashSet::new();
        for domain in &self.exceptions {
            parents.insert(domain.as_str());
            parents.extend(domain.match_indices('.').map(|(i, _)| &domain[i + 1..]));
        }
        self.hosts.retain(|h| {
            !parents.contains(h.as_str())
                && !h
                    .match_indices('.')
                    .any(|(i, _)| self.exceptions.contains(&h[i + 1..]))
        });
    }
}

/// Parse only rules supported by this engine, without retaining the source list.
fn parse_list(
    reader: impl Read,
    into: &mut RuleSource,
    network: Option<&str>,
) -> std::io::Result<()> {
    const LIMIT: u64 = 16 * 1024 * 1024;
    let mut reader = BufReader::new(reader.take(LIMIT + 1));
    let mut raw = String::new();
    loop {
        raw.clear();
        if reader.read_line(&mut raw)? == 0 {
            break;
        }
        let line = raw.trim();
        if line.is_empty() || line.starts_with('!') || line.starts_with('[') {
            continue;
        }
        if let Some(rule) = line.strip_prefix("||") {
            let Some(suffix) = network else { continue };
            let domain = rule
                .strip_suffix(suffix)
                .filter(|_| suffix == "^" || into.hosts.len() < 8192);
            if let Some(host) = domain.filter(|h| valid_host(h)) {
                into.hosts.insert(host.to_ascii_lowercase());
            }
            continue;
        }
        if let Some(rule) = line.strip_prefix("@@||") {
            let host = rule
                .split(['^', '/', '$', '|', ':'])
                .next()
                .unwrap_or_default();
            if network.is_some() && valid_host(host) {
                into.exceptions.insert(host.to_ascii_lowercase());
            }
            continue;
        }
        if line.starts_with("@@") {
            continue;
        }
        if let Some((domains, selector)) = line.split_once("#@#") {
            if domains.split(',').all(valid_host)
                && valid_selector(selector)
                && into.unhide.len() < 2048
            {
                into.unhide.push(line.to_owned());
            }
            continue;
        }
        if let Some((domains, selector)) = line.split_once("##") {
            let selector = selector.trim();
            if !valid_selector(selector) {
                continue;
            }
            if domains.is_empty() {
                if into.cosmetic_global.len() < 400 {
                    into.cosmetic_global.push(selector.to_string());
                }
            } else {
                for d in domains.split(',') {
                    let d = d.trim().to_lowercase();
                    if !d.is_empty() && d != "*" {
                        let rules = into.cosmetic_by_host.entry(d).or_default();
                        if rules.len() < 200 {
                            rules.push(selector.to_string());
                        }
                    }
                }
            }
        }
    }
    if reader.get_ref().limit() == 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "filter list exceeds 16 MiB",
        ));
    }
    Ok(())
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

// Unversioned caches may contain scoped rules misparsed as global blocks.
// Never accept a cosmetic-only cache as a Windows network blocklist.
const CACHE_VERSION: u32 = if cfg!(target_os = "windows") {
    3
} else if cfg!(target_os = "linux") {
    4
} else {
    5
};

#[derive(serde::Serialize, serde::Deserialize)]
struct CacheFile<H = HashSet<String>, G = Vec<String>, S = HashMap<String, Vec<String>>> {
    version: u32,
    fetched_at: u64,
    hosts: H,
    cosmetic_global: G,
    cosmetic_by_host: S,
    #[serde(default)]
    unhide: G,
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn load_cache(path: &Path) -> Option<(RuleSource, u64)> {
    let file = std::fs::File::open(path).ok()?;
    let mut cache: CacheFile = serde_json::from_reader(BufReader::new(file)).ok()?;
    if cache.version != CACHE_VERSION {
        return None;
    }
    if cfg!(target_os = "linux") && cache.hosts.len() > 8192 {
        return None;
    }
    cache.hosts.retain(|host| valid_host(host));
    cache.cosmetic_global.truncate(400);
    for selectors in cache.cosmetic_by_host.values_mut() {
        selectors.truncate(200);
    }
    Some((
        RuleSource {
            hosts: cache.hosts,
            cosmetic_global: cache.cosmetic_global,
            cosmetic_by_host: cache.cosmetic_by_host,
            unhide: cache.unhide,
            exceptions: HashSet::new(),
        },
        cache.fetched_at,
    ))
}

fn save_cache(rules: &RuleSource) {
    let cache = CacheFile {
        version: CACHE_VERSION,
        fetched_at: now_epoch(),
        hosts: &rules.hosts,
        cosmetic_global: &rules.cosmetic_global,
        cosmetic_by_host: &rules.cosmetic_by_host,
        unhide: &rules.unhide,
    };
    if let Ok(text) = serde_json::to_string(&cache) {
        let path = cache_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&path, text);
    }
}

static RULES: OnceLock<RwLock<Arc<RuleSet>>> = OnceLock::new();

pub fn rules() -> Arc<RuleSet> {
    RULES
        .get_or_init(|| RwLock::new(Arc::new(RuleSource::seed().compile())))
        .read()
        .unwrap_or_else(|err| err.into_inner())
        .clone()
}

#[cfg(target_os = "linux")]
type StartupFilters = linux::FilterSource;
#[cfg(not(target_os = "linux"))]
type StartupFilters = ();

/// Init at startup: load cache (or seed), spawn refresh if stale (>7d).
pub fn init() -> StartupFilters {
    let (source, fetched_at) = load_cache(&cache_path()).unwrap_or_else(|| (RuleSource::seed(), 0));
    let stale = now_epoch().saturating_sub(fetched_at) > 7 * 24 * 3600;
    let mut source = source;
    let domains = if cfg!(target_os = "linux") {
        std::mem::take(&mut source.hosts)
    } else {
        HashSet::new()
    };
    let initial = source.compile();
    eprintln!(
        "[ruzt] adblock: {} cached domain rules (stale={stale})",
        initial.host_count + domains.len()
    );
    RULES.get_or_init(|| RwLock::new(Arc::new(initial)));
    // Translate and serialize on the startup asset thread alongside GTK setup.
    #[cfg(target_os = "linux")]
    let source = linux::FilterSource::new(domains);
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    if fetched_at != 0 {
        crate::trim_heap();
    }
    if stale {
        std::thread::spawn(|| {
            let mut merged = RuleSource::seed();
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
                        if let Err(err) = parse_list(
                            resp.into_body().into_reader(),
                            &mut merged,
                            if cfg!(target_os = "linux") {
                                Some("^$third-party")
                            } else if cfg!(target_os = "windows") {
                                Some("^")
                            } else {
                                None
                            },
                        ) {
                            eprintln!("[ruzt] adblock: invalid list {url}: {err}");
                            return;
                        }
                    }
                    Err(err) => {
                        eprintln!("[ruzt] adblock: fetch {url} failed: {err}");
                        return;
                    }
                }
            }
            merged.respect_exceptions();
            save_cache(&merged);
            #[cfg(target_os = "linux")]
            {
                merged.hosts = HashSet::new();
            }
            let merged = merged.compile();
            if let Ok(mut guard) = RULES.get().unwrap().write() {
                *guard = Arc::new(merged);
            }
            // Release parser and compiler scratch pages after the old engine drops.
            #[cfg(all(target_os = "linux", target_env = "gnu"))]
            crate::trim_heap();
            eprintln!("[ruzt] adblock: refreshed lists");
        });
    }
    #[cfg(target_os = "linux")]
    {
        source
    }
}

/// Select at document completion, not at tab creation. Check hostname again
/// inside the document in case another navigation won the race.
#[cfg(not(target_os = "windows"))]
pub fn cosmetic_script_for(url: &str, rules: &RuleSet) -> Option<String> {
    let url = crate::web_url(url)?;
    let host = url.host_str()?;
    let selectors = rules.selectors(url.as_str());
    if selectors.is_empty() {
        return None;
    }
    // A stylesheet also covers content inserted after load, without a DOM observer.
    let joined = serde_json::to_string(&selectors).ok()?;
    let host = serde_json::to_string(host).ok()?;
    Some(format!(
        "if (location.hostname === {host} && /^https?:$/.test(location.protocol)) {{
            const style = document.createElement('style');
            (document.head || document.documentElement).append(style);
            if (style.sheet) {{
                const insert = s => style.sheet.insertRule(s + '{{display:none!important}}');
                const single = s => {{ try {{ insert(s); }} catch (_) {{}} }};
                const simple = [];
                for (const s of {joined}) {{
                    if (/^[.#][a-z_][a-z0-9_-]*$/i.test(s)) simple.push(s);
                    else single(s);
                }}
                if (simple.length) {{
                    try {{ insert(simple.join(',')); }} catch (_) {{ simple.forEach(single); }}
                }}
            }}
        }}"
    ))
}

#[cfg(target_os = "linux")]
pub(crate) mod linux {
    use glib::translate::{from_glib_full, ToGlibPtr};
    use gtk::{gio, glib};
    use webkit2gtk::{ffi, UserContentManager};

    // webkit2gtk 2.0.2 exposes this API in ffi but omits its safe wrapper.
    glib::wrapper! {
        pub struct Filter(Shared<ffi::WebKitUserContentFilter>);
        match fn {
            ref => |ptr| ffi::webkit_user_content_filter_ref(ptr),
            unref => |ptr| ffi::webkit_user_content_filter_unref(ptr),
            type_ => || ffi::webkit_user_content_filter_get_type(),
        }
    }

    type ResultFilter = Result<Filter, glib::Error>;
    unsafe extern "C" fn saved(
        store: *mut glib::gobject_ffi::GObject,
        result: *mut gio::ffi::GAsyncResult,
        data: glib::ffi::gpointer,
    ) {
        // GIO calls once on the initiating context with the same source object.
        let sender = Box::from_raw(data.cast::<gio::GioFutureResult<ResultFilter>>());
        let mut error = std::ptr::null_mut();
        let filter =
            ffi::webkit_user_content_filter_store_save_finish(store.cast(), result, &mut error);
        sender.resolve(if error.is_null() {
            Ok(from_glib_full(filter))
        } else {
            Err(from_glib_full(error))
        });
    }

    impl Filter {
        pub fn install(&self, manager: &UserContentManager) {
            // The manager takes its own reference; both wrappers remain live here.
            unsafe {
                ffi::webkit_user_content_manager_add_filter(
                    manager.to_glib_none().0,
                    self.to_glib_none().0,
                )
            };
        }
    }

    pub struct FilterSource {
        json: Vec<u8>,
        has_downloads: bool,
    }

    impl FilterSource {
        pub(super) fn new(domains: super::HashSet<String>) -> Self {
            Self {
                has_downloads: !domains.is_empty(),
                json: rules_json(domains),
            }
        }
    }

    pub fn compile(source: FilterSource) -> ResultFilter {
        match compile_rules(source.json) {
            Err(error) if source.has_downloads => {
                eprintln!("[ruzt] downloaded filter rejected: {error}; using bundled rules");
                compile_rules(rules_json(super::HashSet::new()))
            }
            result => result,
        }
    }

    fn rules_json(domains: super::HashSet<String>) -> Vec<u8> {
        // Brave translates ABP syntax; WebKit enforces the compiled rules before dispatch.
        use brave_adblock::content_blocking::{CbResourceType, CbType};
        use std::fmt::Write;
        // Dedicated ad frames can allocate a complete media player even when
        // their scripts are blocked. Never apply this to general CDN hosts.
        let mut list = String::from(
            "/pagead/js/adsbygoogle.js$script,third-party\n\
             /pagead/ads?$subdocument,third-party\n\
             /gampad/ads?$subdocument,third-party\n\
             ||doubleclick.net^$subdocument,third-party\n\
             ||googlesyndication.com^$subdocument,third-party\n",
        );
        for host in super::SEED_HOSTS
            .iter()
            .copied()
            .chain(domains.iter().map(String::as_str))
        {
            let _ = writeln!(list, "||{host}^$third-party");
        }
        drop(domains);
        let mut set = brave_adblock::FilterSet::new(true);
        set.add_filter_list(list, Default::default());
        let (rules, _) = set.into_content_blocking().expect("debug filter set");
        let mut source = vec![b'['];
        for (i, mut rule) in rules.into_iter().enumerate() {
            if i > 0 {
                source.push(b',');
            }
            if rule.action.typ != CbType::Block {
                serde_json::to_writer(&mut source, &rule).expect("static rule");
                continue;
            }
            // Brave's converter drops the trailing ABP hostname separator.
            if rule.trigger.url_filter.starts_with("^[^:]+:") {
                rule.trigger.url_filter.push_str("[:/]");
            }
            if rule.trigger.resource_type.is_none() {
                use CbResourceType::*;
                rule.trigger.resource_type = Some(
                    [Script, Image, StyleSheet, Font, Raw, Media]
                        .into_iter()
                        .collect(),
                );
            }
            if rule
                .trigger
                .resource_type
                .as_ref()
                .is_some_and(|types| types.contains(&CbResourceType::Document))
            {
                // WebKit's document type alone also includes the main frame.
                let mut json = serde_json::to_value(rule).expect("static frame rule");
                json["trigger"]["load-context"] = serde_json::json!(["child-frame"]);
                serde_json::to_writer(&mut source, &json).expect("static frame rule");
            } else {
                serde_json::to_writer(&mut source, &rule).expect("static rule");
            }
        }
        source.push(b']');
        source
    }

    #[test]
    fn prepared_filters_scope_frame_blocks_to_children() {
        let source = FilterSource::new(super::HashSet::from(["ads.example".to_owned()]));
        let rules: Vec<serde_json::Value> = serde_json::from_slice(&source.json).unwrap();
        let mut frame = false;
        for rule in rules {
            let trigger = &rule["trigger"];
            if rule["action"]["type"] == "block"
                && trigger["resource-type"]
                    .as_array()
                    .is_some_and(|types| types.iter().any(|t| t == "document"))
            {
                assert_eq!(trigger["load-context"], serde_json::json!(["child-frame"]));
                frame = true;
            }
        }
        assert!(frame);
    }

    fn compile_rules(source: Vec<u8>) -> ResultFilter {
        let source = glib::Bytes::from_owned(source);
        let folder = glib::user_cache_dir().join("ruzt/content-filters");
        // Run once before Tao enters its event loop, not inside a navigation callback.
        glib::MainContext::default().block_on(gio::GioFuture::new(
            &source,
            move |bytes, cancel, sender: gio::GioFutureResult<ResultFilter>| {
                // save retains the source and GBytes for the duration of the operation.
                unsafe {
                    let store = ffi::webkit_user_content_filter_store_new(folder.to_glib_none().0);
                    ffi::webkit_user_content_filter_store_save(
                        store,
                        c"ruzt-third-party".as_ptr(),
                        bytes.to_glib_none().0,
                        cancel.to_glib_none().0,
                        Some(saved),
                        Box::into_raw(Box::new(sender)).cast(),
                    );
                    glib::gobject_ffi::g_object_unref(store.cast());
                }
            },
        ))
    }
}

// ------------------------------------------------------------------ Windows

#[cfg(target_os = "windows")]
pub fn apply_windows(webview: &wry::WebView) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT,
    };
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
    let handler = WebResourceRequestedEventHandler::create(Box::new(move |_sender, args| {
        let Some(args) = args else { return Ok(()) };
        let mut kind = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
        unsafe { args.ResourceContext(&mut kind)? };
        if kind == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT {
            return Ok(());
        }
        let request = unsafe { args.Request()? };
        let mut uri = PWSTR::null();
        unsafe { request.Uri(&mut uri)? };
        let uri_str = take_pwstr(uri);
        if rules().should_block_url(&uri_str) {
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
        let mut rules = RuleSource::default();
        parse_list(
            "||doubleclick.net^\n||127.0.0.1^$third-party,domain=example.com\n||ads.example.com/banner\n##.global-ad\nnews-site.com##.sponsored\n".as_bytes(),
            &mut rules, Some("^"),
        ).unwrap();
        assert!(rules.cosmetic_by_host.contains_key("news-site.com"));
        let rules = rules.compile();
        assert_eq!(rules.host_count, 1);
        #[cfg(not(target_os = "windows"))]
        assert!(rules
            .selectors("https://www.news-site.com/story")
            .iter()
            .any(|s| s == ".sponsored"));
        assert!(!rules.should_block_url("http://127.0.0.1:8080/probe/first"));
        assert!(!rules.should_block_url("https://ads.example.com/index.html"));
        assert!(rules.cosmetic_global.contains(&".global-ad".to_string()));
        assert!(rules.should_block_url("https://sub.doubleclick.net/x.js"));
        assert!(!rules.should_block_url("https://doubleclick.net.example.org/x.js"));
        assert!(rules.should_block_url("https://user@doubleclick.net/"));
        assert!(!rules.should_block_url("https://doubleclick.net:password@example.org/"));
        assert!(!rules.should_block_url("https://example.com/index.html"));
    }

    #[test]
    fn third_party_import_keeps_exceptions_and_never_broadens_scoped_rules() {
        let mut rules = RuleSource::default();
        parse_list(b"||track.example^$third-party\n||cdn.example^$third-party\n||news.example^$third-party,domain=a.org\n@@||img.cdn.example/logo.png\n##.advert\nnews.example#@#.advert".as_slice(), &mut rules, Some("^$third-party")).unwrap();
        rules.respect_exceptions();
        assert_eq!(rules.hosts, HashSet::from(["track.example".to_owned()]));
        #[cfg(not(target_os = "windows"))]
        {
            let compiled = rules.compile();
            assert!(compiled.selectors("https://news.example/").is_empty());
            assert_eq!(compiled.selectors("https://other.example/"), [".advert"]);
        }
    }

    #[test]
    fn cached_filters_keep_the_first_applicable_rules() {
        let mut rules = RuleSource::default();
        let list: String = (0..405)
            .map(|i| format!("##.global{i}\nexample.com##.local{i}\n"))
            .collect();
        parse_list(list.as_bytes(), &mut rules, None).unwrap();
        parse_list("||ads.example^\n##.hidden".as_bytes(), &mut rules, None).unwrap();
        assert!(rules.hosts.is_empty());
        assert_eq!(rules.cosmetic_global.last().unwrap(), ".global399");
        assert_eq!(
            rules.cosmetic_by_host["example.com"].last().unwrap(),
            ".local199"
        );
    }

    #[test]
    fn incomplete_filter_input_fails_refresh() {
        let mut rules = RuleSource::default();
        assert!(parse_list(&b"##.ad\n\xff"[..], &mut rules, None).is_err());
        let oversized = std::io::repeat(b'!').take(16 * 1024 * 1024 + 1);
        assert!(parse_list(oversized, &mut rules, Some("^")).is_err());
    }

    #[test]
    fn ignores_cache_written_by_the_old_matcher() {
        let path = std::env::temp_dir().join(format!("ruzt-adblock-{}.json", std::process::id()));
        std::fs::write(
            &path,
            r#"{"fetched_at":1,"hosts":["127.0.0.1"],"cosmetic_global":[],"cosmetic_by_host":{}}"#,
        )
        .unwrap();
        let loaded = load_cache(&path);
        std::fs::remove_file(&path).unwrap();
        assert!(loaded.is_none());
    }

    #[test]
    fn seed_is_nonempty_and_blocks_wellknown() {
        let rules = RuleSource::seed().compile();
        assert!(rules.host_count >= 20);
        assert!(rules.should_block_url("https://google-analytics.com/track"));
    }
}
