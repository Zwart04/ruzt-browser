#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

//! Ruzt desktop — Phase-1 shell.
//!
//! Deliberately simple, mirroring the Search.dmg reference findings
//! (docs/REFERENCE_ANALYSIS.md): system engine only (wry = WebView2 on
//! Windows, WKWebView on macOS, WebKitGTK 4.1 on Linux), one compact
//! address row, content gets the rest of the window. Tabs are real
//! multi-tab state: inactive tabs run through `browser-core`'s lifecycle
//! and the adaptive memory manager can destroy idle background renderers
//! (metadata survives, renderer lazily recreated on switch-back).
//!
//! Known MVP limitations (documented, not hidden):
//! - wry does not expose WebView2 TrySuspendAsync, so `can_suspend=false`
//!   everywhere here: eviction = discard, never fake "sleep".
//! - Extensions: Windows loads unpacked WebView2 extensions from the Ruzt
//!   extensions dir; macOS/Linux run the injected Ruzt Extension Runtime
//!   (content scripts + chrome.storage/tabs subset, see `extensions`).
//!   Background/service workers unsupported there. Adblocking not wired yet.
//! - On Linux the focused WebKit view may consume Ctrl+L/Ctrl+T before
//!   winit sees them; accelerators work when the chrome bar has focus.

use std::time::{Instant, SystemTime, UNIX_EPOCH};

use browser_core::*;
#[cfg(target_os = "linux")]
use tao::{
    event::{ElementState, Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    keyboard::{KeyCode, ModifiersState},
    window::WindowBuilder,
};
#[cfg(not(target_os = "linux"))]
use winit::{
    application::ApplicationHandler,
    event::{ElementState, KeyEvent, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoopProxy},
    keyboard::{KeyCode, ModifiersState, PhysicalKey},
    window::{WindowAttributes, WindowId},
};
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{Rect, WebView, WebViewBuilder};

mod adblock;
mod extensions;
mod platform_window;
mod security;
mod session;
mod torrent;

use platform_window::PlatformWindow;

const SIDEBAR_W: f64 = 252.0;
const TOPBAR_H: f64 = 52.0;

/// Start page: `RUZT_START_URL` override (testing/packaging), else HOME_URL.
fn home_url() -> String {
    match std::env::var("RUZT_START_URL") {
        Ok(v) if !v.trim().is_empty() => v,
        _ => start_url_for(&load_settings().start_page.clone()),
    }
}

/// Window/taskbar icon from the bundled Ruzt logo.
#[cfg(target_os = "linux")]
fn window_icon() -> Option<tao::window::Icon> {
    const LOGO: &[u8] = include_bytes!("../../../assets/logo-square.png");
    let img = image::load_from_memory(LOGO).ok()?;
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width(), rgba.height());
    tao::window::Icon::from_rgba(rgba.into_raw(), w, h).ok()
}

/// Window/taskbar icon from the bundled Ruzt logo.
#[cfg(not(target_os = "linux"))]
fn window_icon() -> Option<winit::window::Icon> {
    const LOGO: &[u8] = include_bytes!("../../../assets/logo-square.png");
    let img = image::load_from_memory(LOGO).ok()?;
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width(), rgba.height());
    winit::window::Icon::from_rgba(rgba.into_raw(), w, h).ok()
}

#[derive(Clone, Debug)]
enum UserEvent {
    Navigate(String),
    Back,
    Forward,
    Reload,
    NewTab(Option<String>),
    SwitchTab(u64),
    CloseTab(u64),
    NavigateMain {
        tab_id: u64,
        url: String,
    }, // a tab view reports its committed main-frame URL
    ExtMessage {
        tab_id: u64,
        body: String,
    }, // extension-runtime IPC (macOS/Linux)
    ToggleSidebar,
    TogglePinActive,
    SwitchSpace(u64),
    DownloadStarted {
        label: String,
        detail: String,
    },
    DownloadFinished {
        label: String,
        success: bool,
    },
    TorrentAdd(String),
    WelcomeDone(String), // first-run setup finished (start-page choice)
    TorrentProgress {
        id: u64,
        label: String,
        status: String,
    },
    TorrentError {
        id: u64,
        msg: String,
    },
    OpenDownload(u64),
    ResizeSidebar(f64),
    RetryTab {
        tab_id: u64,
        url: String,
    },
    PageTitle {
        tab_id: u64,
        title: String,
    },
    LoadFailed {
        tab_id: u64,
        tls: bool,
        uri: String,
    },
    Favicon {
        tab_id: u64,
        host: String,
        icon: Option<String>,
    },
    FocusCheck(bool),
    CycleSearchEngine,
    SuggestVisible(bool),
    SuggestQuery(String),
    SuggestResults {
        q: String,
        items: Vec<String>,
    },
    CloseActiveTab,
    Wakeup,
    WinClose,
    WinMin,
    WinMax,
    WinFull,
    OpenExtDir,
    ExtInstall(String),
    ExtInstallDone {
        id: String,
        result: Result<String, String>,
    },
    ExtInstallBanner(String),
    ResizeTabbar(f64),
    TabbarResizeDone,
    DragWindow,
    ShowDownloads,
    ShowExtensions,
    MakeDefault,
    SwitchTabIndex(usize),
    ToggleSplit,
    PeekTab(u64),
    ToggleMute(u64),
    DiscardTab(u64),
    TaskToggle,
}

struct TabView {
    record: TabRecord,
    view: Option<WebView>, // None == discarded/unloaded (metadata only)
    icon: Option<String>,  // favicon data URL for the tab's current host
}

#[derive(Clone, Debug)]
struct SpaceDef {
    id: u64,
    name: &'static str,
    color: &'static str,
}

fn default_spaces() -> Vec<SpaceDef> {
    vec![
        SpaceDef {
            id: 1,
            name: "Personal",
            color: "#8fbcff",
        },
        SpaceDef {
            id: 2,
            name: "Work",
            color: "#7ee2a0",
        },
        SpaceDef {
            id: 3,
            name: "Study",
            color: "#ffd479",
        },
    ]
}

#[derive(Clone, Debug)]
struct DownloadItem {
    id: u64,
    label: String,
    status: String,
    detail: String,
    kind: &'static str, // "http" | "torrent"
}

/// Downloads land in ~/Downloads/Ruzt (created on first use).
fn downloads_dir() -> std::path::PathBuf {
    let base = std::env::var("RUZT_DOWNLOADS_DIR")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var("HOME").ok().map(|h| {
                #[cfg(target_os = "windows")]
                {
                    std::path::PathBuf::from(h).join("Downloads").join("Ruzt")
                }
                #[cfg(not(target_os = "windows"))]
                {
                    std::path::PathBuf::from(h).join("Downloads").join("Ruzt")
                }
            })
        })
        .unwrap_or_else(|| std::path::PathBuf::from("Downloads/Ruzt"));
    let _ = std::fs::create_dir_all(&base);
    base
}

fn unique_download_path(url: &str, suggested: &std::path::Path) -> std::path::PathBuf {
    let mut name = suggested
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            url.rsplit('/')
                .next()
                .map(|s| s.split('?').next().unwrap_or("download").to_string())
        })
        .unwrap_or_else(|| "download".to_string());
    if name.is_empty() || name == "/" {
        name = "download".to_string();
    }
    let dir = downloads_dir();
    let mut candidate = dir.join(&name);
    let mut n = 1u32;
    while candidate.exists() {
        let (stem, ext) = match name.rsplit_once('.') {
            Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
            _ => (name.clone(), String::new()),
        };
        candidate = dir.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    candidate
}

fn open_download_path(path: &str) {
    let p = std::path::Path::new(path);
    let target = if p.is_dir() {
        p.to_path_buf()
    } else {
        p.parent()
            .map(|x| x.to_path_buf())
            .unwrap_or_else(|| p.to_path_buf())
    };
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(&target).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(&target).spawn();
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("explorer").arg(&target).spawn();
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum SidebarMode {
    #[default]
    Full,
    Icons,
    Hidden,
}

#[derive(Default)]
struct App {
    window: Option<PlatformWindow>,
    chrome: Option<WebView>, // sidebar view (kept name from Phase-1 chrome)
    topbar: Option<WebView>,
    settings: Settings,
    layout_strip: bool,
    theme_dark: bool,
    last_theme_check: Option<Instant>,
    sidebar_mode: SidebarMode,
    sidebar_width_override: Option<f64>,
    sidebar_anim_width: f64,
    sync_signature: std::cell::RefCell<String>,
    spaces: Vec<SpaceDef>,
    active_space: u64,
    downloads: Vec<DownloadItem>,
    next_download_id: u64,
    last_relayout: Option<Instant>,
    split_tab: Option<TabId>,
    peek_view: Option<WebView>,
    peek_tab: Option<TabId>,
    last_session_json: String,
    torrent_tx: Option<std::sync::mpsc::Sender<torrent::TorrentCmd>>,
    tabs: Vec<TabView>,
    active_tab: Option<TabId>,
    next_tab_id: u64,
    next_handle: u64,
    modifiers: ModifiersState,
    last_eviction_check: Option<Instant>,
    budget: Option<MemoryBudget>,
    proxy: Option<EventLoopProxy<UserEvent>>,
    extensions_list: Vec<extensions::ExtensionInfo>,
    /// Focus the address bar on upcoming Wakeups (startup/new tab).
    focus_address_pending: bool,
    /// Suggestions dropdown is open (topbar view grows to fit it).
    suggest_open: bool,
    /// Tab-strip row height (tabstrip layout only; 28..=84, persisted).
    tabstrip_h: f64,
    /// A resize/focus event asked for a delayed relayout (see Wakeup arm).
    relayout_until: Option<Instant>,
    focus_attempts: u8,
    /// host -> favicon data URL (None = fetch failed; don't retry this run)
    favicon_cache: std::collections::HashMap<String, Option<String>>,
    favicon_pending: std::collections::HashSet<String>,
}

/// Move a background tab's view offscreen instead of hiding it.
/// `set_visible(false)` destroys the GTK/GLX surface, which raced winit's
/// X11 input-focus handling into a GLXBadWindow panic on this host.
/// A 1x1 view far offscreen keeps the surface alive (cheap) until the
/// memory manager discards the renderer entirely.
fn hide_view_offscreen(window: &PlatformWindow, v: &WebView) {
    let _ = v.set_bounds(Rect {
        position: LogicalPosition::new(-10000.0, -10000.0).into(),
        size: LogicalSize::new(1.0, 1.0).into(),
    });
    window.move_view(v, -10000, -10000);
}

fn now_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn total_ram_mib() -> u64 {
    // Linux path; other platforms fall back to an 8 GiB assumption used
    // only to pick a starting budget tier (documented approximation).
    #[cfg(target_os = "linux")]
    {
        if let Ok(meminfo) = std::fs::read_to_string("/proc/meminfo") {
            for line in meminfo.lines() {
                if let Some(rest) = line.strip_prefix("MemTotal:") {
                    let kib: u64 = rest
                        .split_whitespace()
                        .next()
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0);
                    if kib > 0 {
                        return kib / 1024;
                    }
                }
            }
        }
    }
    8 * 1024
}

/// Well-known bare words that mean "take me to that site", so typing
/// `youtube` lands on YouTube instead of a search-results page whose top
/// hit is a developer subdomain. Only single-token input is matched.
fn known_site(token: &str) -> Option<&'static str> {
    Some(match token {
        "youtube" | "yt" => "www.youtube.com",
        "google" => "www.google.com",
        "gmail" => "mail.google.com",
        "maps" => "maps.google.com",
        "drive" => "drive.google.com",
        "facebook" | "fb" => "www.facebook.com",
        "instagram" | "ig" => "www.instagram.com",
        "tiktok" => "www.tiktok.com",
        "twitter" => "twitter.com",
        "x" => "x.com",
        "github" => "github.com",
        "gitlab" => "gitlab.com",
        "wikipedia" => "www.wikipedia.org",
        "reddit" => "www.reddit.com",
        "amazon" => "www.amazon.com",
        "tokopedia" => "www.tokopedia.com",
        "shopee" => "shopee.co.id",
        "detik" => "www.detik.com",
        "kompas" => "www.kompas.com",
        "whatsapp" | "wa" => "www.whatsapp.com",
        "telegram" => "web.telegram.org",
        "spotify" => "open.spotify.com",
        "netflix" => "www.netflix.com",
        "twitch" => "www.twitch.tv",
        "discord" => "discord.com",
        "linkedin" => "www.linkedin.com",
        "pinterest" => "www.pinterest.com",
        "bing" => "www.bing.com",
        "duckduckgo" | "ddg" => "duckduckgo.com",
        "yahoo" => "www.yahoo.com",
        "outlook" => "outlook.live.com",
        "chatgpt" => "chatgpt.com",
        "canva" => "www.canva.com",
        "figma" => "www.figma.com",
        "zoom" => "zoom.us",
        "medium" => "medium.com",
        "stackoverflow" => "stackoverflow.com",
        _ => return None,
    })
}

/// Turn user input into a URL the way Search/Safari do: schemeful strings
/// pass through, hostnames get https://, well-known bare words go straight
/// to their site, everything else is a search on the chosen engine.
fn normalize_with(input: &str, engine: &str) -> String {
    let t = input.trim();
    if t.is_empty() {
        return home_url();
    }
    if t.contains("://") {
        return t.to_string();
    }
    let single_token = !t.contains(' ') && !t.contains('.') && !t.starts_with('.') && !t.is_empty();
    if single_token {
        if let Some(site) = known_site(&t.to_ascii_lowercase()) {
            return format!("https://{site}");
        }
    }
    let looks_like_host = !t.contains(' ') && t.contains('.') && !t.starts_with('.');
    if looks_like_host {
        format!("https://{t}")
    } else {
        let q = urlencoding(t);
        match engine {
            "google" => format!("https://www.google.com/search?q={q}"),
            "bing" => format!("https://www.bing.com/search?q={q}"),
            _ => format!("https://duckduckgo.com/?q={q}"),
        }
    }
}

/// Host part of an http(s) URL, for favicon fetching.
fn url_host(url: &str) -> Option<String> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return None;
    }
    let rest = url.split("://").nth(1)?;
    let host = rest.split('/').next()?.split(['?', '#', ':']).next()?;
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

/// Fetch `https://<host>/favicon.ico` on a background thread and report
/// back a data URL (the shell never uses third-party favicon services).
fn spawn_favicon_fetch(proxy: EventLoopProxy<UserEvent>, tab_id: u64, host: String) {
    std::thread::spawn(move || {
        let icon = fetch_favicon(&host);
        let _ = proxy.send_event(UserEvent::Favicon { tab_id, host, icon });
    });
}

fn fetch_favicon(host: &str) -> Option<String> {
    fetch_favicon_scheme(host, "https").or_else(|| fetch_favicon_scheme(host, "http"))
}

fn fetch_favicon_scheme(host: &str, scheme: &str) -> Option<String> {
    use base64::Engine as _;
    use std::io::Read as _;
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(6)))
        .build()
        .new_agent();
    let resp = agent
        .get(&format!("{scheme}://{host}/favicon.ico"))
        .header(
            "User-Agent",
            "RuztBrowser/0.1 (+https://github.com/Zwart04/ruzt-browser)",
        )
        .call()
        .ok()?;
    let mut buf = Vec::new();
    resp.into_body()
        .into_reader()
        .take(65_536)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.is_empty() || buf.len() > 65_536 {
        return None;
    }
    let mime = if buf.starts_with(b"\x89PNG") {
        "image/png"
    } else if buf.starts_with(&[0xff, 0xd8]) {
        "image/jpeg"
    } else if buf.starts_with(b"GIF8") {
        "image/gif"
    } else if buf.starts_with(&[0, 0, 1, 0]) || buf.starts_with(&[0, 0, 2, 0]) {
        "image/x-icon"
    } else if String::from_utf8_lossy(&buf[..buf.len().min(512)]).contains("<svg") {
        "image/svg+xml"
    } else {
        return None;
    };
    Some(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&buf)
    ))
}

/// Search suggestions from the active engine (best-effort; empty on failure).
fn fetch_suggestions(engine: &str, q: &str) -> Vec<String> {
    use std::io::Read as _;
    let enc = urlencoding(q);
    let url = match engine {
        "google" => format!("https://www.google.com/complete/search?client=firefox&q={enc}"),
        "bing" => format!("https://www.bing.com/AS/Suggestions?qry={enc}&type=AS&nn=8"),
        _ => format!("https://duckduckgo.com/ac/?q={enc}&type=list"),
    };
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(5)))
        .build()
        .new_agent();
    let resp = match agent
        .get(&url)
        .header("User-Agent", "Mozilla/5.0 RuztBrowser")
        .call()
    {
        Ok(r) => r,
        Err(_) => return Vec::new(),
    };
    let mut buf = Vec::new();
    if resp
        .into_body()
        .into_reader()
        .take(65_536)
        .read_to_end(&mut buf)
        .is_err()
    {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&buf);
    // Tolerate a JSONP-ish wrapper by slicing the outermost array.
    let start = text.find('[').unwrap_or(0);
    let end = text.rfind(']').map(|i| i + 1).unwrap_or(text.len());
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text[start..end]) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(arr) = v.get(1).and_then(|x| x.as_array()) {
        for item in arr {
            let s = item.as_str().map(|s| s.to_string()).or_else(|| {
                // Bing variants: {"txt": "..."}, ["...", ...], or plain strings.
                item.get("txt")
                    .and_then(|x| x.as_str())
                    .or_else(|| item.get(0).and_then(|x| x.as_str()))
                    .map(|s| s.to_string())
            });
            if let Some(s) = s {
                if !s.is_empty() && s != q {
                    out.push(s);
                }
            }
            if out.len() >= 7 {
                break;
            }
        }
    }
    out
}

fn urlencoding(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn js_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

const SIDEBAR_HTML: &str = include_str!("../assets/sidebar.html");
const TOPBAR_HTML: &str = include_str!("../assets/topbar.html");
const WELCOME_HTML: &str = include_str!("../assets/welcome.html");
const NEW_TAB_HTML: &str = include_str!("../assets/newtab.html");
/// Internal sentinel URL for the first-run welcome tab (never navigated to).
const WELCOME_SENTINEL: &str = "ruzt://welcome";
/// Internal sentinel URL for new-tab pages (never navigated to). Explicit
/// new tabs open this page; the startup/first tab opens the configured
/// start page instead, like other browsers.
const NEW_TAB_URL: &str = "ruzt://newtab";
/// Internal sentinel URL for the extensions page (tabstrip layout).
const EXT_URL: &str = "ruzt://extensions";

fn new_tab_html(engine: &str) -> String {
    let action = match engine {
        "google" => "https://www.google.com/search",
        "bing" => "https://www.bing.com/search",
        _ => "https://duckduckgo.com/",
    };
    NEW_TAB_HTML.replace("__RUZT_SEARCH_ACTION__", action)
}

/// Address-bar text for a tab record URL (internal pages show empty).
fn address_display(url: &str) -> &str {
    if url == NEW_TAB_URL || url == EXT_URL {
        ""
    } else {
        url
    }
}

/// Internal extensions page (tabstrip layout; sidebar layout uses the
/// sidebar panel instead). Lists unpacked extensions from the
/// extensions folder, with links to the Chrome Web Store and the
/// folder itself.
fn extensions_page_html(list: &[extensions::ExtensionInfo]) -> String {
    let dir = extensions::extensions_dir();
    let mut rows = String::new();
    if list.is_empty() {
        rows.push_str(
            "<p class=\"none\">No extensions installed yet. Browse the Chrome Web \
             Store, download a CRX, unzip it, and put its folder into the \
             extensions folder below — then reopen this page.</p>",
        );
    }
    for e in list {
        let bg = if e.background.is_some() {
            " · background declared (not run by this runtime)"
        } else {
            ""
        };
        rows.push_str(&format!(
            "<div class=\"row\"><div class=\"nm\">{}</div><div class=\"dt\">v{} · {} content script(s){} · {}</div></div>",
            html_escape(e.manifest_name.as_deref().unwrap_or(&e.dir_name)),
            html_escape(e.manifest_version.as_deref().unwrap_or("?")),
            e.content_scripts.len(),
            bg,
            html_escape(&e.dir_name)
        ));
    }
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>Extensions</title><style>\
         html,body{{margin:0;font:14px -apple-system,system-ui,\"Segoe UI\",sans-serif;background:#f4f4f6;color:#17171a}}\
         main{{max-width:640px;margin:40px auto;padding:0 20px}}\
         h1{{font-size:20px;margin:0 0 4px}} .sub{{opacity:.65;font-size:12.5px;margin:0 0 20px}}\
         .row{{background:#fff;border-radius:10px;padding:10px 14px;margin:0 0 8px;box-shadow:0 1px 4px rgba(0,0,0,.08)}}\
         .nm{{font-weight:650}} .dt{{opacity:.65;font-size:12px;margin-top:2px}} .none{{opacity:.75;line-height:1.5}}\
         .btns{{display:flex;gap:8px;margin:18px 0;flex-wrap:wrap}}\
         .btn{{background:#17171a;color:#fff;border:0;border-radius:9px;padding:9px 14px;font-size:13px;cursor:pointer;text-decoration:none}}\
         .note{{opacity:.65;font-size:12px;line-height:1.55}}\
         code{{font-family:ui-monospace,monospace;font-size:11.5px}}\
         @media (prefers-color-scheme:dark){{html,body{{background:#17171a;color:#ececf0}} .row{{background:rgba(255,255,255,.08);box-shadow:none}} .btn{{background:rgba(255,255,255,.12)}}}}\
         </style></head><body><main>\
         <h1>Extensions</h1><p class=\"sub\">Unpacked Chrome extensions from <code>{}</code></p>\
         {rows}\
         <div class=\"btns\"><a class=\"btn\" href=\"https://chromewebstore.google.com/category/extensions\">Chrome Web Store</a>\
         <button class=\"btn\" onclick=\"window.ipc.postMessage('extdir')\">Open extensions folder</button></div>\
         <div class=\"btns\"><input id=\"extid\" placeholder=\"Extension ID (32 letters from the store URL)\" spellcheck=\"false\" style=\"flex:1;min-width:200px;border-radius:9px;padding:9px 12px;font-size:13px;border:1px solid rgba(127,127,127,.35);background:transparent;color:inherit\">\
         <button class=\"btn\" onclick=\"var v=document.getElementById('extid').value.trim(); if(v) window.ipc.postMessage('extinstall:'+v);\">Install by ID</button></div>\
         <p class=\"note\">Install by ID downloads the CRX from the Chrome Web Store update service and unpacks it into the folder above. Or download a CRX yourself, unzip it, and copy its folder there manually. New tabs pick up content scripts automatically (reload existing pages to apply). Ruzt is not Chromium: the store's own &quot;Add to Chrome&quot; install cannot run here, and background service workers are not supported by this engine. On Windows, WebView2 loads unpacked extensions natively.</p>\
         </main></body></html>",
        html_escape(&dir.display().to_string()),
        rows = rows
    )
}

/// JSON array (as JS source) of extension summaries for the sidebar panel.
fn ext_items_json(list: &[extensions::ExtensionInfo]) -> String {
    let items: Vec<String> = list
        .iter()
        .map(|e| {
            format!(
                "{{\"name\":{},\"ver\":{},\"scripts\":{},\"bg\":{},\"dir\":{}}}",
                js_str(e.manifest_name.as_deref().unwrap_or(&e.dir_name)),
                js_str(e.manifest_version.as_deref().unwrap_or("?")),
                e.content_scripts.len(),
                e.background.is_some(),
                js_str(&e.dir_name)
            )
        })
        .collect();
    items.join(",")
}

/// Per-OS config dir for Ruzt state (welcome marker today, settings later).
fn config_dir_path() -> std::path::PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return std::path::PathBuf::from(appdata).join("Ruzt");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return std::path::PathBuf::from(home).join("Library/Application Support/Ruzt");
        }
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return std::path::PathBuf::from(xdg).join("ruzt");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return std::path::PathBuf::from(home).join(".config/ruzt");
    }
    std::path::PathBuf::from(".ruzt-config")
}

/// Append a line to `<config>/Ruzt/ruzst.log` so silent GUI launch
/// failures are diagnosable after the fact.
fn startup_log(msg: &str) {
    let path = config_dir_path().join("ruzt.log");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let line = format!("{} {msg}\n", now_s());
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = f.write_all(line.as_bytes());
    }
}

/// Fatal startup path: log + visible dialog (zenity when present) + exit 2.
/// A GUI double-click launch has no terminal, so stderr alone looks like
/// "the app does not open" — the dialog makes the reason visible.
fn fatal_exit(msg: &str) -> ! {
    eprintln!("[ruzt] FATAL: {msg}");
    startup_log(&format!("FATAL: {msg}"));
    #[cfg(target_os = "linux")]
    {
        if let Some(zenity) = find_in_path("zenity") {
            let _ = std::process::Command::new(zenity)
                .arg("--error")
                .arg("--title=Ruzt Browser")
                .arg(format!("--text={msg}"))
                .spawn();
        }
    }
    std::process::exit(2);
}

fn default_search_engine() -> String {
    "duckduckgo".to_string()
}

fn default_tabstrip_h() -> f64 {
    40.0
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct Settings {
    start_page: String,
    layout: String,
    tab_icons: String,
    controls: String,
    #[serde(default = "default_search_engine")]
    search_engine: String,
    /// Tab-strip row height in tabstrip layout (draggable, clamped).
    #[serde(default = "default_tabstrip_h")]
    tabstrip_h: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            start_page: "duckduckgo".to_string(),
            layout: "sidebar".to_string(),
            tab_icons: "site".to_string(),
            controls: "native".to_string(),
            search_engine: default_search_engine(),
            tabstrip_h: default_tabstrip_h(),
        }
    }
}

fn settings_path() -> std::path::PathBuf {
    config_dir_path().join("settings.json")
}

fn load_settings() -> Settings {
    match std::fs::read_to_string(settings_path()) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => Settings::default(),
    }
}

fn save_settings(settings: &Settings) {
    let path = settings_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(text) = serde_json::to_string_pretty(settings) {
        let _ = std::fs::write(&path, text);
    }
}

fn start_url_for(choice: &str) -> String {
    match choice {
        "google" => "https://www.google.com/".to_string(),
        "bing" => "https://www.bing.com/".to_string(),
        _ => "https://duckduckgo.com/".to_string(),
    }
}

/// Does the OS currently prefer a dark appearance?
/// Linux: freedesktop portal color-scheme, then gsettings/GTK fallback.
/// macOS: AppleInterfaceStyle. Windows: AppsUseLightTheme registry value.
/// Falls back to light.
fn system_prefers_dark() -> bool {
    #[cfg(target_os = "linux")]
    {
        // xdg-desktop-portal is the cross-desktop source of truth (GNOME,
        // KDE, etc.). `gsettings` only reflects GNOME and returned light
        // on KDE even when the desktop was dark.
        if let Some(dark) = portal_prefers_dark() {
            return dark;
        }
        if let Ok(out) = std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "color-scheme"])
            .output()
        {
            let v = String::from_utf8_lossy(&out.stdout).to_lowercase();
            if v.contains("prefer-dark") {
                return true;
            }
            if v.contains("prefer-light") {
                return false;
            }
        }
        if let Ok(out) = std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "gtk-theme"])
            .output()
        {
            let v = String::from_utf8_lossy(&out.stdout).to_lowercase();
            return v.contains("dark");
        }
        use gtk::prelude::*;
        if let Some(settings) = gtk::Settings::default() {
            if settings.is_gtk_application_prefer_dark_theme() {
                return true;
            }
            if let Some(theme) = settings.gtk_theme_name() {
                return theme.to_ascii_lowercase().contains("dark");
            }
        }
        false
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("defaults")
            .args(["read", "-g", "AppleInterfaceStyle"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).contains("Dark"))
            .unwrap_or(false)
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("reg")
            .args([
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                "/v",
                "AppsUseLightTheme",
            ])
            .output()
            .map(|o| {
                let v = String::from_utf8_lossy(&o.stdout);
                v.contains("0x0") && !v.contains("0x1")
            })
            .unwrap_or(false)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        false
    }
}

fn welcome_marker_path() -> std::path::PathBuf {
    config_dir_path().join("welcome.done")
}

/// First run = no marker yet and no explicit start URL override.
fn welcome_needed() -> bool {
    std::env::var("RUZT_START_URL")
        .map(|v| v.trim().is_empty())
        .unwrap_or(true)
        && !welcome_marker_path().exists()
}

const ERROR_HTML: &str = include_str!("../assets/error.html");

/// Escape text/attribute values before inserting them into the local
/// error page. The URL comes from the web and must never become markup or
/// executable script inside Ruzt's privileged error page.
fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// Local error page shown when the engine reports a TLS/ load failure.
/// Certificate validation is NEVER disabled; this page only explains
/// the failure and offers an explicit user retry (or insecure HTTP).
fn error_html_kind(url: &str, tls: bool) -> String {
    let host = url
        .split("://")
        .nth(1)
        .map(|rest| rest.split('/').next().unwrap_or(rest))
        .unwrap_or(url);
    let http = url
        .strip_prefix("https://")
        .map(|rest| format!("http://{rest}"))
        .unwrap_or_default();
    let host_esc = html_escape(host);
    let (heading, detail) = if tls {
        (
            "This site can&rsquo;t be reached securely",
            format!(
                "Ruzt stopped loading <code>{host_esc}</code> because the connection&rsquo;s certificate could not be verified. This can happen on networks that intercept encrypted traffic (some ISPs and public Wi-Fi do this). Ruzt will not silently ignore certificate errors."
            ),
        )
    } else {
        (
            "This site can&rsquo;t be reached",
            format!(
                "Ruzt could not load <code>{host_esc}</code>. Check the address and your connection, then try again."
            ),
        )
    };
    ERROR_HTML
        .replace("__HEADING__", heading)
        .replace("__DETAIL__", &detail)
        .replace("__HOST__", &host_esc)
        .replace("__URL_ATTR__", &html_escape(url))
        .replace("__HTTP_ATTR__", &html_escape(&http))
        .replace("__URL_TEXT__", &html_escape(url))
}

/// TLS/certificate failure page (certificate validation is never bypassed).
fn error_html_for(url: &str) -> String {
    error_html_kind(url, true)
}

/// Generic load-failure page (DNS, connection refused, server error, ...).
fn error_html_generic(url: &str) -> String {
    error_html_kind(url, false)
}

fn is_tls_error_title(title: &str) -> bool {
    let t = title.trim().trim_matches('"');
    t.contains("Unacceptable TLS certificate")
        || t.contains("Web page not available")
        || t.contains("Problem loading page")
        || t.contains("can't be reached")
        || t.contains("can’t be reached")
}

/// Map one chrome IPC message (sidebar or topbar) to a UserEvent.
/// The if-chain reads better than combinator maps for protocol dispatch.
#[allow(clippy::manual_map)]
fn chrome_ipc_event(body: &str) -> Option<UserEvent> {
    if body == "back" {
        Some(UserEvent::Back)
    } else if body == "forward" {
        Some(UserEvent::Forward)
    } else if body == "reload" {
        Some(UserEvent::Reload)
    } else if body == "newtab" {
        Some(UserEvent::NewTab(None))
    } else if body == "toggle_sidebar" {
        Some(UserEvent::ToggleSidebar)
    } else if body == "winclose" {
        Some(UserEvent::WinClose)
    } else if body == "winmin" {
        Some(UserEvent::WinMin)
    } else if body == "winmax" {
        Some(UserEvent::WinMax)
    } else if body == "winfull" {
        Some(UserEvent::WinFull)
    } else if body == "extstore" {
        Some(UserEvent::NewTab(Some(
            "https://chromewebstore.google.com/category/extensions".to_string(),
        )))
    } else if body == "extdir" {
        Some(UserEvent::OpenExtDir)
    } else if let Some(id) = body.strip_prefix("extinstall:") {
        Some(UserEvent::ExtInstall(id.trim().to_string()))
    } else if body == "tabbarresizedone" {
        Some(UserEvent::TabbarResizeDone)
    } else if let Some(h) = body
        .strip_prefix("tabbarresize:")
        .and_then(|s| s.parse::<f64>().ok())
    {
        Some(UserEvent::ResizeTabbar(h))
    } else if body == "drag_window" {
        Some(UserEvent::DragWindow)
    } else if body == "split" {
        Some(UserEvent::ToggleSplit)
    } else if body == "task" {
        Some(UserEvent::TaskToggle)
    } else if let Some(id) = body
        .strip_prefix("peek:")
        .and_then(|s| s.parse::<u64>().ok())
    {
        Some(UserEvent::PeekTab(id))
    } else if let Some(id) = body
        .strip_prefix("mute:")
        .and_then(|s| s.parse::<u64>().ok())
    {
        Some(UserEvent::ToggleMute(id))
    } else if let Some(id) = body
        .strip_prefix("discard:")
        .and_then(|s| s.parse::<u64>().ok())
    {
        Some(UserEvent::DiscardTab(id))
    } else if body == "show_downloads" {
        Some(UserEvent::ShowDownloads)
    } else if body == "close_active" {
        Some(UserEvent::CloseActiveTab)
    } else if let Some(n) = body
        .strip_prefix("tabindex:")
        .and_then(|s| s.parse::<usize>().ok())
    {
        Some(UserEvent::SwitchTabIndex(n))
    } else if let Some(q) = body.strip_prefix("suggestq:") {
        Some(UserEvent::SuggestQuery(q.to_string()))
    } else if let Some(v) = body.strip_prefix("suggest:") {
        Some(UserEvent::SuggestVisible(v == "1"))
    } else if body == "cycle_engine" {
        Some(UserEvent::CycleSearchEngine)
    } else if body == "ext_menu" {
        Some(UserEvent::ShowExtensions)
    } else if body == "home" {
        Some(UserEvent::Navigate(home_url()))
    } else if body == "toggle_pin" {
        Some(UserEvent::TogglePinActive)
    } else if let Some(u) = body.strip_prefix("nav:") {
        Some(UserEvent::Navigate(u.to_string()))
    } else if let Some(id) = body
        .strip_prefix("tab:")
        .and_then(|s| s.parse::<u64>().ok())
    {
        Some(UserEvent::SwitchTab(id))
    } else if let Some(id) = body
        .strip_prefix("close:")
        .and_then(|s| s.parse::<u64>().ok())
    {
        Some(UserEvent::CloseTab(id))
    } else if let Some(id) = body
        .strip_prefix("space:")
        .and_then(|s| s.parse::<u64>().ok())
    {
        Some(UserEvent::SwitchSpace(id))
    } else if let Some(m) = body.strip_prefix("magnet:") {
        Some(UserEvent::TorrentAdd(m.to_string()))
    } else if let Some(w) = body
        .strip_prefix("resize:")
        .and_then(|s| s.parse::<f64>().ok())
    {
        Some(UserEvent::ResizeSidebar(w))
    } else if let Some(id) = body.strip_prefix("dl:").and_then(|s| s.parse::<u64>().ok()) {
        Some(UserEvent::OpenDownload(id))
    } else {
        None
    }
}

impl App {
    fn sidebar_target_width(&self) -> f64 {
        if self.layout_strip {
            return 0.0;
        }
        match self.sidebar_mode {
            SidebarMode::Full => self.sidebar_width_override.unwrap_or(SIDEBAR_W),
            SidebarMode::Icons => 64.0,
            SidebarMode::Hidden => 0.0,
        }
    }

    fn sidebar_width(&self) -> f64 {
        self.sidebar_anim_width
    }

    /// One animation step toward the target width. Returns true while
    /// still animating (caller keeps the event loop waking up).
    fn step_sidebar_animation(&mut self) -> bool {
        let target = self.sidebar_target_width();
        let diff = target - self.sidebar_anim_width;
        if diff.abs() < 1.0 {
            if self.sidebar_anim_width != target {
                self.sidebar_anim_width = target;
                self.layout_all();
            }
            return false;
        }
        self.sidebar_anim_width += diff * 0.35;
        self.layout_all();
        true
    }

    /// Search layout (screenshots on searchbrowser.app + REA strings):
    /// sidebar on the LEFT tinted by the active space, address row across
    /// the top of the content column, spaces as dots in the sidebar.
    fn sidebar_bounds(&self, _w: f64, h: f64) -> Rect {
        Rect {
            position: LogicalPosition::new(0.0, 0.0).into(),
            size: LogicalSize::new(self.sidebar_width(), h).into(),
        }
    }

    fn topbar_h(&self) -> f64 {
        let base = if self.layout_strip {
            TOPBAR_H + self.tabstrip_h.clamp(28.0, 84.0)
        } else {
            TOPBAR_H
        };
        // The suggestions dropdown lives inside the topbar view, so the
        // view grows while it is open (overlaying the page top).
        base + if self.suggest_open { 184.0 } else { 0.0 }
    }

    fn topbar_bounds(&self, w: f64, _h: f64) -> Rect {
        let x = self.sidebar_width();
        Rect {
            position: LogicalPosition::new(x, 0.0).into(),
            size: LogicalSize::new((w - x).max(1.0), self.topbar_h()).into(),
        }
    }

    fn main_bounds(&self, w: f64, h: f64) -> Rect {
        let x = self.sidebar_width();
        Rect {
            position: LogicalPosition::new(x, self.topbar_h()).into(),
            size: LogicalSize::new((w - x).max(1.0), (h - self.topbar_h()).max(1.0)).into(),
        }
    }

    fn layout_all(&self) {
        let Some(window) = &self.window else { return };
        // Content-area size (extents-free), falling back to the window's
        // logical inner size before the GtkFixed has been allocated.
        // Per-dimension minimum of the two: after a shrink the GtkFixed
        // allocation can lag at its old requisition height while the
        // window itself is already smaller (and vice versa on grow);
        // the smaller value is the one the user actually sees.
        let size = match window.content_size() {
            Some((w, h)) => {
                let inner = window.inner_size().to_logical::<f64>(window.scale_factor());
                LogicalSize::new(w.min(inner.width), h.min(inner.height))
            }
            None => window.inner_size().to_logical::<f64>(window.scale_factor()),
        };
        let scale = window.scale_factor();
        // Bounds are applied only when the current allocation differs:
        // redundant set_bounds/move calls trigger container reallocations,
        // and on Wayland those feed frame extents back as endless growth
        // (window widens every layout pass until the renderer dies).
        // Steady state must be call-free. Size requests track the desired
        // bounds (applied only on mismatch, like the bounds themselves),
        // so container reallocations restore the same geometry; the
        // window's small minimum size is bounded separately via the tao
        // builder (`with_min_inner_size`). move_view runs only when the
        // stored position actually changes: it queues a reallocation.
        if let Some(sidebar) = &self.chrome {
            let b = self.sidebar_bounds(size.width, size.height);
            let p = b.position.to_logical::<i32>(scale);
            let s = b.size.to_logical::<i32>(scale);
            let before = window.allocation_of(sidebar);
            if before != Some((p.x, p.y, s.width, s.height)) {
                let _ = sidebar.set_bounds(b);
                if before.map(|a| (a.0, a.1)) != Some((p.x, p.y)) {
                    window.move_view(sidebar, p.x, p.y);
                }
                window.request_size(sidebar, s.width, s.height);
            }
        }
        if let Some(topbar) = &self.topbar {
            let b = self.topbar_bounds(size.width, size.height);
            let p = b.position.to_logical::<i32>(scale);
            let s = b.size.to_logical::<i32>(scale);
            let before = window.allocation_of(topbar);
            if before != Some((p.x, p.y, s.width, s.height)) {
                let _ = topbar.set_bounds(b);
                if before.map(|a| (a.0, a.1)) != Some((p.x, p.y)) {
                    window.move_view(topbar, p.x, p.y);
                }
                window.request_size(topbar, s.width, s.height);
            }
        }
        let cx = self.sidebar_width();
        let cy = self.topbar_h();
        let cw = (size.width - cx).max(1.0);
        let ch = (size.height - cy).max(1.0);
        let split_active = self
            .split_tab
            .and_then(|id| self.tabs.iter().find(|t| t.record.id == id))
            .map(|t| t.view.is_some())
            .unwrap_or(false)
            && self.active_tab.is_some();
        let left_w = if split_active { cw * 0.55 } else { cw };
        for t in &self.tabs {
            if let Some(v) = &t.view {
                let rect = if Some(t.record.id) == self.active_tab {
                    Some(Rect {
                        position: LogicalPosition::new(cx, cy).into(),
                        size: LogicalSize::new(left_w, ch).into(),
                    })
                } else if split_active && Some(t.record.id) == self.split_tab {
                    Some(Rect {
                        position: LogicalPosition::new(cx + left_w, cy).into(),
                        size: LogicalSize::new((cw - left_w).max(1.0), ch).into(),
                    })
                } else {
                    None
                };
                if let Some(rect) = rect {
                    let p = rect.position.to_logical::<i32>(scale);
                    let s = rect.size.to_logical::<i32>(scale);
                    let before = window.allocation_of(v);
                    if before != Some((p.x, p.y, s.width, s.height)) {
                        let _ = v.set_bounds(rect);
                        if before.map(|a| (a.0, a.1)) != Some((p.x, p.y)) {
                            window.move_view(v, p.x, p.y);
                        }
                        window.request_size(v, s.width, s.height);
                    }
                }
            }
        }
        if let Some(peek) = &self.peek_view {
            let pw = cw * 0.62;
            let ph = ch * 0.72;
            let px = cx + (cw - pw) / 2.0;
            let py = cy + (ch - ph) / 2.0;
            let rect = Rect {
                position: LogicalPosition::new(px, py).into(),
                size: LogicalSize::new(pw.max(1.0), ph.max(1.0)).into(),
            };
            let p = rect.position.to_logical::<i32>(scale);
            let s = rect.size.to_logical::<i32>(scale);
            let before = window.allocation_of(peek);
            if before != Some((p.x, p.y, s.width, s.height)) {
                let _ = peek.set_bounds(rect);
                if before.map(|a| (a.0, a.1)) != Some((p.x, p.y)) {
                    window.move_view(peek, p.x, p.y);
                }
                window.request_size(peek, s.width, s.height);
            }
        }
    }

    fn tab_json(&self, t: &TabView) -> String {
        let on = Some(t.record.id) == self.active_tab;
        format!(
            "{{\"id\":{},\"url\":{},\"title\":{},\"on\":{},\"muted\":{},\"state\":{},\"live\":{},\"est\":{},\"icon\":{}}}",
            t.record.id.0,
            js_str(&t.record.url),
            js_str(&t.record.title),
            on,
            t.record.muted,
            js_str(&format!("{:?}", t.record.state)),
            t.view.is_some(),
            t.record.estimated_renderer_mib.map(|v| v.to_string()).unwrap_or_else(|| "null".to_string()),
            js_str(t.icon.as_deref().unwrap_or(""))
        )
    }

    fn sync_chrome(&self) {
        // Throttle: skip rebuilds when nothing rendered has changed
        // (navigation fires many times per page load).
        {
            let mut sig = String::new();
            sig.push_str(&format!(
                "{:?}|{:?}|{}|",
                self.sidebar_mode, self.active_tab, self.active_space
            ));
            for t in &self.tabs {
                sig.push_str(&format!(
                    "{}:{}:{}:{}:{}:{}:{:?}:{};",
                    t.record.id.0,
                    t.record.url,
                    t.record.title,
                    t.record.pinned,
                    t.record.space_id.0,
                    t.record.muted,
                    t.record.state,
                    t.icon.is_some()
                ));
            }
            for d in &self.downloads {
                sig.push_str(&format!("D{}:{}:{};", d.id, d.label, d.status));
            }
            sig.push_str(&format!(
                "|ext{}|strip={}|dark={}|icons={}|ctl={}|eng={}",
                self.extensions_list.len(),
                self.layout_strip,
                self.theme_dark,
                self.settings.tab_icons,
                self.settings.controls,
                self.settings.search_engine
            ));
            if *self.sync_signature.borrow() == sig {
                return;
            }
            *self.sync_signature.borrow_mut() = sig;
        }
        // Sidebar (spaces rail, pinned/today tabs, downloads, ext badge)
        if let Some(sidebar) = &self.chrome {
            let spaces: Vec<String> = self
                .spaces
                .iter()
                .map(|s| {
                    format!(
                        "{{\"id\":{},\"name\":{},\"color\":{},\"on\":{}}}",
                        s.id,
                        js_str(s.name),
                        js_str(s.color),
                        s.id == self.active_space
                    )
                })
                .collect();
            let _ = sidebar.evaluate_script(&format!("renderSpaces([{}])", spaces.join(",")));
            let blocked = adblock::blocked_count();
            let extinfo = if self.extensions_list.is_empty() {
                if blocked > 0 {
                    format!("ads blocked {blocked}")
                } else {
                    "no extensions".to_string()
                }
            } else if blocked > 0 {
                format!(
                    "ext {} · ads blocked {}",
                    self.extensions_list.len(),
                    blocked
                )
            } else {
                format!("ext {}", self.extensions_list.len())
            };
            let _ = sidebar.evaluate_script(&format!("setExtInfo({})", js_str(&extinfo)));
            let mode_js = if self.sidebar_mode == SidebarMode::Icons {
                "icons"
            } else {
                "full"
            };
            let _ = sidebar.evaluate_script(&format!("setMode('{mode_js}')"));
            let theme_js = if self.theme_dark { "dark" } else { "light" };
            let _ = sidebar.evaluate_script(&format!("setTheme('{theme_js}')"));
            let _ =
                sidebar.evaluate_script(&format!("setIconStyle('{}')", self.settings.tab_icons));
            let pinned: Vec<String> = self
                .tabs
                .iter()
                .filter(|t| t.record.space_id.0 == self.active_space && t.record.pinned)
                .map(|t| self.tab_json(t))
                .collect();
            let today: Vec<String> = self
                .tabs
                .iter()
                .filter(|t| t.record.space_id.0 == self.active_space && !t.record.pinned)
                .map(|t| self.tab_json(t))
                .collect();
            let _ = sidebar.evaluate_script(&format!(
                "renderTabs([{}],[{}])",
                pinned.join(","),
                today.join(",")
            ));
            let dls: Vec<String> = self
                .downloads
                .iter()
                .map(|d| {
                    format!(
                        "{{\"id\":{},\"label\":{},\"status\":{},\"detail\":{},\"kind\":{}}}",
                        d.id,
                        js_str(&d.label),
                        js_str(&d.status),
                        js_str(&d.detail),
                        js_str(d.kind)
                    )
                })
                .collect();
            let _ = sidebar.evaluate_script(&format!("renderDownloads([{}])", dls.join(",")));
            let tasks: Vec<String> = self.tabs.iter().map(|t| self.tab_json(t)).collect();
            let _ = sidebar.evaluate_script(&format!("renderTask([{}])", tasks.join(",")));
        }
        // Topbar (address pill + download badge)
        if let Some(topbar) = &self.topbar {
            let _ = topbar.evaluate_script(&format!("setDlCount({})", self.downloads.len()));
            let theme_js2 = if self.theme_dark { "dark" } else { "light" };
            let _ = topbar.evaluate_script(&format!("setTheme('{theme_js2}')"));
            let _ =
                topbar.evaluate_script(&format!("setWinControls('{}')", self.settings.controls));
            let _ = topbar.evaluate_script(&format!("setStrip({})", self.layout_strip));
            if self.layout_strip {
                let strip_tabs: Vec<String> = self
                    .tabs
                    .iter()
                    .filter(|t| t.record.space_id.0 == self.active_space)
                    .map(|t| self.tab_json(t))
                    .collect();
                let _ =
                    topbar.evaluate_script(&format!("renderTabsTop([{}])", strip_tabs.join(",")));
                let _ = topbar.evaluate_script(&format!(
                    "setTabstripH({})",
                    self.tabstrip_h.clamp(28.0, 84.0) as i32
                ));
            }
            let _ = topbar.evaluate_script(&format!("setExt({})", self.extensions_list.len()));
            let _ =
                topbar.evaluate_script(&format!("setEngine('{}')", self.settings.search_engine));
            if let Some(active) = self
                .active_tab
                .and_then(|id| self.tabs.iter().find(|t| t.record.id == id))
            {
                let _ = topbar.evaluate_script(&format!(
                    "setAddress({})",
                    js_str(address_display(&active.record.url))
                ));
            }
        }
    }

    /// Tab activation must replace the address text even when the user
    /// has unsubmitted edits: otherwise the previous tab's URL stays
    /// shown (and Enter would navigate the new tab to it). Typing in
    /// the active tab is still protected by the dirty flag in JS for
    /// ordinary load/title syncs.
    fn force_active_address(&self) {
        if let (Some(topbar), Some(active)) = (
            &self.topbar,
            self.active_tab
                .and_then(|id| self.tabs.iter().find(|t| t.record.id == id)),
        ) {
            let _ = topbar.evaluate_script(&format!(
                "setAddressForce({})",
                js_str(address_display(&active.record.url))
            ));
        }
    }

    fn create_tab_view(&mut self, idx: usize, url: &str) -> Result<(), Box<dyn std::error::Error>> {
        let window = self.window.as_ref().expect("window before views");
        let size = window.inner_size().to_logical::<f64>(window.scale_factor());
        let proxy = self
            .proxy
            .clone()
            .expect("event loop proxy set in resumed()");
        let tab_id = self.tabs[idx].record.id.0;
        let mut builder = WebViewBuilder::new()
            .with_bounds(self.main_bounds(size.width, size.height))
            .with_navigation_handler(move |_u: String| {
                // Deliberately do not sync the address bar from here: on
                // Linux this fires for subframe navigations too (observed:
                // Google Earth/gapi proxy iframes) and for provisional
                // about:blank documents. The committed main-frame URI
                // arrives via with_on_page_load_handler.
                true
            })
            .with_document_title_changed_handler({
                let proxy = proxy.clone();
                move |title: String| {
                    let _ = proxy.send_event(UserEvent::PageTitle { tab_id, title });
                }
            })
            .with_on_page_load_handler({
                let proxy = proxy.clone();
                move |event, url: String| {
                    // Only the committed (Started) main-frame URI is
                    // authoritative: it is the post-redirect address, and
                    // navigation reports also carry intermediate
                    // about:blank documents and subframe proxy URLs
                    // (observed on YouTube/Google Earth). Finished must
                    // not be used: it also fires for failed provisional
                    // loads, where uri() still reports the previous
                    // document and would clobber the LoadFailed address.
                    if matches!(event, wry::PageLoadEvent::Started) {
                        let _ = proxy.send_event(UserEvent::NavigateMain { tab_id, url });
                    }
                }
            })
            .with_new_window_req_handler({
                let proxy = proxy.clone();
                move |u, _features| {
                    let _ = proxy.send_event(UserEvent::NewTab(Some(u)));
                    wry::NewWindowResponse::Deny
                }
            })
            .with_download_started_handler({
                let proxy = proxy.clone();
                move |url: String, path: &mut std::path::PathBuf| -> bool {
                    let dest = unique_download_path(&url, path);
                    let label = dest
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "download".to_string());
                    *path = dest.clone();
                    let _ = proxy.send_event(UserEvent::DownloadStarted {
                        label,
                        detail: dest.display().to_string(),
                    });
                    true
                }
            })
            .with_download_completed_handler({
                let proxy = proxy.clone();
                move |url: String, path: Option<std::path::PathBuf>, success: bool| {
                    let label = path
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| {
                            url.rsplit('/').next().unwrap_or("download").to_string()
                        });
                    let _ = proxy.send_event(UserEvent::DownloadFinished { label, success });
                }
            });
        // First-run welcome tab and new-tab pages are bundled pages,
        // not network URLs.
        if url == WELCOME_SENTINEL {
            builder = builder.with_html(WELCOME_HTML);
        } else if url == NEW_TAB_URL {
            builder = builder.with_html(new_tab_html(&self.settings.search_engine));
        } else if url == EXT_URL {
            builder = builder.with_html(extensions_page_html(&self.extensions_list));
        } else {
            builder = builder.with_url(url);
        }
        // Universal page IPC: welcome actions (all platforms) and
        // extension-runtime messages (macOS/Linux shim; ignored elsewhere).
        {
            let ipc_proxy = proxy.clone();
            builder = builder.with_ipc_handler(move |req: wry::http::Request<String>| {
                let body = req.body().clone();
                if let Some(n) = body.strip_prefix("adx:") {
                    if let Ok(count) = n.parse::<u64>() {
                        adblock::BLOCKED_COUNT
                            .fetch_add(count, std::sync::atomic::Ordering::Relaxed);
                    }
                } else if let Some(url) = body.strip_prefix("retry:") {
                    let _ = ipc_proxy.send_event(UserEvent::RetryTab {
                        tab_id,
                        url: url.to_string(),
                    });
                } else if let Some(id) = body.strip_prefix("extinstall:") {
                    let _ = ipc_proxy.send_event(UserEvent::ExtInstall(id.trim().to_string()));
                } else if body == "extdir" {
                    let _ = ipc_proxy.send_event(UserEvent::OpenExtDir);
                } else if body == "welcome_default" {
                    let _ = ipc_proxy.send_event(UserEvent::MakeDefault);
                } else if let Some(choice) = body.strip_prefix("welcome:") {
                    let _ = ipc_proxy.send_event(UserEvent::WelcomeDone(choice.to_string()));
                } else if let Some(rest) = body.strip_prefix("ext:") {
                    eprintln!("[ruzt] ext ipc received tab={tab_id} len={}", rest.len());
                    let _ = ipc_proxy.send_event(UserEvent::ExtMessage {
                        tab_id,
                        body: rest.to_string(),
                    });
                }
            });
        }
        // Ruzt Extension Runtime (injected): macOS/Linux only. Windows uses
        // native WebView2 extensions instead (apply_extension_config), so
        // injecting a chrome.* shim there would shadow the real APIs.
        #[cfg(not(target_os = "windows"))]
        {
            builder = builder.with_initialization_script(format!("window.__ruzt_tabid={tab_id};"));
            builder = builder.with_initialization_script(
                include_str!("../assets/extension_shim.js").to_string(),
            );
            if let Some(cosmetic) = adblock::cosmetic_script_for(url, &adblock::rules()) {
                builder = builder.with_initialization_script(cosmetic);
            }
            // Content scripts for ALL extensions, each guarded by a
            // location.href match-pattern regex so they apply on
            // in-tab navigations too (not just tabs created for a
            // matching URL).
            for wrapped in extensions::injected_scripts(&self.extensions_list) {
                builder = builder.with_initialization_script(wrapped);
            }
        }
        let view = window.build_view(extensions::apply_extension_config(builder))?;
        // Built-in adblock application (per-platform engine hooks).
        #[cfg(target_os = "linux")]
        adblock::apply_linux();
        #[cfg(target_os = "windows")]
        adblock::apply_windows(&view);
        // Linux: native load-failure signals. WebKitGTK's built-in error
        // pages do not reliably fire document-title-changed (so the
        // PageTitle fallback below never sees them) and are unthemed
        // white pages; intercept here and show Ruzt's own error page.
        // Returning true marks the failure handled, suppressing the
        // default WebKit error page.
        #[cfg(target_os = "linux")]
        {
            use webkit2gtk::WebViewExt as _;
            use wry::WebViewExtUnix;
            let raw = view.webview();
            let tls_proxy = proxy.clone();
            raw.connect_load_failed_with_tls_errors(move |_wv, uri, _cert, _flags| {
                let _ = tls_proxy.send_event(UserEvent::LoadFailed {
                    tab_id,
                    tls: true,
                    uri: uri.to_string(),
                });
                true
            });
            let fail_proxy = proxy.clone();
            raw.connect_load_failed(move |_wv, _event, uri, error| {
                // A cancelled load was superseded by a newer navigation;
                // never replace the page the user actually asked for.
                if matches!(
                    error.kind::<webkit2gtk::NetworkError>(),
                    Some(webkit2gtk::NetworkError::Cancelled)
                ) {
                    return false;
                }
                let _ = fail_proxy.send_event(UserEvent::LoadFailed {
                    tab_id,
                    tls: false,
                    uri: uri.to_string(),
                });
                true
            });
        }
        let handle = RendererHandle(self.next_handle);
        self.next_handle += 1;
        let tab = &mut self.tabs[idx];
        tab.record.attach_renderer(handle, now_s())?;
        tab.view = Some(view);
        Ok(())
    }

    fn add_tab(
        &mut self,
        url: Option<String>,
        new_tab_page: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let previous = self.active_tab;
        let id = TabId(self.next_tab_id);
        self.next_tab_id += 1;
        let engine = self.settings.search_engine.clone();
        let start = match url.as_deref() {
            Some(u) => normalize_with(u, &engine),
            None if new_tab_page => NEW_TAB_URL.to_string(),
            None => home_url(),
        };
        self.tabs.push(TabView {
            record: TabRecord::new_saved(
                id,
                ProfileId(1),
                SpaceId(self.active_space),
                start.clone(),
                now_s(),
            ),
            view: None,
            icon: None,
        });
        let idx = self.tabs.len() - 1;
        self.create_tab_view(idx, &start)?;
        self.tabs[idx].record.mark_active(now_s())?;
        self.tabs[idx].record.title = if start == NEW_TAB_URL {
            "New Tab".to_string()
        } else {
            start.clone()
        };
        // Background the previous tab only once the new renderer exists,
        // so a creation failure leaves the current page untouched.
        // (Metadata stays; renderer stays alive until the memory manager
        // reclaims it.)
        if let Some(prev) = previous {
            if let Some(t) = self.tabs.iter_mut().find(|t| t.record.id == prev) {
                let _ = t.record.transition_to(TabLifecycle::Background);
                if let Some(v) = &t.view {
                    if let Some(window) = &self.window {
                        hide_view_offscreen(window, v);
                    }
                }
            }
        }
        if let Some(v) = self.tabs[idx].view.as_ref() {
            let _ = v.set_visible(true);
        }
        self.active_tab = Some(id);
        // Force GtkFixed allocation for the new view now: builder bounds
        // alone do not allocate a mid-run child on Linux, so without this
        // the previous tab's page stays on screen.
        self.layout_all();
        self.sync_chrome();
        self.force_active_address();
        self.save_session_if_changed();
        // New tabs focus the address bar shortly after mount, like other
        // browsers; the delayed Wakeup lets the topbar settle first.
        self.focus_address_pending = true;
        self.focus_attempts = 14;
        if let Some(proxy) = self.proxy.clone() {
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(350));
                let _ = proxy.send_event(UserEvent::Wakeup);
            });
        }
        Ok(())
    }

    fn switch_tab(&mut self, id: TabId) -> Result<(), Box<dyn std::error::Error>> {
        if Some(id) == self.active_tab {
            return Ok(());
        }
        if let Some(cur) = self.active_tab {
            if let Some(t) = self.tabs.iter_mut().find(|t| t.record.id == cur) {
                let _ = t.record.transition_to(TabLifecycle::Background);
                if self.split_tab != Some(cur) {
                    if let Some(v) = &t.view {
                        if let Some(window) = &self.window {
                            hide_view_offscreen(window, v);
                        }
                    }
                }
            }
        }
        let idx = match self.tabs.iter().position(|t| t.record.id == id) {
            Some(i) => i,
            None => return Ok(()),
        };
        if self.tabs[idx].view.is_none() {
            // Discarded/unloaded: lazy recreation from preserved metadata.
            let url = self.tabs[idx].record.url.clone();
            self.create_tab_view(idx, &url)?;
        }
        self.tabs[idx].record.mark_active(now_s())?;
        if let Some(v) = self.tabs[idx].view.as_ref() {
            let _ = v.set_visible(true);
        }
        self.active_tab = Some(id);
        self.layout_all();
        self.sync_chrome();
        self.force_active_address();
        Ok(())
    }

    fn close_tab(&mut self, id: TabId) {
        if self.split_tab == Some(id) {
            self.split_tab = None;
        }
        if self.peek_tab == Some(id) {
            self.close_peek();
        }
        if let Some(pos) = self.tabs.iter().position(|t| t.record.id == id) {
            self.tabs.remove(pos); // drops the WebView -> renderer freed
        }
        if self.active_tab == Some(id) {
            // Do not pre-set active_tab: switch_tab early-returns when the
            // target is already active, which would leave the new tab's
            // view offscreen and the window showing nothing.
            match self.tabs.last().map(|t| t.record.id) {
                Some(new_active) => {
                    let _ = self.switch_tab(new_active);
                    self.save_session_if_changed();
                    return;
                }
                None => self.active_tab = None,
            }
        }
        self.sync_chrome();
        if !self.tabs.is_empty() {
            self.save_session_if_changed();
        }
    }

    fn active_view(&self) -> Option<&WebView> {
        let id = self.active_tab?;
        self.tabs
            .iter()
            .find(|t| t.record.id == id)
            .and_then(|t| t.view.as_ref())
    }

    /// Ctrl+B / collapse button cycles Full -> Icons -> Hidden -> Full
    /// (Search's icons-only column is the middle state).
    fn toggle_sidebar(&mut self) {
        if self.layout_strip {
            self.layout_strip = false;
            self.settings.layout = "sidebar".to_string();
            save_settings(&self.settings);
            self.sidebar_mode = SidebarMode::Full;
            self.layout_all();
            self.sync_chrome();
            return;
        }
        self.sidebar_mode = match self.sidebar_mode {
            SidebarMode::Full => SidebarMode::Icons,
            SidebarMode::Icons => SidebarMode::Hidden,
            SidebarMode::Hidden => SidebarMode::Full,
        };
        self.layout_all();
        self.sync_chrome();
    }

    fn set_sidebar_width(&mut self, width: f64) {
        self.sidebar_width_override = Some(width.clamp(180.0, 460.0));
        self.sidebar_anim_width = self.sidebar_width_override.unwrap();
        if self.sidebar_mode == SidebarMode::Hidden {
            self.sidebar_mode = SidebarMode::Full;
        }
        self.layout_all();
    }

    fn switch_space(&mut self, space_id: u64) -> Result<(), Box<dyn std::error::Error>> {
        if space_id == self.active_space {
            return Ok(());
        }
        self.active_space = space_id;
        // Activate the most recent tab in this space, or open a fresh one.
        let target = self
            .tabs
            .iter()
            .filter(|t| t.record.space_id.0 == space_id)
            .max_by_key(|t| t.record.last_activity_s)
            .map(|t| t.record.id);
        match target {
            Some(id) => self.switch_tab(id)?,
            None => self.add_tab(None, true)?,
        }
        self.sync_chrome();
        Ok(())
    }

    fn upsert_download(&mut self, item: DownloadItem) {
        if let Some(existing) = self.downloads.iter_mut().find(|d| d.id == item.id) {
            *existing = item;
        } else {
            self.downloads.push(item);
        }
        self.sync_chrome();
    }

    fn ensure_torrent_service(&mut self) {
        if self.torrent_tx.is_none() {
            let Some(proxy) = self.proxy.clone() else {
                return;
            };
            let dir = downloads_dir().join("torrents");
            let _ = std::fs::create_dir_all(&dir);
            self.torrent_tx = Some(torrent::start(dir, proxy));
            eprintln!("[ruzt] torrent service started (librqbit)");
        }
    }

    fn toggle_split(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if let Some(st) = self.split_tab.take() {
            if let Some(t) = self.tabs.iter().find(|t| t.record.id == st) {
                if let Some(v) = &t.view {
                    if let Some(window) = &self.window {
                        hide_view_offscreen(window, v);
                    }
                }
            }
            self.layout_all();
            self.sync_chrome();
            eprintln!("[ruzt] split: off");
            return Ok(());
        }
        let Some(orig) = self.active_tab else {
            return Ok(());
        };
        if let Err(e) = self.add_tab(None, true) {
            eprintln!("[ruzt] split: failed to open pane: {e}");
            return Err(e);
        }
        let new_id = self.active_tab.expect("new split tab active");
        eprintln!("[ruzt] split: pane {new_id:?} beside {orig:?}");
        self.split_tab = Some(new_id);
        // Restore original as the active (left) pane; the new tab becomes
        // the right pane in Background state but stays visible via layout.
        if let Some(t) = self.tabs.iter_mut().find(|t| t.record.id == orig) {
            let _ = t.record.transition_to(TabLifecycle::Active);
        }
        if let Some(t) = self.tabs.iter_mut().find(|t| t.record.id == new_id) {
            let _ = t.record.transition_to(TabLifecycle::Background);
        }
        self.active_tab = Some(orig);
        self.layout_all();
        self.sync_chrome();
        self.force_active_address();
        Ok(())
    }

    fn close_peek(&mut self) {
        self.peek_view = None;
        self.peek_tab = None;
        self.layout_all();
    }

    fn toggle_peek(&mut self, tab_id: u64) -> Result<(), Box<dyn std::error::Error>> {
        if self.peek_tab == Some(TabId(tab_id)) {
            self.close_peek();
            return Ok(());
        }
        let url = self
            .tabs
            .iter()
            .find(|t| t.record.id.0 == tab_id)
            .map(|t| t.record.url.clone())
            .unwrap_or_else(home_url);
        if let Some(v) = &self.peek_view {
            if url == NEW_TAB_URL {
                let _ = v.load_html(&new_tab_html(&self.settings.search_engine));
            } else if url == EXT_URL {
                let _ = v.load_html(&extensions_page_html(&self.extensions_list));
            } else {
                v.load_url(&url)?;
            }
            self.peek_tab = Some(TabId(tab_id));
            self.layout_all();
            return Ok(());
        }
        let window = self.window.as_ref().expect("window before peek");
        let peek_builder = if url == NEW_TAB_URL {
            WebViewBuilder::new().with_html(new_tab_html(&self.settings.search_engine))
        } else if url == EXT_URL {
            WebViewBuilder::new().with_html(extensions_page_html(&self.extensions_list))
        } else {
            WebViewBuilder::new().with_url(&url)
        };
        let view = window.build_view(peek_builder)?;
        self.peek_view = Some(view);
        self.peek_tab = Some(TabId(tab_id));
        self.layout_all();
        Ok(())
    }

    fn toggle_mute(&mut self, tab_id: u64) {
        let (muted, view_js) = {
            let Some(t) = self.tabs.iter_mut().find(|t| t.record.id.0 == tab_id) else {
                return;
            };
            t.record.muted = !t.record.muted;
            let m = t.record.muted;
            let js = format!(
                "document.querySelectorAll('video,audio').forEach(function(m){{m.muted={};}});",
                if m { "true" } else { "false" }
            );
            (m, (t.view.is_some(), js))
        };
        let _ = muted;
        if let Some(t) = self.tabs.iter().find(|t| t.record.id.0 == tab_id) {
            if let Some(v) = &t.view {
                let _ = v.evaluate_script(&view_js.1);
            }
        }
        self.sync_chrome();
    }

    fn discard_tab(&mut self, tab_id: u64) {
        if Some(TabId(tab_id)) == self.active_tab || Some(TabId(tab_id)) == self.split_tab {
            return;
        }
        if let Some(t) = self.tabs.iter_mut().find(|t| t.record.id.0 == tab_id) {
            if !t.record.is_auto_evictable() || t.record.state != TabLifecycle::Background {
                return;
            }
            t.view = None;
            let _ = t.record.transition_to(TabLifecycle::Discarding);
            let _ = t.record.transition_to(TabLifecycle::Discarded);
        }
        self.sync_chrome();
        // Persist after manual discard too.
        self.save_session_if_changed();
    }

    fn session_data(&self) -> session::SessionData {
        let tabs = self
            .tabs
            .iter()
            .map(|t| {
                let url = if t.record.url == WELCOME_SENTINEL {
                    start_url_for(&self.settings.start_page)
                } else {
                    t.record.url.clone()
                };
                session::SessionTab {
                    id: t.record.id.0,
                    url,
                    title: t.record.title.clone(),
                    pinned: t.record.pinned,
                    space_id: t.record.space_id.0,
                }
            })
            .collect();
        session::SessionData {
            version: 1,
            active_space: self.active_space,
            active_tab: self.active_tab.map(|t| t.0),
            tabs,
        }
    }

    fn save_session_if_changed(&mut self) {
        let data = self.session_data();
        if data.tabs.is_empty() {
            return; // never overwrite a good session with an empty startup state
        }
        let Ok(text) = serde_json::to_string(&data) else {
            return;
        };
        if text != self.last_session_json && session::save(&data).is_ok() {
            self.last_session_json = text;
        }
    }

    /// Restore tabs from the session file (lazy: only the active tab gets
    /// a renderer now). Returns true when a session was restored.
    fn restore_session_data(&mut self) -> bool {
        let Some(data) = session::load() else {
            return false;
        };
        if data.tabs.is_empty() {
            return false;
        }
        if self.spaces.iter().any(|sp| sp.id == data.active_space) {
            self.active_space = data.active_space;
        }
        for st in &data.tabs {
            let id = TabId(st.id);
            let mut rec = TabRecord::new_saved(
                id,
                ProfileId(1),
                SpaceId(st.space_id),
                st.url.clone(),
                now_s(),
            );
            rec.title = st.title.clone();
            rec.pinned = st.pinned;
            self.tabs.push(TabView {
                record: rec,
                view: None,
                icon: None,
            });
            if id.0 >= self.next_tab_id {
                self.next_tab_id = id.0 + 1;
            }
        }
        let active_id = data
            .active_tab
            .filter(|id| self.tabs.iter().any(|t| t.record.id.0 == *id))
            .or_else(|| self.tabs.first().map(|t| t.record.id.0))
            .map(TabId);
        if let Some(active) = active_id {
            if let Some(idx) = self.tabs.iter().position(|t| t.record.id == active) {
                let url = self.tabs[idx].record.url.clone();
                if self.create_tab_view(idx, &url).is_ok() {
                    let _ = self.tabs[idx].record.mark_active(now_s());
                    self.active_tab = Some(active);
                    eprintln!(
                        "[ruzt] session restored: {} tabs ({} live)",
                        self.tabs.len(),
                        1
                    );
                    return true;
                }
            }
        }
        false
    }

    /// Extension-runtime IPC reply path (macOS/Linux injected shim).
    /// `body` is the JSON after the `ext:` prefix:
    /// {reqid, kind, extid?, area?, op?, keys?, values?, query?, url?}
    fn handle_ext_message(&mut self, tab_id: u64, body: &str) {
        let req: serde_json::Value = serde_json::from_str(body).unwrap_or(serde_json::Value::Null);
        let reqid = req
            .get("reqid")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let kind = req
            .get("kind")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let reply: String = match kind.as_str() {
            "storage" => {
                eprintln!("[ruzt] ext storage op tab={tab_id}");
                let extid = req
                    .get("extid")
                    .and_then(|v| v.as_str())
                    .unwrap_or("ruzt-global");
                let area = req.get("area").and_then(|v| v.as_str()).unwrap_or("local");
                let mut payload = serde_json::Map::new();
                for k in ["op", "keys", "values"] {
                    if let Some(v) = req.get(k) {
                        payload.insert(k.to_string(), v.clone());
                    }
                }
                extensions::storage_apply(
                    extid,
                    area,
                    &serde_json::Value::Object(payload).to_string(),
                )
            }
            "tabs.query" => {
                let only_active = req
                    .get("query")
                    .and_then(|q| q.get("active"))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let list: Vec<serde_json::Value> = self
                    .tabs
                    .iter()
                    .filter(|t| !only_active || Some(t.record.id) == self.active_tab)
                    .map(|t| {
                        serde_json::json!({
                            "id": t.record.id.0,
                            "url": t.record.url,
                            "title": t.record.title,
                            "active": Some(t.record.id) == self.active_tab,
                            "pinned": t.record.pinned,
                        })
                    })
                    .collect();
                serde_json::Value::Array(list).to_string()
            }
            "tabs.create" => {
                let url = req
                    .get("url")
                    .and_then(|v| v.as_str())
                    .unwrap_or("about:blank")
                    .to_string();
                match self.add_tab(Some(url), false) {
                    Ok(()) => serde_json::json!({ "id": self.active_tab.map(|t| t.0) }).to_string(),
                    Err(e) => {
                        eprintln!("[ruzt] ext tabs.create failed: {e}");
                        "null".to_string()
                    }
                }
            }
            _ => "null".to_string(),
        };
        if reqid.is_empty() {
            return;
        }
        if let Some(t) = self.tabs.iter().find(|t| t.record.id.0 == tab_id) {
            if let Some(v) = &t.view {
                let _ = v.evaluate_script(&format!(
                    "window.__ruzt_ext_reply({}, {})",
                    js_str(&reqid),
                    js_str(&reply)
                ));
            }
        }
    }

    /// Periodic adaptive-memory pass. Uses browser-core's planner with the
    /// honest platform fact that wry exposes no real suspension here.
    fn memory_pass(&mut self) {
        self.save_session_if_changed();
        let budget = match &self.budget {
            Some(b) => b.clone(),
            None => return,
        };
        let Some(active) = self.active_tab else {
            return;
        };
        // Records-only view for planning (handles live in TabView).
        let records: Vec<TabRecord> = self.tabs.iter().map(|t| t.record.clone()).collect();
        let plan = plan_eviction(&records, now_s(), active, &[], &budget, false);
        if plan.is_empty() {
            return;
        }
        for action in &plan {
            let id = match *action {
                EvictionAction::Sleep(id) | EvictionAction::Discard(id) => id,
            };
            if let Some(t) = self.tabs.iter_mut().find(|t| t.record.id == id) {
                t.view = None; // destroy renderer first: actually frees memory
                let _ = t.record.transition_to(TabLifecycle::Discarding);
                let _ = t.record.transition_to(TabLifecycle::Discarded);
            }
        }
        eprintln!(
            "[ruzt] memory pass: planned {:?} (budget max_bg={})",
            plan, budget.max_background_renderers
        );
    }
}

// EventLoopProxy is injected after loop creation via this field.
struct AppWithProxy {
    app: App,
    proxy: Option<EventLoopProxy<UserEvent>>,
    views_ready: bool,
    ready_deadline: Option<Instant>,
    ready_retries: u8,
    relayouts: u32,
    /// Keys currently held down, used to ignore duplicate key-press
    /// deliveries (GTK delivers a press to both the window and the
    /// focused web view on Linux) and X11 auto-repeat.
    pressed_keys: std::collections::HashSet<KeyCode>,
    /// When each accepted press started. Used with `tap_released_at` to
    /// recognise GTK's duplicate press delivery: after a shortcut moves
    /// focus to a new web view, the same physical press is delivered
    /// again — after an almost-instant release. A genuine human repeat
    /// holds the key measurably longer, so it is never suppressed.
    press_started_at: std::collections::HashMap<KeyCode, Instant>,
    /// Release time of the last near-instant tap (<40 ms hold) per key.
    /// A re-press within 2500 ms of such a tap is the duplicate delivery
    /// (focus-change replay can arrive seconds later on slow hosts).
    /// Human repeats hold the key longer, so they never land here.
    tap_released_at: std::collections::HashMap<KeyCode, Instant>,
    /// Last accepted press per key. Handler execution time inflates the
    /// apparent hold of the first delivery, so a duplicate arriving
    /// right after the handler can look like a long hold; this short
    /// press-to-press window catches that case.
    last_accepted_at: std::collections::HashMap<KeyCode, Instant>,
    /// Total key releases seen; paired with `last_accepted_counter` to
    /// tell a stuck held-key (release lost when a shortcut moved focus)
    /// apart from auto-repeat while a key is held.
    key_release_counter: u64,
    last_accepted_counter: std::collections::HashMap<KeyCode, u64>,
    /// Set while a native key dispatch is inside `handle()` (see there).
    native_dispatch: bool,
    /// Ticks remaining for deferred relayout after a resize/focus event:
    /// the GtkFixed allocation lags the window resize by a frame or two,
    /// so layout re-runs for a few ticks until allocations settle.
    relayout_ticks: u8,
}

impl AppWithProxy {
    fn handle(&mut self, ev: UserEvent) {
        // The same physical shortcut can arrive twice: once from the
        // topbar JS handler (IPC) and once from the native key path
        // (bubble), in either order. Native dispatches are flagged by
        // key_pressed; an IPC event within 250 ms of a native accept for
        // the same key is the duplicate and is dropped, and every handled
        // shortcut event stamps last_accepted_at so the other path's
        // duplicate is likewise suppressed there.
        let native = std::mem::replace(&mut self.native_dispatch, false);
        let stamp = match &ev {
            UserEvent::NewTab(_) => Some(KeyCode::KeyT),
            UserEvent::CloseTab(_) | UserEvent::CloseActiveTab => Some(KeyCode::KeyW),
            UserEvent::ToggleSidebar => Some(KeyCode::KeyB),
            UserEvent::Reload => Some(KeyCode::KeyR),
            UserEvent::ToggleSplit => Some(KeyCode::Backslash),
            UserEvent::SwitchTabIndex(n) => [
                KeyCode::Digit1,
                KeyCode::Digit2,
                KeyCode::Digit3,
                KeyCode::Digit4,
                KeyCode::Digit5,
                KeyCode::Digit6,
                KeyCode::Digit7,
                KeyCode::Digit8,
                KeyCode::Digit9,
            ]
            .get(*n)
            .copied(),
            _ => None,
        };
        if stamp.is_some() {
            if !native {
                let recent = stamp
                    .and_then(|code| self.last_accepted_at.get(&code))
                    .map(|t| t.elapsed() < std::time::Duration::from_millis(250))
                    .unwrap_or(false);
                if recent {
                    return;
                }
            }
            if let Some(code) = stamp {
                self.last_accepted_at.insert(code, Instant::now());
            }
        }
        let arm_relayout = matches!(
            ev,
            UserEvent::NewTab(_)
                | UserEvent::SwitchTab(_)
                | UserEvent::CloseTab(_)
                | UserEvent::CloseActiveTab
                | UserEvent::ToggleSplit
                | UserEvent::PeekTab(_)
                | UserEvent::SwitchTabIndex(_)
                | UserEvent::SwitchSpace(_)
                | UserEvent::DiscardTab(_)
        );
        let app = &mut self.app;
        match ev {
            UserEvent::Navigate(u) => {
                if let Some(v) = app.active_view() {
                    let _ = v.load_url(&normalize_with(&u, &app.settings.search_engine));
                }
            }
            UserEvent::Back => {
                if let Some(v) = app.active_view() {
                    let _ = v.evaluate_script("history.back()");
                }
            }
            UserEvent::Forward => {
                if let Some(v) = app.active_view() {
                    let _ = v.evaluate_script("history.forward()");
                }
            }
            UserEvent::Reload => {
                if let Some(v) = app.active_view() {
                    let _ = v.reload();
                }
            }
            UserEvent::NewTab(url) => {
                let new_tab_page = url.is_none();
                let _ = app.add_tab(url, new_tab_page);
            }
            UserEvent::SwitchTab(id) => {
                let _ = app.switch_tab(TabId(id));
            }
            UserEvent::CloseTab(id) => app.close_tab(TabId(id)),
            UserEvent::NavigateMain { tab_id, url } => {
                // Ignore provisional blank reports (WebKitGTK emits an
                // intermediate about:blank during redirected loads); they
                // must never overwrite the real address or saved session.
                // Updates are scoped to the reporting tab, not whichever
                // tab happens to be active.
                if !url.is_empty() && url != "about:blank" {
                    if let Some(t) = app.tabs.iter_mut().find(|t| t.record.id.0 == tab_id) {
                        t.record.url = url.clone();
                        if t.record.title.is_empty() || t.record.title.starts_with("http") {
                            t.record.title = url.clone();
                        }
                    }
                }
                if !url.is_empty() && url != "about:blank" {
                    if let Some(host) = url_host(&url) {
                        match app.favicon_cache.get(&host).cloned() {
                            Some(cached) => {
                                if let Some(t) =
                                    app.tabs.iter_mut().find(|t| t.record.id.0 == tab_id)
                                {
                                    t.icon = cached;
                                }
                            }
                            None => {
                                if !app.favicon_pending.contains(&host) {
                                    app.favicon_pending.insert(host.clone());
                                    if let Some(proxy) = app.proxy.clone() {
                                        spawn_favicon_fetch(proxy, tab_id, host);
                                    }
                                }
                            }
                        }
                    }
                }
                app.sync_chrome();
            }
            UserEvent::WelcomeDone(payload) => {
                // Payload is wizard JSON {"start":..,"layout":..,"icons":..,"controls":..}
                // (legacy plain start-page keys still accepted).
                let parsed: Option<serde_json::Value> = serde_json::from_str(&payload).ok();
                let get = |k: &str| {
                    parsed
                        .as_ref()
                        .and_then(|v| v.get(k))
                        .and_then(|x| x.as_str())
                        .map(|x| x.to_string())
                };
                let start_key = get("start").unwrap_or_else(|| payload.clone());
                let layout = get("layout").unwrap_or_else(|| "sidebar".to_string());
                let icons = get("icons").unwrap_or_else(|| "letters".to_string());
                let controls = get("controls").unwrap_or_else(|| "native".to_string());
                let engine = app.settings.search_engine.clone();
                app.settings = Settings {
                    start_page: start_key.clone(),
                    layout: layout.clone(),
                    tab_icons: icons,
                    controls,
                    search_engine: engine,
                    tabstrip_h: app.tabstrip_h,
                };
                app.layout_strip = layout == "tabstrip";
                save_settings(&app.settings);
                let marker = welcome_marker_path();
                if let Some(parent) = marker.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let start_url = match std::env::var("RUZT_START_URL") {
                    Ok(v) if !v.trim().is_empty() => v,
                    _ => start_url_for(&app.settings.start_page),
                };
                let _ = std::fs::write(&marker, format!("{start_key}\n{start_url}\n"));
                eprintln!(
                    "[ruzt] welcome done: start={start_url} layout={layout} marker={}",
                    marker.display()
                );
                if let Some(id) = app.active_tab {
                    if let Some(t) = app.tabs.iter_mut().find(|t| t.record.id == id) {
                        t.record.url = start_url.to_string();
                        t.record.title = start_url.to_string();
                        t.record.transition_to(TabLifecycle::Loading).ok();
                        if let Some(v) = &t.view {
                            let _ = v.load_url(&start_url);
                        }
                    }
                }
                app.layout_all();
                app.sync_chrome();
            }
            UserEvent::ResizeSidebar(w) => app.set_sidebar_width(w),
            UserEvent::RetryTab { tab_id, url } => {
                if app.active_tab != Some(TabId(tab_id)) {
                    let _ = app.switch_tab(TabId(tab_id));
                }
                if let Some(t) = app.tabs.iter_mut().find(|t| t.record.id.0 == tab_id) {
                    t.record.url = url.clone();
                    if let Some(v) = &t.view {
                        let _ = v.load_url(&url);
                    }
                }
                app.sync_chrome();
            }
            UserEvent::PageTitle { tab_id, title } => {
                let title = title.trim().trim_matches('"').to_string();
                if title.is_empty() {
                    // nothing to do
                } else if is_tls_error_title(&title) {
                    eprintln!("[ruzt] TLS/load error page detected (tab {tab_id}): {title}");
                    if let Some(t) = app.tabs.iter().find(|t| t.record.id.0 == tab_id) {
                        let url = t.record.url.clone();
                        if let Some(v) = &t.view {
                            let _ = v.load_html(&error_html_for(&url));
                        }
                    }
                } else if let Some(t) = app.tabs.iter_mut().find(|t| t.record.id.0 == tab_id) {
                    t.record.title = title;
                    // Title changes accompany SPA route changes, which
                    // produce no load events; re-sync the committed URL.
                    // Skip for our own error pages: their URI is still
                    // about:blank/previous-document here, and LoadFailed
                    // already recorded the attempted address.
                    if !t.record.title.contains("connection error") {
                        if let Some(v) = &t.view {
                            if let Ok(cur) = v.url() {
                                if !cur.is_empty() && cur != "about:blank" {
                                    t.record.url = cur;
                                }
                            }
                        }
                    }
                    app.sync_chrome();
                }
            }
            UserEvent::LoadFailed { tab_id, tls, uri } => {
                if let Some(t) = app.tabs.iter_mut().find(|t| t.record.id.0 == tab_id) {
                    let url = if uri.is_empty() {
                        t.record.url.clone()
                    } else {
                        uri.clone()
                    };
                    // Skip if this tab already shows our error page for the
                    // same address (a TLS failure may report through more
                    // than one signal on some WebKit versions).
                    let already =
                        t.record.url == url && t.record.title.contains("connection error");
                    if !already {
                        // Failed loads never reach on_page_load, so record
                        // the attempted address here (address bar + session).
                        t.record.url = url.clone();
                        if let Some(v) = &t.view {
                            let html = if tls {
                                error_html_for(&url)
                            } else {
                                error_html_generic(&url)
                            };
                            let _ = v.load_html(&html);
                        }
                        eprintln!("[ruzt] load failed tab={tab_id} tls={tls} url={url}");
                    }
                }
            }
            UserEvent::ExtMessage { tab_id, body } => {
                app.handle_ext_message(tab_id, &body);
            }
            UserEvent::Favicon { tab_id, host, icon } => {
                app.favicon_pending.remove(&host);
                app.favicon_cache.insert(host.clone(), icon.clone());
                if let Some(t) = app.tabs.iter_mut().find(|t| t.record.id.0 == tab_id) {
                    if url_host(&t.record.url).as_deref() == Some(host.as_str()) {
                        t.icon = icon;
                    }
                }
                app.sync_chrome();
            }
            UserEvent::SuggestQuery(q) => {
                let engine = app.settings.search_engine.clone();
                if let Some(proxy) = app.proxy.clone() {
                    std::thread::spawn(move || {
                        let items = fetch_suggestions(&engine, &q);
                        let _ = proxy.send_event(UserEvent::SuggestResults { q, items });
                    });
                }
            }
            UserEvent::SuggestResults { q, items } => {
                if let Some(topbar) = &app.topbar {
                    let list = serde_json::to_string(&items).unwrap_or_else(|_| "[]".to_string());
                    let _ =
                        topbar.evaluate_script(&format!("renderSuggest({}, {})", js_str(&q), list));
                }
            }
            UserEvent::CycleSearchEngine => {
                let next = match app.settings.search_engine.as_str() {
                    "google" => "bing",
                    "bing" => "duckduckgo",
                    _ => "google",
                };
                app.settings.search_engine = next.to_string();
                save_settings(&app.settings);
                if let Some(topbar) = &app.topbar {
                    let _ = topbar.evaluate_script(&format!("setEngine('{next}')"));
                }
            }
            UserEvent::CloseActiveTab => {
                if let Some(id) = app.active_tab {
                    app.close_tab(id);
                }
            }
            UserEvent::SuggestVisible(open) => {
                if app.suggest_open != open {
                    app.suggest_open = open;
                    app.layout_all();
                }
            }
            UserEvent::FocusCheck(focused) => {
                if focused {
                    app.focus_address_pending = false;
                    app.focus_attempts = 0;
                }
            }
            UserEvent::Wakeup => {
                if app.relayout_until.is_some_and(|t| Instant::now() < t) {
                    app.layout_all();
                }
                if app.focus_address_pending {
                    if app.focus_attempts == 0 {
                        app.focus_address_pending = false;
                    } else {
                        app.focus_attempts -= 1;
                        let first_try = app.focus_attempts == 13;
                        if let (Some(topbar), Some(proxy)) = (&app.topbar, app.proxy.clone()) {
                            // GTK-level grab first: DOM focus alone does
                            // not move keyboard focus to the topbar view.
                            // First attempt forces selection (fresh tab:
                            // previous text must not carry over); later
                            // retries must not reselect while typing.
                            // The callback reports real DOM focus so we
                            // can stop retrying as soon as it lands
                            // instead of burning a fixed attempt budget
                            // before the topbar document has loaded.
                            if let Some(w) = &app.window {
                                w.focus_view(topbar);
                            }
                            let _ = topbar.focus();
                            let script = if first_try {
                                "focusAddressForce()"
                            } else {
                                "focusAddress()"
                            };
                            let _ = topbar.evaluate_script_with_callback(script, move |res| {
                                let _ =
                                    proxy.send_event(UserEvent::FocusCheck(res.trim() == "true"));
                            });
                        }
                        if let Some(proxy) = app.proxy.clone() {
                            std::thread::spawn(move || {
                                std::thread::sleep(std::time::Duration::from_millis(300));
                                let _ = proxy.send_event(UserEvent::Wakeup);
                            });
                        }
                    }
                }
            }
            UserEvent::WinClose => std::process::exit(0),
            UserEvent::WinMin => {
                if let Some(w) = &app.window {
                    w.set_minimized(true);
                }
            }
            UserEvent::WinMax => {
                if let Some(w) = &app.window {
                    let now_max = w.is_maximized();
                    w.set_maximized(!now_max);
                }
            }
            UserEvent::WinFull => {
                if let Some(w) = &app.window {
                    let now_full = w.is_fullscreen();
                    w.set_fullscreen(!now_full);
                }
            }
            UserEvent::OpenExtDir => {
                let dir = extensions::extensions_dir();
                let _ = std::fs::create_dir_all(&dir);
                #[cfg(target_os = "linux")]
                let opener = "xdg-open";
                #[cfg(target_os = "macos")]
                let opener = "open";
                #[cfg(target_os = "windows")]
                let opener = "explorer";
                match std::process::Command::new(opener).arg(&dir).spawn() {
                    Ok(_) => eprintln!("[ruzt] extensions folder opened: {}", dir.display()),
                    Err(e) => eprintln!("[ruzt] open extensions folder failed: {e}"),
                }
            }
            UserEvent::ResizeTabbar(h) => {
                app.tabstrip_h = h.clamp(28.0, 84.0);
                app.layout_all();
            }
            UserEvent::TabbarResizeDone => {
                app.settings.tabstrip_h = app.tabstrip_h;
                save_settings(&app.settings);
            }
            UserEvent::ExtInstall(id) => {
                if !extensions::valid_ext_id(&id) {
                    if let Some(proxy) = app.proxy.clone() {
                        std::thread::spawn(move || {
                            let _ = proxy.send_event(UserEvent::ExtInstallDone {
                                id,
                                result: Err(
                                    "invalid extension ID (32 letters a-p, from the store URL)"
                                        .to_string(),
                                ),
                            });
                        });
                    }
                } else if let Some(proxy) = app.proxy.clone() {
                    std::thread::spawn(move || {
                        let result = extensions::fetch_crx(&id)
                            .and_then(|bytes| extensions::install_crx_bytes(&bytes, &id))
                            .map(|(_count, name)| name);
                        let _ = proxy.send_event(UserEvent::ExtInstallDone { id, result });
                    });
                }
            }
            UserEvent::ExtInstallDone { id, result } => {
                app.extensions_list =
                    extensions::discover_extensions(&extensions::extensions_dir());
                let msg = match &result {
                    Ok(name) => format!(
                        "Installed {name} ({id}). New tabs pick it up — reload existing pages to apply."
                    ),
                    Err(e) => format!("Install failed: {e}"),
                };
                eprintln!("[ruzt] ext install {id}: {msg}");
                if app.layout_strip {
                    let is_ext_page = app
                        .active_tab
                        .and_then(|aid| app.tabs.iter().find(|t| t.record.id == aid))
                        .map(|t| t.record.url == EXT_URL)
                        .unwrap_or(false);
                    if is_ext_page {
                        if let Some(v) = app.active_view() {
                            let _ = v.load_html(&extensions_page_html(&app.extensions_list));
                        }
                        if let Some(proxy) = app.proxy.clone() {
                            std::thread::spawn(move || {
                                std::thread::sleep(std::time::Duration::from_millis(900));
                                let _ = proxy.send_event(UserEvent::ExtInstallBanner(msg));
                            });
                        }
                    }
                } else if let Some(sidebar) = &app.chrome {
                    let _ = sidebar.evaluate_script(&format!(
                        "refreshExtPanel([{}]); setExtStatus({})",
                        ext_items_json(&app.extensions_list),
                        js_str(&msg)
                    ));
                }
                app.sync_chrome();
            }
            UserEvent::ExtInstallBanner(msg) => {
                let is_ext_page = app
                    .active_tab
                    .and_then(|aid| app.tabs.iter().find(|t| t.record.id == aid))
                    .map(|t| t.record.url == EXT_URL)
                    .unwrap_or(false);
                if is_ext_page {
                    if let Some(v) = app.active_view() {
                        let html = html_escape(&msg).replace('\\', "\\\\").replace('\'', "\\'");
                        let _ = v.evaluate_script(&format!(
                            "(function(){{var t=0;var iv=setInterval(function(){{var m=document.querySelector('main');if(m){{clearInterval(iv);m.insertAdjacentHTML('afterbegin','<p class=\"note\" id=\"extstatus\">{html}</p>');}}}},100);setTimeout(function(){{clearInterval(iv);}},3000);}})();"
                        ));
                    }
                }
            }
            UserEvent::DragWindow =>
            {
                #[cfg(not(target_os = "macos"))]
                if let Some(w) = &app.window {
                    w.drag_window();
                }
            }
            UserEvent::MakeDefault => {
                #[cfg(target_os = "linux")]
                let ok = std::process::Command::new("xdg-settings")
                    .args(["set-default-web-browser", "ruzt-browser.desktop"])
                    .status()
                    .map(|st| st.success())
                    .unwrap_or(false);
                #[cfg(not(target_os = "linux"))]
                let ok = {
                    startup_log("make-default: use system Settings (not automatable here)");
                    false
                };
                if let Some(v) = app.active_view() {
                    let _ = v.evaluate_script(&format!(
                        "if(typeof setDefaultResult==='function') setDefaultResult({})",
                        ok
                    ));
                }
            }
            UserEvent::SwitchTabIndex(n) => {
                let target = app
                    .tabs
                    .iter()
                    .filter(|t| t.record.space_id.0 == app.active_space)
                    .nth(n)
                    .map(|t| t.record.id);
                if let Some(id) = target {
                    let _ = app.switch_tab(id);
                }
            }
            UserEvent::ToggleSplit => {
                let _ = app.toggle_split();
            }
            UserEvent::PeekTab(id) => {
                let _ = app.toggle_peek(id);
            }
            UserEvent::ToggleMute(id) => app.toggle_mute(id),
            UserEvent::DiscardTab(id) => app.discard_tab(id),
            UserEvent::TaskToggle => {
                *app.sync_signature.borrow_mut() = String::new();
                app.sync_chrome();
            }
            UserEvent::ShowDownloads => {
                if app.sidebar_mode != SidebarMode::Full {
                    app.sidebar_mode = SidebarMode::Full;
                }
                if let Some(sidebar) = &app.chrome {
                    let _ = sidebar.evaluate_script(
                        "var d=document.getElementById('dl'); if(d){d.style.display=''; d.scrollIntoView({block:'nearest'});}",
                    );
                }
                app.sync_chrome();
            }
            UserEvent::ShowExtensions => {
                if app.sidebar_mode == SidebarMode::Hidden {
                    app.sidebar_mode = SidebarMode::Full;
                }
                // Re-discover so unpacked extensions dropped into the
                // folder appear (and inject into new tabs) without a
                // restart.
                app.extensions_list =
                    extensions::discover_extensions(&extensions::extensions_dir());
                if app.layout_strip {
                    // No sidebar to host the panel: use the internal
                    // extensions page tab (focused if already open).
                    match app
                        .tabs
                        .iter()
                        .find(|t| t.record.url == EXT_URL)
                        .map(|t| t.record.id)
                    {
                        Some(id) => {
                            let _ = app.switch_tab(id);
                        }
                        None => {
                            let _ = app.add_tab(Some(EXT_URL.to_string()), false);
                        }
                    }
                } else if let Some(sidebar) = &app.chrome {
                    let _ = sidebar.evaluate_script(&format!(
                        "renderExtPanel([{}])",
                        ext_items_json(&app.extensions_list)
                    ));
                }
                app.sync_chrome();
            }
            UserEvent::ToggleSidebar => app.toggle_sidebar(),
            UserEvent::TogglePinActive => {
                if let Some(id) = app.active_tab {
                    if let Some(t) = app.tabs.iter_mut().find(|t| t.record.id == id) {
                        t.record.pinned = !t.record.pinned;
                    }
                }
                app.sync_chrome();
            }
            UserEvent::SwitchSpace(id) => {
                let _ = app.switch_space(id);
            }
            UserEvent::DownloadStarted { label, detail } => {
                let id = app.next_download_id;
                app.next_download_id += 1;
                app.upsert_download(DownloadItem {
                    id,
                    label: label.clone(),
                    status: "downloading".to_string(),
                    detail,
                    kind: "http",
                });
                // Remember the id->label pairing via detail reuse: finished
                // events carry the label, matched in DownloadFinished below.
                let _ = id;
            }
            UserEvent::DownloadFinished { label, success } => {
                if let Some(item) = app
                    .downloads
                    .iter_mut()
                    .rev()
                    .find(|d| d.kind == "http" && d.label == label && d.status == "downloading")
                {
                    item.status = if success {
                        "completed".to_string()
                    } else {
                        "failed".to_string()
                    };
                    let detail = item.detail.clone();
                    if success {
                        item.label = std::path::Path::new(&detail)
                            .file_name()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| label.clone());
                    }
                }
                app.sync_chrome();
            }
            UserEvent::TorrentAdd(magnet) => {
                let magnet = magnet.trim().to_string();
                if magnet.starts_with("magnet:") {
                    app.ensure_torrent_service();
                    app.next_download_id += 1;
                    let id = app.next_download_id;
                    app.upsert_download(DownloadItem {
                        id,
                        label: "Torrent".to_string(),
                        status: "fetching metadata…".to_string(),
                        detail: String::new(),
                        kind: "torrent",
                    });
                    if let Some(tx) = &app.torrent_tx {
                        let _ = tx.send(torrent::TorrentCmd::AddMagnet { id, magnet });
                    }
                } else {
                    eprintln!("[ruzt] torrent: ignoring non-magnet input");
                }
            }
            UserEvent::TorrentProgress { id, label, status } => {
                app.upsert_download(DownloadItem {
                    id,
                    label,
                    status,
                    detail: String::new(),
                    kind: "torrent",
                });
            }
            UserEvent::TorrentError { id, msg } => {
                app.upsert_download(DownloadItem {
                    id,
                    label: "Torrent".to_string(),
                    status: format!("error: {msg}"),
                    detail: String::new(),
                    kind: "torrent",
                });
            }
            UserEvent::OpenDownload(id) => {
                if let Some(item) = app.downloads.iter().find(|d| d.id == id) {
                    let detail = item.detail.clone();
                    if !detail.is_empty() {
                        open_download_path(&detail);
                    } else {
                        open_download_path(&downloads_dir().display().to_string());
                    }
                }
            }
        }
        if arm_relayout {
            self.app.relayout_until = Some(Instant::now() + std::time::Duration::from_millis(700));
            self.relayout_ticks = 3;
            if let Some(proxy) = self.proxy.clone() {
                for ms in [120u64, 300, 600] {
                    let p = proxy.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(ms));
                        let _ = p.send_event(UserEvent::Wakeup);
                    });
                }
            }
        }
    }
}

impl AppWithProxy {
    /// Create sidebar/topbar/tab webviews once GTK has allocated the
    /// window content. Creating WebKit views into a 1x1 GtkFixed wedges
    /// the whole layout at 1x1, so `maybe_init_views` waits for that.
    fn init_views(&mut self) {
        let Some(window) = self.app.window.as_ref() else {
            return;
        };
        let size = window.inner_size().to_logical::<f64>(window.scale_factor());
        let proxy = self.proxy.clone().expect("proxy created in main()");
        self.app.proxy = Some(proxy.clone());
        // Sidebar view (Arc-style, left, full height).
        let sidebar_proxy = proxy.clone();
        let sidebar_builder = WebViewBuilder::new()
            .with_bounds(Rect {
                position: LogicalPosition::new(0.0, 0.0).into(),
                size: LogicalSize::new(SIDEBAR_W, size.height).into(),
            })
            .with_html(SIDEBAR_HTML)
            .with_ipc_handler(move |req: wry::http::Request<String>| {
                if let Some(ev) = chrome_ipc_event(req.body()) {
                    let _ = sidebar_proxy.send_event(ev);
                }
            });
        let sidebar = window.build_view(sidebar_builder);
        match sidebar {
            Ok(c) => self.app.chrome = Some(c),
            Err(e) => eprintln!("failed to create sidebar view: {e}"),
        }

        // Topbar view (address pill over the content column).
        let topbar_proxy = proxy.clone();
        let topbar_builder = WebViewBuilder::new()
            .with_bounds(Rect {
                position: LogicalPosition::new(SIDEBAR_W, 0.0).into(),
                size: LogicalSize::new((size.width - SIDEBAR_W).max(1.0), TOPBAR_H).into(),
            })
            .with_html(TOPBAR_HTML)
            .with_ipc_handler(move |req: wry::http::Request<String>| {
                if let Some(ev) = chrome_ipc_event(req.body()) {
                    let _ = topbar_proxy.send_event(ev);
                }
            });
        let topbar = window.build_view(topbar_builder);
        match topbar {
            Ok(c) => self.app.topbar = Some(c),
            Err(e) => eprintln!("failed to create topbar view: {e}"),
        }

        if self.app.restore_session_data() {
            startup_log("session restored");
        } else if welcome_needed() {
            eprintln!("[ruzt] first run: opening welcome setup tab");
            if let Err(e) = self.app.add_tab(Some(WELCOME_SENTINEL.to_string()), false) {
                eprintln!("failed to create welcome tab: {e}");
            }
        } else if let Err(e) = self.app.add_tab(None, false) {
            eprintln!("failed to create first tab: {e}");
        }
        self.app.layout_all();
        self.app.sync_chrome();
        // Fresh windows start with the address bar focused.
        self.app.focus_address_pending = true;
        self.app.focus_attempts = 14;
        if let Some(proxy) = self.proxy.clone() {
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(350));
                let _ = proxy.send_event(UserEvent::Wakeup);
            });
        }
        startup_log("views ready");
    }
}

#[cfg(not(target_os = "linux"))]
impl ApplicationHandler<UserEvent> for AppWithProxy {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        // Proxy was created before run_app() in main() (winit's
        // ActiveEventLoop has no create_proxy in 0.30).
        let proxy = self.proxy.clone().expect("proxy created in main()");
        self.app.proxy = Some(proxy.clone());
        // Safety net: if no Resized event arrives promptly, initialize
        // views anyway (see tick) so the window is never empty.
        self.ready_deadline = Some(Instant::now() + std::time::Duration::from_millis(700));
        // Wake the loop at the deadline even if no native event arrives
        // (the wait loop alone never runs while it is asleep).
        if let Some(wake_proxy) = self.proxy.clone() {
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(750));
                let _ = wake_proxy.send_event(UserEvent::Wakeup);
            });
        }

        let mut attrs = WindowAttributes::default();
        attrs.title = "Ruzt Browser".to_string();
        attrs.inner_size = Some(LogicalSize::new(1280.0, 800.0).into());
        attrs.decorations = self.app.settings.controls == "native";
        attrs.window_icon = window_icon();
        let window = match event_loop.create_window(attrs) {
            Ok(w) => w,
            Err(e) => {
                eprintln!("failed to create window: {e}");
                event_loop.exit();
                return;
            }
        };

        self.app.window = Some(PlatformWindow::new(window));
        self.app.budget = Some(MemoryBudget::for_system(
            total_ram_mib(),
            PerformanceMode::Balanced,
        ));
        self.app.next_tab_id = 1;
        self.app.next_handle = 1;
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        self.handle(event);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Focused(true) | WindowEvent::Resized(_) => {
                self.app.layout_all();
                self.maybe_init_views();
                self.relayout_ticks = 3;
                self.app.relayout_until =
                    Some(Instant::now() + std::time::Duration::from_millis(700));
                if let Some(proxy) = self.proxy.clone() {
                    for ms in [120u64, 300, 600] {
                        let p = proxy.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(std::time::Duration::from_millis(ms));
                            let _ = p.send_event(UserEvent::Wakeup);
                        });
                    }
                }
            }
            WindowEvent::Focused(false) => {
                self.pressed_keys.clear();
                self.press_started_at.clear();
                self.tap_released_at.clear();
                self.last_accepted_at.clear();
                self.key_release_counter = 0;
                self.last_accepted_counter.clear();
            }
            WindowEvent::ModifiersChanged(m) => self.app.modifiers = m.state(),
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(code),
                        state,
                        ..
                    },
                ..
            } => match state {
                ElementState::Pressed => self.key_pressed(code),
                ElementState::Released => self.key_released(code),
                _ => {}
            },
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        self.tick();
    }
}

impl AppWithProxy {
    /// Create the chrome views only once GTK has allocated the container.
    /// On X11/Wayland the first `Resized` event arrives before GtkFixed has
    /// a real size; creating WebKit views into a 1x1 fixed wedges the whole
    /// layout at 1x1, so wait for the allocation instead.
    fn maybe_init_views(&mut self) {
        if self.views_ready {
            return;
        }
        let ready = self
            .app
            .window
            .as_ref()
            .map(|w| w.content_ready())
            .unwrap_or(false);
        if ready {
            self.views_ready = true;
            self.init_views();
        }
    }

    /// Apply a key press once. GTK can deliver the same X event to the
    /// window twice (window and focused view propagation); auto-repeat
    /// also arrives as press events without a release. Tracking held keys
    /// keeps shortcuts to one action per physical press.
    fn key_pressed(&mut self, code: KeyCode) {
        let now = Instant::now();
        if !self.pressed_keys.insert(code) {
            // Already held: duplicate delivery, auto-repeat, or a release
            // lost when an earlier shortcut moved focus to a new web
            // view. Recover only when the last accept is old and other
            // keys have cycled since — auto-repeat while holding this
            // key satisfies neither.
            let recover = self
                .last_accepted_at
                .get(&code)
                .map(|t| now.duration_since(*t) > std::time::Duration::from_millis(4000))
                .unwrap_or(false)
                && self
                    .last_accepted_counter
                    .get(&code)
                    .map(|c| self.key_release_counter.saturating_sub(*c) >= 2)
                    .unwrap_or(false);
            if !recover {
                return;
            }
        }
        let duplicate = self
            .tap_released_at
            .get(&code)
            .map(|t| now.duration_since(*t) < std::time::Duration::from_millis(2500))
            .unwrap_or(false)
            || self
                .last_accepted_at
                .get(&code)
                .map(|t| now.duration_since(*t) < std::time::Duration::from_millis(250))
                .unwrap_or(false);
        if !duplicate {
            self.press_started_at.insert(code, now);
            self.last_accepted_at.insert(code, now);
            self.last_accepted_counter
                .insert(code, self.key_release_counter);
            self.native_dispatch = true;
            self.shortcut(code);
            self.native_dispatch = false;
        }
    }

    fn key_released(&mut self, code: KeyCode) {
        self.key_release_counter = self.key_release_counter.wrapping_add(1);
        self.pressed_keys.remove(&code);
        if let Some(start) = self.press_started_at.remove(&code) {
            let now = Instant::now();
            if now.duration_since(start) < std::time::Duration::from_millis(40) {
                self.tap_released_at.insert(code, now);
            } else {
                self.tap_released_at.remove(&code);
            }
        }
    }

    /// Keyboard shortcuts shared by both event-loop backends.
    fn shortcut(&mut self, code: KeyCode) {
        if code == KeyCode::Escape {
            self.app.close_peek();
            return;
        }
        let ctrl_or_cmd = self.app.modifiers.control_key() || self.app.modifiers.super_key();
        if !ctrl_or_cmd {
            return;
        }
        match code {
            KeyCode::KeyL => {
                if let Some(c) = &self.app.topbar {
                    if let Some(w) = &self.app.window {
                        w.focus_view(c);
                    }
                    let _ = c.focus();
                    let _ = c.evaluate_script("focusAddress()");
                }
            }
            KeyCode::Digit1 => self.handle(UserEvent::SwitchTabIndex(0)),
            KeyCode::Digit2 => self.handle(UserEvent::SwitchTabIndex(1)),
            KeyCode::Digit3 => self.handle(UserEvent::SwitchTabIndex(2)),
            KeyCode::Digit4 => self.handle(UserEvent::SwitchTabIndex(3)),
            KeyCode::Digit5 => self.handle(UserEvent::SwitchTabIndex(4)),
            KeyCode::Digit6 => self.handle(UserEvent::SwitchTabIndex(5)),
            KeyCode::Digit7 => self.handle(UserEvent::SwitchTabIndex(6)),
            KeyCode::Digit8 => self.handle(UserEvent::SwitchTabIndex(7)),
            KeyCode::Digit9 => self.handle(UserEvent::SwitchTabIndex(8)),
            KeyCode::Backslash => self.handle(UserEvent::ToggleSplit),
            KeyCode::KeyB => self.handle(UserEvent::ToggleSidebar),
            KeyCode::KeyR => self.handle(UserEvent::Reload),
            KeyCode::KeyT => self.handle(UserEvent::NewTab(None)),
            KeyCode::KeyW => {
                if let Some(id) = self.app.active_tab {
                    self.handle(UserEvent::CloseTab(id.0));
                }
            }
            _ => {}
        }
    }

    /// Periodic work shared by both event-loop backends.
    fn tick(&mut self) {
        // Deferred relayout: the GtkFixed allocation lags a resize by a
        // frame or two (and applying bounds can itself trigger a container
        // reallocation), so re-run layout for a few ticks until settled.
        if self.relayout_ticks > 0 {
            self.relayout_ticks -= 1;
            self.app.layout_all();
        }
        if self.app.relayout_until.is_some_and(|t| Instant::now() >= t) {
            self.app.relayout_until = None;
        }
        // (No unconditional per-tick layout: repaints from constant
        // reallocation checks made hover/resize flicker on Wayland.
        // Tab-affecting events arm scheduled relayouts in handle().)
        // Sidebar slide animation: step toward target width; keep the
        // loop waking briefly so the animation actually plays.
        if self.views_ready && self.app.step_sidebar_animation() {
            if let Some(proxy) = self.proxy.clone() {
                let _ = proxy.send_event(UserEvent::Wakeup);
            }
        }
        if !self.views_ready {
            self.maybe_init_views();
            let deadline_passed = self
                .ready_deadline
                .map(|t| Instant::now() >= t)
                .unwrap_or(false);
            if !self.views_ready && deadline_passed && self.ready_retries < 30 {
                self.ready_retries += 1;
                if let Some(proxy) = self.proxy.clone() {
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(100));
                        let _ = proxy.send_event(UserEvent::Wakeup);
                    });
                }
            }
        }
        // Re-apply bounds a few times early on (spread over ~2s) so a
        // late GTK/WebKit allocation cannot leave a view at its default
        // 1x1 or an intermediate size.
        if self.views_ready && self.relayouts < 3 {
            let due = self
                .app
                .last_relayout
                .map(|t| t.elapsed() >= std::time::Duration::from_millis(700))
                .unwrap_or(true);
            if due {
                self.relayouts += 1;
                self.app.last_relayout = Some(Instant::now());
                self.app.layout_all();
            }
        }
        // Follow live desktop light/dark switches (portal/gsettings may
        // change while Ruzt is running).
        let theme_due = self
            .app
            .last_theme_check
            .map(|t| t.elapsed().as_secs() >= 10)
            .unwrap_or(true);
        if theme_due {
            self.app.last_theme_check = Some(Instant::now());
            let dark = system_prefers_dark();
            if dark != self.app.theme_dark {
                self.app.theme_dark = dark;
                self.app.apply_system_appearance();
                self.app.sync_chrome();
            }
        }
        let due = self
            .app
            .last_eviction_check
            .map(|t| t.elapsed().as_secs() >= 5)
            .unwrap_or(true);
        if due {
            self.app.memory_pass();
            self.app.last_eviction_check = Some(Instant::now());
        }
    }
}

#[cfg(target_os = "linux")]
fn run_linux(
    event_loop: tao::event_loop::EventLoop<UserEvent>,
    mut state: AppWithProxy,
    window: PlatformWindow,
) -> ! {
    state.app.window = Some(window);
    state.app.budget = Some(MemoryBudget::for_system(
        total_ram_mib(),
        PerformanceMode::Balanced,
    ));
    state.app.next_tab_id = 1;
    state.app.next_handle = 1;
    state.ready_deadline = Some(Instant::now() + std::time::Duration::from_millis(700));
    if let Some(wake_proxy) = state.proxy.clone() {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(750));
            let _ = wake_proxy.send_event(UserEvent::Wakeup);
        });
    }
    event_loop.run(move |event, _event_loop, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent { event, .. } => match event {
                WindowEvent::CloseRequested => *control_flow = ControlFlow::Exit,
                WindowEvent::Focused(true) | WindowEvent::Resized(_) => {
                    state.app.layout_all();
                    state.maybe_init_views();
                    state.relayout_ticks = 3;
                    state.app.relayout_until =
                        Some(Instant::now() + std::time::Duration::from_millis(700));
                    if let Some(proxy) = state.proxy.clone() {
                        for ms in [120u64, 300, 600] {
                            let p = proxy.clone();
                            std::thread::spawn(move || {
                                std::thread::sleep(std::time::Duration::from_millis(ms));
                                let _ = p.send_event(UserEvent::Wakeup);
                            });
                        }
                    }
                }
                WindowEvent::Focused(false) => {
                    state.pressed_keys.clear();
                    state.press_started_at.clear();
                    state.tap_released_at.clear();
                    state.last_accepted_at.clear();
                    state.key_release_counter = 0;
                    state.last_accepted_counter.clear();
                }
                WindowEvent::ModifiersChanged(m) => state.app.modifiers = m,
                WindowEvent::KeyboardInput { event, .. } => match event.state {
                    ElementState::Pressed => state.key_pressed(event.physical_key),
                    ElementState::Released => state.key_released(event.physical_key),
                    _ => {}
                },
                _ => {}
            },
            Event::UserEvent(ev) => state.handle(ev),
            Event::MainEventsCleared => state.tick(),
            _ => {}
        }
    })
}

// `App` needs to hand its proxy to create_tab_view without a field on the
// public struct literal dance; store it in a thread-local-free way via a
// small extension: we add the field through a wrapper below.
impl App {
    /// Keep native widgets and WebKit content in the same appearance as
    /// the Ruzt chrome (WebKitGTK derives prefers-color-scheme from GTK).
    fn apply_system_appearance(&self) {
        #[cfg(target_os = "linux")]
        apply_gtk_dark_preference(self.theme_dark);
    }
}

#[cfg(target_os = "linux")]
fn apply_gtk_dark_preference(dark: bool) {
    use gtk::prelude::*;
    if let Some(settings) = gtk::Settings::default() {
        settings.set_gtk_application_prefer_dark_theme(dark);
    }
}

/// Ask the freedesktop portal for `org.freedesktop.appearance color-scheme`.
/// Returns None when the portal (or gdbus) is unavailable, so callers can
/// fall back to desktop-specific settings.
#[cfg(target_os = "linux")]
fn portal_prefers_dark() -> Option<bool> {
    let out = std::process::Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            "org.freedesktop.portal.Desktop",
            "--object-path",
            "/org/freedesktop/portal/desktop",
            "--method",
            "org.freedesktop.portal.Settings.Read",
            "org.freedesktop.appearance",
            "color-scheme",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    // 1 = prefer dark, 2 = prefer light, 0 = no preference.
    if text.contains("uint32 1") {
        Some(true)
    } else if text.contains("uint32 2") {
        Some(false)
    } else {
        None
    }
}

#[cfg(target_os = "linux")]
fn find_in_path(prog: &str) -> Option<std::path::PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(prog);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Linux: a real GTK window with every WebKit view in one `GtkFixed`.
/// GTK negotiates Wayland or X11 by itself, so no Xwayland or
/// `GDK_BACKEND=x11` is forced.
#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    // WebKitGTK 4.1 miscomputes the CSS viewport under fractional Wayland
    // scaling (observed inflated viewports, huge rasters, renderer death:
    // "window becomes wide, then force-close"). Force GTK's integer-scale
    // path (1) on Wayland unless the user set GDK_SCALE themselves; the
    // compositor upscales buffers, geometry stays correct. Must run
    // before gtk::init().
    if std::env::var_os("WAYLAND_DISPLAY").is_some() && std::env::var_os("GDK_SCALE").is_none() {
        std::env::set_var("GDK_SCALE", "1");
    }
    if let Err(e) = gtk::init() {
        fatal_exit(&format!(
            "GTK initialization failed ({e}). Ruzt needs GTK 3 and WebKitGTK 4.1."
        ));
    }
    startup_log("starting (linux, gtk)");
    if let Some(display) = gtk::gdk::Display::default() {
        eprintln!("[ruzt] GTK backend: {:?}", display.backend());
    }
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    adblock::init();
    let extensions_list = extensions::init_extensions();
    let settings = load_settings();
    let layout_strip_init = settings.layout == "tabstrip";
    let tabstrip_h_init = settings.tabstrip_h.clamp(28.0, 84.0);
    let theme_dark_init = system_prefers_dark();
    apply_gtk_dark_preference(theme_dark_init);
    let win = match WindowBuilder::new()
        .with_title("Ruzt Browser")
        .with_inner_size(LogicalSize::new(1280.0, 800.0))
        .with_min_inner_size(LogicalSize::new(480.0, 320.0))
        // Always decorated on Linux so resize grips exist even when Ruzt
        // draws its own window buttons (windows/macos styles strip the
        // GTK titlebar contents below instead of dropping decorations).
        .with_decorations(true)
        .with_window_icon(window_icon())
        .build(&event_loop)
    {
        Ok(w) => w,
        Err(e) => fatal_exit(&format!("failed to create window: {e}")),
    };
    use gtk::prelude::*;
    use tao::platform::unix::WindowExtUnix;
    let fixed = gtk::Fixed::new();
    let Some(vbox) = win.default_vbox() else {
        fatal_exit("GTK window has no default vbox; cannot host the browser views.");
    };
    vbox.pack_start(&fixed, true, true, 0);
    fixed.show_all();
    // tao shows the window (and its still-empty vbox) before we add the
    // GtkFixed. GTK3 keeps the empty box at 1x1 unless it is shown/queued
    // again, which would leave the whole chrome laid out in a 1x1
    // container. Show the tree once more and force a resize pass.
    fixed.set_hexpand(true);
    fixed.set_vexpand(true);
    vbox.show_all();
    vbox.queue_resize();
    win.gtk_window().queue_resize();
    let window = PlatformWindow::new(win, fixed);
    let handler = AppWithProxy {
        app: App {
            proxy: Some(proxy.clone()),
            settings,
            layout_strip: layout_strip_init,
            theme_dark: theme_dark_init,
            sidebar_mode: SidebarMode::Full,
            sidebar_anim_width: SIDEBAR_W,
            spaces: default_spaces(),
            active_space: 1,
            extensions_list,
            tabstrip_h: tabstrip_h_init,
            ..App::default()
        },
        proxy: Some(proxy),
        views_ready: false,
        ready_deadline: None,
        ready_retries: 0,
        relayouts: 0,
        pressed_keys: std::collections::HashSet::new(),
        press_started_at: std::collections::HashMap::new(),
        tap_released_at: std::collections::HashMap::new(),
        last_accepted_at: std::collections::HashMap::new(),
        key_release_counter: 0,
        last_accepted_counter: std::collections::HashMap::new(),
        native_dispatch: false,
        relayout_ticks: 0,
    };
    run_linux(event_loop, handler, window)
}

#[cfg(not(target_os = "linux"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = winit::event_loop::EventLoop::<UserEvent>::with_user_event().build()?;
    let proxy = event_loop.create_proxy();
    adblock::init();
    let extensions_list = extensions::init_extensions();
    let settings = load_settings();
    let layout_strip_init = settings.layout == "tabstrip";
    let tabstrip_h_init = settings.tabstrip_h.clamp(28.0, 84.0);
    let theme_dark_init = system_prefers_dark();
    let mut handler = AppWithProxy {
        app: App {
            proxy: Some(proxy.clone()),
            settings,
            layout_strip: layout_strip_init,
            theme_dark: theme_dark_init,
            sidebar_mode: SidebarMode::Full,
            sidebar_anim_width: SIDEBAR_W,
            spaces: default_spaces(),
            active_space: 1,
            extensions_list,
            tabstrip_h: tabstrip_h_init,
            ..App::default()
        },
        proxy: Some(proxy),
        views_ready: false,
        ready_deadline: None,
        ready_retries: 0,
        relayouts: 0,
        pressed_keys: std::collections::HashSet::new(),
        press_started_at: std::collections::HashMap::new(),
        tap_released_at: std::collections::HashMap::new(),
        last_accepted_at: std::collections::HashMap::new(),
        key_release_counter: 0,
        last_accepted_counter: std::collections::HashMap::new(),
        native_dispatch: false,
        relayout_ticks: 0,
    };
    event_loop.run_app(&mut handler)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_page_escapes_hostile_url() {
        let html = error_html_for("https://exa<mple.test/\"><script>alert(1)</script>");
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(html.contains("&quot;"));
    }

    #[test]
    fn error_page_offers_http_only_for_https() {
        let secure = error_html_for("https://example.com/path");
        assert!(secure.contains("data-http=\"http://example.com/path\""));
        let plain = error_html_for("http://example.com/");
        assert!(plain.contains("data-http=\"\""));
    }

    #[test]
    fn error_page_host_has_no_scheme() {
        let html = error_html_for("https://example.com/a/b");
        assert!(html.contains("<code>example.com</code>"));
    }
}
