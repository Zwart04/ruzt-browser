#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

//! Ruzt desktop shell over WebView2, WKWebView or WebKitGTK.

use std::cell::{Cell, RefCell};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use browser_core::*;
#[cfg(target_os = "linux")]
use tao::{
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::{Icon, WindowBuilder},
};
#[cfg(target_os = "macos")]
use winit::keyboard::{Key, ModifiersState, NamedKey};
#[cfg(not(target_os = "linux"))]
use winit::{
    application::ApplicationHandler,
    event::{ElementState, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoopProxy},
    window::{Icon, WindowAttributes, WindowId},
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

const SIDEBAR_W: i32 = 224;
const TOPBAR_H: i32 = 44;
const MIN_WINDOW: LogicalSize<i32> = LogicalSize::new(480, 320);
const DEFAULT_WINDOW: LogicalSize<i32> = LogicalSize::new(1100, 700);

fn initial_window_size(available: LogicalSize<i32>) -> LogicalSize<i32> {
    LogicalSize::new(
        (available.width * 9 / 10).clamp(MIN_WINDOW.width, DEFAULT_WINDOW.width),
        (available.height * 6 / 7).clamp(MIN_WINDOW.height, DEFAULT_WINDOW.height),
    )
}

/// Start page override for testing and packaging.
fn home_url() -> String {
    match std::env::var("RUZT_START_URL") {
        Ok(v) if !v.trim().is_empty() => v,
        _ => start_url_for(&load_settings().start_page),
    }
}

/// Window/taskbar icon from the bundled Ruzt logo.
fn window_icon() -> Option<Icon> {
    let img = image::load_from_memory(include_bytes!("../../../assets/icon-512.png")).ok()?;
    let rgba = img.into_rgba8();
    let (width, height) = rgba.dimensions();
    Icon::from_rgba(rgba.into_raw(), width, height).ok()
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
    ToggleLayout,
    ClosePanel,
    ClosePeek,
    FocusAddress,
    ChromeReady(bool), // true for the toolbar, false for the sidebar
    #[cfg(target_os = "linux")]
    WindowStateChanged,
    #[cfg(target_os = "linux")]
    ViewportChanged,
    #[cfg(target_os = "linux")]
    MaintenanceTick,
    DownloadStarted {
        label: String,
        detail: String,
    },
    DownloadFinished {
        label: String,
        success: bool,
    },
    TorrentAdd(String),
    WelcomeDone {
        tab_id: u64,
        choice: WelcomeChoice,
    },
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
    ResizeSidebar(i32),
    PageTitle {
        tab_id: u64,
        title: String,
    },
    #[cfg(target_os = "linux")]
    LoadFailed {
        tab_id: u64,
        tls: bool,
        uri: String,
    },
    Favicon {
        host: String,
        icon: Option<String>,
    },
    /// A newer GitHub release than this build (release tag name).
    UpdateAvailable(String),
    OpenUpdate,
    CycleSearchEngine,
    SuggestRows(u8),
    SuggestQuery(String),
    CloseActiveTab,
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
    ResizeTabbar(i32),
    TabbarResizeDone,
    DragWindow,
    ShowDownloads,
    ShowExtensions,
    MakeDefault(u64),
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
    shown: Cell<bool>,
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
            color: "#71869b",
        },
        SpaceDef {
            id: 2,
            name: "Work",
            color: "#668470",
        },
        SpaceDef {
            id: 3,
            name: "Study",
            color: "#94746f",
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
            let home = if cfg!(target_os = "windows") {
                "USERPROFILE"
            } else {
                "HOME"
            };
            std::env::var_os(home).map(|path| std::path::PathBuf::from(path).join("Downloads/Ruzt"))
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Panel {
    Downloads,
    Extensions,
    Tasks,
}

fn view_rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
    Rect {
        position: LogicalPosition::new(x, y).into(),
        size: LogicalSize::new(width.max(1), height.max(1)).into(),
    }
}

#[derive(Default)]
struct App {
    sidebar: Option<WebView>,
    sidebar_shown: Cell<bool>,
    topbar: Option<WebView>,
    settings: Settings,
    theme_dark: bool,
    #[cfg(target_os = "linux")]
    last_theme_check: Option<Instant>,
    sidebar_mode: SidebarMode,
    sidebar_width: i32,
    panel: Option<Panel>,
    ext_status: String,
    /// Newer release tag reported by the update check, if any.
    update_version: Option<String>,
    chrome_scripts: RefCell<(String, String)>,
    spaces: Vec<SpaceDef>,
    active_space: u64,
    downloads: Vec<DownloadItem>,
    next_download_id: u64,
    split_tab: Option<TabId>,
    peek_view: Option<WebView>,
    peek_tab: Option<TabId>,
    last_session_json: String,
    torrent_tx: Option<std::sync::mpsc::Sender<torrent::TorrentCmd>>,
    tabs: Vec<TabView>,
    active_tab: Option<TabId>,
    next_tab_id: u64,
    next_handle: u64,
    #[cfg(target_os = "macos")]
    modifiers: ModifiersState,
    #[cfg(target_os = "windows")]
    resize_direction: Option<winit::window::ResizeDirection>,
    #[cfg(not(target_os = "linux"))]
    last_eviction_check: Option<Instant>,
    budget: Option<MemoryBudget>,
    proxy: Option<EventLoopProxy<UserEvent>>,
    extensions_list: Vec<extensions::ExtensionInfo>,
    focus_address_pending: bool,
    topbar_ready: bool,
    sidebar_ready: bool,
    suggest_height: i32,
    /// host -> favicon data URL (None = fetch failed; don't retry this run)
    favicon_cache: std::collections::HashMap<String, Option<String>>,
    favicon_pending: std::collections::HashSet<String>,
    window: Option<PlatformWindow>,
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
    if let Some(site) = known_site(&t.to_ascii_lowercase()) {
        return format!("https://{site}");
    }
    let looks_like_host =
        !t.contains(char::is_whitespace) && t.contains('.') && !t.starts_with('.');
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

const UPDATE_FEED: &str = "https://api.github.com/repos/Zwart04/ruzt-browser/releases/latest";
const UPDATE_PAGE: &str = "https://github.com/Zwart04/ruzt-browser/releases/latest";

/// Version compiled into this build: the release tag in CI, else Cargo's.
fn current_version() -> &'static str {
    option_env!("RUZT_BUILD_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

/// `v0.1.7`, `0.1.7`, `0.1.7-rc.1+22` -> (0, 1, 7). Pre-release and build
/// suffixes are ignored, so a release candidate never looks newer than the
/// release it precedes.
fn version_tuple(tag: &str) -> Option<(u64, u64, u64)> {
    let tag = tag.trim();
    let core = tag.strip_prefix(['v', 'V']).unwrap_or(tag);
    let mut parts = core.split(['-', '+']).next()?.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next().map_or(Some(0), |p| p.parse().ok())?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn newer_release(current: &str, candidate: &str) -> bool {
    match (version_tuple(current), version_tuple(candidate)) {
        (Some(current), Some(candidate)) => candidate > current,
        _ => false,
    }
}

/// Ask GitHub Releases for the latest tag once per launch, on a worker
/// thread. A failure here is silent: an unreachable feed must never delay or
/// fail a start.
fn spawn_update_check(proxy: EventLoopProxy<UserEvent>) {
    std::thread::spawn(move || {
        use std::io::Read as _;
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(std::time::Duration::from_secs(8)))
            .build()
            .new_agent();
        let Ok(resp) = agent
            .get(UPDATE_FEED)
            .header(
                "User-Agent",
                "RuztBrowser/0.1 (+https://github.com/Zwart04/ruzt-browser)",
            )
            .header("Accept", "application/vnd.github+json")
            .call()
        else {
            return;
        };
        let mut body = String::new();
        if resp
            .into_body()
            .into_reader()
            .take(65_536)
            .read_to_string(&mut body)
            .is_err()
        {
            return;
        }
        let tag = serde_json::from_str::<serde_json::Value>(&body)
            .ok()
            .and_then(|json| json.get("tag_name")?.as_str().map(str::to_string));
        if let Some(tag) = tag {
            if newer_release(current_version(), &tag) {
                let _ = proxy.send_event(UserEvent::UpdateAvailable(tag));
            }
        }
    });
}

/// The `update_check` setting, overridable for tests and offline runs.
fn update_check_enabled(settings: &Settings) -> bool {
    settings.update_check
        && !std::env::var("RUZT_UPDATE_CHECK").is_ok_and(|v| {
            v == "0" || v.eq_ignore_ascii_case("false") || v.eq_ignore_ascii_case("off")
        })
}

/// Fetch `https://<host>/favicon.ico` on a background thread and report
/// back a data URL shared by tabs from the same host.
fn spawn_favicon_fetch(proxy: EventLoopProxy<UserEvent>, host: String) {
    std::thread::spawn(move || {
        let icon = fetch_favicon(&host);
        let _ = proxy.send_event(UserEvent::Favicon { host, icon });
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
        .take(65_537)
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
const CHROME_JS: &str = include_str!("../assets/chrome.js");
const CHROME_CSS: &str = include_str!("../assets/chrome.css");
const WELCOME_HTML: &str = include_str!("../assets/welcome.html");
const NEW_TAB_HTML: &str = include_str!("../assets/newtab.html");
/// Internal sentinel URL for the first-run welcome tab (never navigated to).
const WELCOME_SENTINEL: &str = "ruzt://welcome";
const NEW_TAB_URL: &str = "ruzt://newtab";

/// Internal tabs use the same empty address field as a new tab.
fn address_display(url: &str) -> &str {
    if matches!(url, NEW_TAB_URL | WELCOME_SENTINEL) {
        ""
    } else {
        url
    }
}

/// JSON array (as JS source) of extension summaries for the sidebar panel.
fn ext_items_json(list: &[extensions::ExtensionInfo]) -> String {
    let items: Vec<String> = list
        .iter()
        .map(|e| {
            format!(
                "{{\"name\":{},\"ver\":{},\"scripts\":{},\"bg\":{}}}",
                js_str(e.manifest_name.as_deref().unwrap_or(&e.dir_name)),
                js_str(e.manifest_version.as_deref().unwrap_or("?")),
                e.script_count,
                e.background.is_some()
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

/// Append to `ruzt.log` so silent GUI launch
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

fn default_controls() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else {
        "macos"
    }
}

#[derive(Clone, Debug, serde::Deserialize)]
struct WelcomeChoice {
    start: String,
    layout: String,
    icons: String,
    controls: String,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Settings {
    start_page: String,
    layout: String,
    tab_icons: String,
    controls: String,
    search_engine: String,
    /// Tab-strip row height in tabstrip layout (draggable, clamped).
    tabstrip_h: f64,
    /// Check GitHub Releases for a newer version once per launch.
    update_check: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            start_page: "duckduckgo".to_string(),
            layout: "sidebar".to_string(),
            tab_icons: "site".to_string(),
            controls: default_controls().to_string(),
            search_engine: "duckduckgo".to_string(),
            tabstrip_h: 40.0,
            update_check: true,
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

/// Linux follows the portal first, then desktop GTK settings.
#[cfg(target_os = "linux")]
fn system_prefers_dark() -> bool {
    use gtk::prelude::*;
    if let Some(dark) = portal_prefers_dark() {
        return dark;
    }
    if let Some(schema) = gtk::gio::SettingsSchemaSource::default()
        .and_then(|source| source.lookup("org.gnome.desktop.interface", true))
        .filter(|schema| schema.has_key("color-scheme"))
    {
        let settings =
            gtk::gio::Settings::new_full(&schema, None::<&gtk::gio::SettingsBackend>, None);
        match settings.string("color-scheme").as_str() {
            "prefer-dark" => return true,
            "prefer-light" => return false,
            _ => {}
        }
        if schema.has_key("gtk-theme")
            && settings
                .string("gtk-theme")
                .to_ascii_lowercase()
                .contains("dark")
        {
            return true;
        }
    }
    gtk::Settings::default()
        .and_then(|s| s.gtk_theme_name())
        .is_some_and(|name| name.to_ascii_lowercase().contains("dark"))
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

#[cfg(any(target_os = "linux", test))]
const ERROR_HTML: &str = include_str!("../assets/error.html");

/// Escape text/attribute values before inserting them into the local
/// error page. The URL comes from the web and must never become markup or
/// executable script inside Ruzt's privileged error page.
#[cfg(any(target_os = "linux", test))]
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
#[cfg(any(target_os = "linux", test))]
fn error_html_kind(url: &str, tls: bool) -> String {
    let host = url
        .split("://")
        .nth(1)
        .map(|rest| rest.split('/').next().unwrap_or(rest))
        .unwrap_or(url);
    let http_link = url
        .strip_prefix("https://")
        .map_or_else(String::new, |rest| {
            format!(
                "<a id=\"http\" href=\"http://{}\">Continue via HTTP (insecure)</a>",
                html_escape(rest)
            )
        });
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
    let mut html = String::with_capacity(ERROR_HTML.len() + detail.len());
    let mut rest = ERROR_HTML;
    let escaped_url = html_escape(url);
    for (marker, value) in [
        ("__HOST__", host_esc.as_str()),
        ("__HEADING__", heading),
        ("__DETAIL__", detail.as_str()),
        ("__URL_ATTR__", escaped_url.as_str()),
        ("__HTTP_LINK__", http_link.as_str()),
        ("__URL_TEXT__", escaped_url.as_str()),
    ] {
        let (before, after) = rest.split_once(marker).expect("error page marker");
        html.push_str(before);
        html.push_str(value);
        rest = after;
    }
    html.push_str(rest);
    html
}

/// Map one chrome IPC message (sidebar or topbar) to a UserEvent.
/// Only the dedicated chrome views may dispatch these actions.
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
    } else if body == "toggle_layout" {
        Some(UserEvent::ToggleLayout)
    } else if body == "close_panel" {
        Some(UserEvent::ClosePanel)
    } else if body == "chrome_ready" {
        Some(UserEvent::ChromeReady(true))
    } else if body == "chrome_ready:sidebar" {
        Some(UserEvent::ChromeReady(false))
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
        .and_then(|s| s.parse::<i32>().ok())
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
    } else if let Some(q) = body.strip_prefix("suggestq:") {
        Some(UserEvent::SuggestQuery(q.to_string()))
    } else if let Some(rows) = body
        .strip_prefix("suggest:")
        .and_then(|n| n.parse::<u8>().ok())
    {
        Some(UserEvent::SuggestRows(rows))
    } else if body == "cycle_engine" {
        Some(UserEvent::CycleSearchEngine)
    } else if body == "ext_menu" {
        Some(UserEvent::ShowExtensions)
    } else if body == "home" {
        Some(UserEvent::Navigate(home_url()))
    } else if body == "update" {
        Some(UserEvent::OpenUpdate)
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
        .and_then(|s| s.parse::<i32>().ok())
    {
        Some(UserEvent::ResizeSidebar(w))
    } else {
        body.strip_prefix("dl:")
            .and_then(|s| s.parse().ok())
            .map(UserEvent::OpenDownload)
    }
}

impl App {
    fn uses_tabstrip(&self) -> bool {
        self.settings.layout == "tabstrip"
    }

    fn regions(&self, size: LogicalSize<i32>) -> (Rect, Option<Rect>, Rect) {
        let sidebar_width = if self.panel.is_some() {
            self.sidebar_width
        } else if self.uses_tabstrip() {
            0
        } else {
            match self.sidebar_mode {
                SidebarMode::Full => self.sidebar_width,
                SidebarMode::Icons => 52,
                SidebarMode::Hidden => 0,
            }
        }
        .min((size.width - 300).max(0));
        let strip_height = if self.uses_tabstrip() {
            self.tabstrip_height()
        } else {
            0
        };
        let top = (TOPBAR_H + strip_height + self.suggest_height).min((size.height - 1).max(1));
        (
            view_rect(0, 0, size.width, top),
            (sidebar_width > 0).then(|| view_rect(0, top, sidebar_width, size.height - top)),
            view_rect(
                sidebar_width,
                top,
                size.width - sidebar_width,
                size.height - top,
            ),
        )
    }

    fn tabstrip_height(&self) -> i32 {
        self.settings.tabstrip_h.clamp(28.0, 84.0).round() as i32
    }

    fn layout_all(&self) {
        let Some(window) = &self.window else { return };
        let size = window.content_size();
        if size.width <= 1 || size.height <= 1 {
            return;
        }
        let (header, sidebar, page) = self.regions(size);
        if let Some(view) = &self.topbar {
            window.set_view_bounds(view, header);
        }
        if let Some(view) = &self.sidebar {
            let shown = sidebar.is_some();
            if self.sidebar_shown.replace(shown) != shown {
                let _ = view.set_visible(shown);
            }
            if let Some(bounds) = sidebar {
                window.set_view_bounds(view, bounds);
            }
        }

        let (x, y) = page.position.to_logical::<i32>(1.0).into();
        let (width, height) = page.size.to_logical::<i32>(1.0).into();
        let split = self.split_tab.filter(|id| {
            Some(*id) != self.active_tab
                && self.active_tab.is_some()
                && self
                    .tabs
                    .iter()
                    .any(|t| t.record.id == *id && t.view.is_some())
        });
        let left = if split.is_some() {
            width * 55 / 100
        } else {
            width
        };
        for tab in &self.tabs {
            if let Some(view) = &tab.view {
                let bounds = if Some(tab.record.id) == self.active_tab {
                    Some(view_rect(x, y, left, height))
                } else if Some(tab.record.id) == split {
                    Some(view_rect(x + left, y, width - left, height))
                } else {
                    None
                };
                let shown = bounds.is_some();
                if tab.shown.replace(shown) != shown {
                    let _ = view.set_visible(shown);
                }
                if let Some(bounds) = bounds {
                    window.set_view_bounds(view, bounds);
                }
            }
        }
        if let Some(view) = &self.peek_view {
            let w = width * 62 / 100;
            let h = height * 72 / 100;
            window.set_view_bounds(
                view,
                view_rect(x + (width - w) / 2, y + (height - h) / 2, w, h),
            );
        }
    }

    fn tab_json(&self, t: &TabView, icons: bool) -> String {
        let on = Some(t.record.id) == self.active_tab;
        format!(
            "{{\"id\":{},\"url\":{},\"title\":{},\"on\":{},\"pinned\":{},\"muted\":{},\"state\":{},\"live\":{},\"est\":{},\"icon\":{}}}",
            t.record.id.0,
            js_str(&t.record.url),
            js_str(&t.record.title),
            on,
            t.record.pinned,
            t.record.muted,
            js_str(&format!("{:?}", t.record.state)),
            t.view.is_some(),
            t.record.estimated_renderer_mib.map(|v| v.to_string()).unwrap_or_else(|| "null".to_string()),
            js_str(if icons { t.icon.as_deref().unwrap_or("") } else { "" })
        )
    }

    fn sync_chrome(&self) {
        let theme = if self.theme_dark { "dark" } else { "light" };
        let icons = self.settings.tab_icons == "site";
        let address = self
            .active_tab
            .and_then(|id| self.tabs.iter().find(|t| t.record.id == id))
            .map_or("", |t| address_display(&t.record.url));
        let (panel, panel_data) = match self.panel {
            Some(Panel::Downloads) => (
                "downloads",
                self.downloads
                    .iter()
                    .map(|d| {
                        serde_json::json!({
                "id":d.id, "label":d.label, "detail":d.detail, "status":d.status, "kind":d.kind
            }).to_string()
                    })
                    .collect::<Vec<_>>()
                    .join(","),
            ),
            Some(Panel::Extensions) => ("extensions", ext_items_json(&self.extensions_list)),
            Some(Panel::Tasks) => (
                "tasks",
                self.tabs
                    .iter()
                    .map(|t| self.tab_json(t, false))
                    .collect::<Vec<_>>()
                    .join(","),
            ),
            None => ("", String::new()),
        };
        let controls = match self.settings.controls.as_str() {
            "macos" => "macos",
            "windows" => "windows",
            _ => default_controls(),
        };
        let spaces = self
            .spaces
            .iter()
            .map(|s| {
                serde_json::json!({
                    "id":s.id, "name":s.name, "color":s.color, "on":s.id == self.active_space
                })
                .to_string()
            })
            .collect::<Vec<_>>()
            .join(",");
        let tabstrip = self.uses_tabstrip();
        let list = if tabstrip || self.panel.is_none() {
            self.tabs
                .iter()
                .filter(|t| t.record.space_id.0 == self.active_space)
                .map(|t| self.tab_json(t, icons))
                .collect::<Vec<_>>()
                .join(",")
        } else {
            String::new()
        };
        let strip = if tabstrip { list.as_str() } else { "" };
        let sidebar_tabs = if !tabstrip && self.panel.is_none() {
            list.as_str()
        } else {
            ""
        };
        let fullscreen = self
            .window
            .as_ref()
            .is_some_and(PlatformWindow::is_fullscreen);
        let maximized = self
            .window
            .as_ref()
            .is_some_and(PlatformWindow::is_maximized);
        let top = format!("updateToolbar('{theme}', '{controls}', {}, {}, {icons}, {}, {}, {}, {}, {fullscreen}, {maximized}, [{}], {})",
            tabstrip, self.tabstrip_height(), self.downloads.len(), self.extensions_list.len(),
            js_str(&self.settings.search_engine), js_str(address), strip,
            js_str(self.update_version.as_deref().unwrap_or("")));
        let side = format!("updateSidebar('{theme}', {}, {icons}, [{spaces}], [{sidebar_tabs}], '{panel}', [{panel_data}], {})",
            self.sidebar_mode == SidebarMode::Icons && self.panel.is_none(), js_str(&self.ext_status));
        let mut scripts = self.chrome_scripts.borrow_mut();
        if self.topbar_ready && scripts.0 != top {
            if let Some(view) = &self.topbar {
                let _ = view.evaluate_script(&top);
                scripts.0 = top;
            }
        }
        if self.sidebar_ready && scripts.1 != side {
            if let Some(view) = &self.sidebar {
                let _ = view.evaluate_script(&side);
                scripts.1 = side;
            }
        }
    }

    fn focus_address(&mut self) {
        if !self.topbar_ready {
            self.focus_address_pending = true;
        } else if let (Some(window), Some(view)) = (&self.window, &self.topbar) {
            self.focus_address_pending = false;
            window.focus_view(view);
            let _ = view.evaluate_script("focusAddress()");
        }
    }

    fn set_tabstrip_height(&mut self, height: i32) {
        let next = f64::from(height.clamp(28, 84));
        if self.settings.tabstrip_h == next {
            return;
        }
        self.settings.tabstrip_h = next;
        self.layout_all();
        self.sync_chrome();
    }

    fn record_navigation(&mut self, tab_id: u64, url: String) {
        // Internal HTML and failed provisional loads can report about:blank.
        if url.is_empty() || url == "about:blank" {
            return;
        }
        let Some(tab) = self.tabs.iter_mut().find(|t| t.record.id.0 == tab_id) else {
            return;
        };
        let host = url_host(&url);
        if url_host(&tab.record.url) != host || tab.icon.is_none() {
            tab.icon = None;
            if let Some(host) = host {
                if let Some(cached) = self.favicon_cache.get(&host) {
                    tab.icon.clone_from(cached);
                } else if self.favicon_pending.len() < 8
                    && self.favicon_pending.insert(host.clone())
                {
                    if let Some(proxy) = &self.proxy {
                        spawn_favicon_fetch(proxy.clone(), host);
                    }
                }
            }
        }
        if tab.record.url != url {
            tab.record.title.clone_from(&url);
        }
        tab.record.url = url;
        self.sync_chrome();
    }

    fn address_suggestions(&self, query: &str) -> Vec<(String, String, &'static str)> {
        let q = query.trim();
        if q.is_empty() || q.len() > 2048 {
            return Vec::new();
        }
        let q = q.to_lowercase();
        let mut rows = Vec::new();
        if let Some(site) = known_site(&q) {
            rows.push((site.to_string(), format!("https://{site}"), "Visit"));
        }
        for tab in self.tabs.iter().rev().filter(|t| {
            t.record.space_id.0 == self.active_space && Some(t.record.id) != self.active_tab
        }) {
            let url = &tab.record.url;
            if !(url.starts_with("https://") || url.starts_with("http://"))
                || rows.iter().any(|(_, found, _)| found == url)
            {
                continue;
            }
            if url.to_lowercase().contains(&q) || tab.record.title.to_lowercase().contains(&q) {
                rows.push((tab.record.title.clone(), url.clone(), "Visit"));
                if rows.len() == 5 {
                    break;
                }
            }
        }
        rows
    }
    fn toggle_panel(&mut self, panel: Option<Panel>) {
        self.panel = if self.panel == panel { None } else { panel };
        self.layout_all();
        self.sync_chrome();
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
        let proxy = self
            .proxy
            .clone()
            .expect("event loop proxy set in resumed()");
        let tab_id = self.tabs[idx].record.id.0;
        let mut builder = WebViewBuilder::new()
            .with_visible(false)
            .with_focused(false)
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
        // Only the bundled welcome document receives this capability.
        let welcome_key = if url == WELCOME_SENTINEL {
            use base64::Engine as _;
            let mut random = [0; 16];
            getrandom::fill(&mut random).map_err(std::io::Error::other)?;
            let key = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(random) + ":";
            builder = builder.with_html(
                WELCOME_HTML
                    .replace("__WELCOME_KEY__", &key)
                    .replace("__DEFAULT_CONTROLS__", default_controls()),
            );
            Some(key)
        } else {
            builder = if url == NEW_TAB_URL {
                builder.with_html(NEW_TAB_HTML)
            } else {
                builder.with_url(url)
            };
            None
        };
        let ipc_proxy = proxy.clone();
        builder = builder.with_ipc_handler(move |req: wry::http::Request<String>| {
            let body = req.body();
            if let Some(action) = welcome_key.as_ref().and_then(|key| body.strip_prefix(key)) {
                let event = if action == "default" {
                    Some(UserEvent::MakeDefault(tab_id))
                } else {
                    serde_json::from_str(action)
                        .ok()
                        .map(|choice| UserEvent::WelcomeDone { tab_id, choice })
                };
                if let Some(event) = event {
                    let _ = ipc_proxy.send_event(event);
                }
            } else if let Some(rest) = body.strip_prefix("ext:") {
                let _ = ipc_proxy.send_event(UserEvent::ExtMessage {
                    tab_id,
                    body: rest.to_string(),
                });
            }
        });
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
        let page = self.regions(window.content_size()).2;
        #[cfg(target_os = "windows")]
        let builder = extensions::apply_extension_config(builder);
        let view = window.build_view(builder, page)?;
        #[cfg(target_os = "windows")]
        {
            connect_windows_shortcuts(&view, proxy.clone());
            connect_windows_load_diagnostics(&view);
            adblock::apply_windows(&view);
        }
        // WebKitGTK reports TLS and provisional load failures separately.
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
                // Downloads interrupt the provisional load without replacing
                // the current document. Cancellations are not failures either.
                if error.matches(webkit2gtk::NetworkError::Cancelled)
                    || error.matches(webkit2gtk::PolicyError::FrameLoadInterruptedByPolicyChange)
                {
                    return true;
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
        tab.shown.set(false);
        tab.view = Some(view);
        Ok(())
    }

    fn add_tab(&mut self, url: Option<String>) -> Result<(), Box<dyn std::error::Error>> {
        let previous = self.active_tab;
        let id = TabId(self.next_tab_id);
        self.next_tab_id += 1;
        let start = url.as_deref().map_or_else(
            || NEW_TAB_URL.to_string(),
            |u| normalize_with(u, &self.settings.search_engine),
        );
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
            shown: Cell::new(false),
        });
        let idx = self.tabs.len() - 1;
        if let Err(err) = self.create_tab_view(idx, &start) {
            self.tabs.pop();
            return Err(err);
        }
        self.tabs[idx].record.mark_active(now_s())?;
        self.tabs[idx].record.title = match start.as_str() {
            NEW_TAB_URL => "New Tab".to_string(),
            WELCOME_SENTINEL => "Welcome to Ruzt".to_string(),
            _ => start.clone(),
        };
        if let Some(prev) = previous.and_then(|id| self.tabs.iter_mut().find(|t| t.record.id == id))
        {
            let _ = prev.record.transition_to(TabLifecycle::Background);
        }
        self.active_tab = Some(id);
        self.layout_all();
        self.sync_chrome();
        self.force_active_address();
        self.save_session_if_changed();
        if start == NEW_TAB_URL {
            self.focus_address();
        }
        Ok(())
    }

    fn switch_tab(&mut self, id: TabId) -> Result<(), Box<dyn std::error::Error>> {
        if Some(id) == self.active_tab {
            return Ok(());
        }
        let Some(idx) = self.tabs.iter().position(|t| t.record.id == id) else {
            return Ok(());
        };
        if self.tabs[idx].view.is_none() {
            // Discarded/unloaded: lazy recreation from preserved metadata.
            let url = self.tabs[idx].record.url.clone();
            self.create_tab_view(idx, &url)?;
        }
        self.tabs[idx].record.mark_active(now_s())?;
        if let Some(prev) = self
            .active_tab
            .and_then(|id| self.tabs.iter_mut().find(|t| t.record.id == id))
        {
            let _ = prev.record.transition_to(TabLifecycle::Background);
        }
        if self.split_tab == Some(id) {
            self.split_tab = self.active_tab;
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
            self.active_tab = None;
            let next = self
                .tabs
                .iter()
                .rfind(|t| t.record.space_id.0 == self.active_space)
                .map(|t| t.record.id);
            let result = if let Some(next) = next {
                self.switch_tab(next)
            } else {
                self.add_tab(None)
            };
            if let Err(err) = result {
                eprintln!("failed to open next tab: {err}");
            }
        }
        self.layout_all();
        self.sync_chrome();
        self.save_session_if_changed();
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
        if self.panel.is_some() {
            self.toggle_panel(None);
            return;
        }
        if self.uses_tabstrip() {
            self.toggle_layout();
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

    fn toggle_layout(&mut self) {
        self.panel = None;
        self.sidebar_mode = SidebarMode::Full;
        self.settings.layout = if self.uses_tabstrip() {
            "sidebar"
        } else {
            "tabstrip"
        }
        .to_string();
        save_settings(&self.settings);
        self.layout_all();
        self.sync_chrome();
    }

    fn set_sidebar_width(&mut self, width: i32) {
        self.sidebar_width = width.clamp(180, 460);
        self.layout_all();
    }

    fn switch_space(&mut self, space_id: u64) -> Result<(), Box<dyn std::error::Error>> {
        if space_id == self.active_space {
            return Ok(());
        }
        self.active_space = space_id;
        self.split_tab = None;
        self.close_peek();
        // Activate the most recent tab in this space, or open a fresh one.
        let target = self
            .tabs
            .iter()
            .filter(|t| t.record.space_id.0 == space_id)
            .max_by_key(|t| t.record.last_activity_s)
            .map(|t| t.record.id);
        match target {
            Some(id) => self.switch_tab(id)?,
            None => self.add_tab(None)?,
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
        if self.split_tab.take().is_some() {
            self.layout_all();
            self.sync_chrome();
            eprintln!("[ruzt] split: off");
            return Ok(());
        }
        let Some(orig) = self.active_tab else {
            return Ok(());
        };
        if let Err(e) = self.add_tab(None) {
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
                let _ = v.load_html(NEW_TAB_HTML);
            } else {
                v.load_url(&url)?;
            }
            self.peek_tab = Some(TabId(tab_id));
            self.layout_all();
            return Ok(());
        }
        let window = self.window.as_ref().expect("window before peek");
        let peek_builder = if url == NEW_TAB_URL {
            WebViewBuilder::new().with_html(NEW_TAB_HTML)
        } else {
            WebViewBuilder::new().with_url(&url)
        };
        #[cfg(target_os = "windows")]
        let peek_builder = extensions::apply_extension_config(peek_builder);
        let view = window.build_view(peek_builder, self.regions(window.content_size()).2)?;
        #[cfg(target_os = "windows")]
        if let Some(proxy) = &self.proxy {
            connect_windows_shortcuts(&view, proxy.clone());
        }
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
            .map(|t| session::SessionTab {
                id: t.record.id.0,
                url: t.record.url.clone(),
                title: t.record.title.clone(),
                pinned: t.record.pinned,
                space_id: t.record.space_id.0,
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
                if st.url == "ruzt://extensions" {
                    NEW_TAB_URL.to_string()
                } else {
                    st.url.clone()
                },
                now_s(),
            );
            rec.title = st.title.clone();
            rec.pinned = st.pinned;
            self.tabs.push(TabView {
                record: rec,
                view: None,
                icon: None,
                shown: Cell::new(false),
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
                match self.add_tab(Some(url)) {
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
        let Some(budget) = self.budget.as_ref() else {
            return;
        };
        let Some(active) = self.active_tab else {
            return;
        };
        // Records-only view for planning (handles live in TabView).
        let records: Vec<TabRecord> = self.tabs.iter().map(|t| t.record.clone()).collect();
        let plan = plan_eviction(
            &records,
            now_s(),
            active,
            self.split_tab.as_slice(),
            budget,
            false,
        );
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
        self.sync_chrome();
    }
}

fn browser_shortcut(key: &str, command: bool) -> Option<UserEvent> {
    match key {
        "F11" => return Some(UserEvent::WinFull),
        "Escape" => return Some(UserEvent::ClosePeek),
        _ => {}
    }
    if !command {
        return None;
    }
    Some(match key {
        "l" | "L" => UserEvent::FocusAddress,
        "t" | "T" => UserEvent::NewTab(None),
        "w" | "W" => UserEvent::CloseActiveTab,
        "b" | "B" => UserEvent::ToggleSidebar,
        "r" | "R" => UserEvent::Reload,
        "\\" => UserEvent::ToggleSplit,
        _ => match key.as_bytes() {
            [digit @ b'1'..=b'9'] => UserEvent::SwitchTabIndex((digit - b'1') as usize),
            _ => return None,
        },
    })
}

impl App {
    fn handle(&mut self, ev: UserEvent) {
        let app = self;
        match ev {
            UserEvent::Navigate(u) => {
                if let Some(v) = app.active_view() {
                    let _ = v.load_url(&normalize_with(&u, &app.settings.search_engine));
                    let _ = v.focus();
                }
            }
            UserEvent::Back => {
                if let Some(v) = app.active_view() {
                    let _ = v.go_back();
                }
            }
            UserEvent::Forward => {
                if let Some(v) = app.active_view() {
                    let _ = v.go_forward();
                }
            }
            UserEvent::Reload => {
                if let Some(v) = app.active_view() {
                    let _ = v.reload();
                }
            }
            UserEvent::NewTab(url) => {
                if let Err(err) = app.add_tab(url) {
                    eprintln!("failed to open tab: {err}");
                }
            }
            UserEvent::SwitchTab(id) => {
                let _ = app.switch_tab(TabId(id));
            }
            UserEvent::CloseTab(id) => app.close_tab(TabId(id)),
            UserEvent::NavigateMain { tab_id, url } => app.record_navigation(tab_id, url),
            UserEvent::WelcomeDone { tab_id, choice } => {
                let Some(tab) = app
                    .tabs
                    .iter_mut()
                    .find(|t| t.record.id.0 == tab_id && t.record.url == WELCOME_SENTINEL)
                else {
                    return;
                };
                if !matches!(choice.start.as_str(), "duckduckgo" | "google" | "bing")
                    || !matches!(choice.layout.as_str(), "sidebar" | "tabstrip")
                    || !matches!(choice.icons.as_str(), "site" | "letters")
                    || !matches!(choice.controls.as_str(), "macos" | "windows")
                {
                    return;
                }
                app.settings.start_page = choice.start;
                app.settings
                    .search_engine
                    .clone_from(&app.settings.start_page);
                app.settings.layout = choice.layout;
                app.settings.tab_icons = choice.icons;
                app.settings.controls = choice.controls;
                save_settings(&app.settings);
                let marker = welcome_marker_path();
                if let Err(err) = std::fs::write(&marker, &app.settings.start_page) {
                    eprintln!("failed to save setup completion: {err}");
                }
                let url = start_url_for(&app.settings.start_page);
                tab.record.title.clone_from(&url);
                tab.record.url = url;
                if let Some(view) = &tab.view {
                    let _ = view.load_url(&tab.record.url);
                }
                app.save_session_if_changed();
                app.layout_all();
                app.sync_chrome();
            }
            UserEvent::ResizeSidebar(w) => app.set_sidebar_width(w),
            UserEvent::PageTitle { tab_id, title } => {
                let title = title.trim();
                if !title.is_empty() {
                    if let Some(tab) = app.tabs.iter_mut().find(|t| t.record.id.0 == tab_id) {
                        tab.record.title = title.to_string();
                        app.sync_chrome();
                    }
                }
            }
            #[cfg(target_os = "linux")]
            UserEvent::LoadFailed { tab_id, tls, uri } => {
                if let Some(t) = app.tabs.iter_mut().find(|t| t.record.id.0 == tab_id) {
                    let url = if uri.is_empty() {
                        t.record.url.clone()
                    } else {
                        uri.clone()
                    };
                    if !(url.starts_with("https://") || url.starts_with("http://")) {
                        return;
                    }
                    if t.record.url != url || !t.record.title.ends_with(" — connection error") {
                        t.record.title = format!(
                            "{} — connection error",
                            url_host(&url).as_deref().unwrap_or("Page")
                        );
                        if url_host(&t.record.url) != url_host(&url) {
                            t.icon = None;
                        }
                        t.record.url = url;
                        if let Some(v) = &t.view {
                            let _ = v.load_html(&error_html_kind(&t.record.url, tls));
                        }
                        app.sync_chrome();
                    }
                }
            }
            UserEvent::ExtMessage { tab_id, body } => {
                app.handle_ext_message(tab_id, &body);
            }
            UserEvent::UpdateAvailable(tag) => {
                app.update_version = Some(tag);
                app.sync_chrome();
            }
            UserEvent::OpenUpdate => {
                if let Err(err) = app.add_tab(Some(UPDATE_PAGE.to_string())) {
                    eprintln!("failed to open the release page: {err}");
                }
            }
            UserEvent::Favicon { host, icon } => {
                app.favicon_pending.remove(&host);
                if app.favicon_cache.len() >= 128 {
                    app.favicon_cache.clear();
                }
                for tab in &mut app.tabs {
                    if url_host(&tab.record.url).as_deref() == Some(host.as_str()) {
                        tab.icon.clone_from(&icon);
                    }
                }
                app.favicon_cache.insert(host, icon);
                app.sync_chrome();
            }
            UserEvent::SuggestQuery(query) => {
                if let (Some(topbar), Some((token, q))) = (&app.topbar, query.split_once(':')) {
                    let Ok(token) = token.parse::<u64>() else {
                        return;
                    };
                    let rows = app.address_suggestions(q);
                    if let Ok(json) = serde_json::to_string(&rows) {
                        let _ = topbar.evaluate_script(&format!("renderSuggest({token}, {json})"));
                    }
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
                app.sync_chrome();
            }
            UserEvent::CloseActiveTab => {
                if let Some(id) = app.active_tab {
                    app.close_tab(id);
                }
            }
            UserEvent::SuggestRows(rows) => {
                let height = if rows == 0 {
                    0
                } else {
                    (4 + 28 * i32::from(rows)).min(96)
                };
                if app.suggest_height != height {
                    app.suggest_height = height;
                    app.layout_all();
                }
            }
            UserEvent::ChromeReady(toolbar) => {
                if toolbar {
                    app.topbar_ready = true;
                } else {
                    app.sidebar_ready = true;
                }
                app.sync_chrome();
                if toolbar && app.focus_address_pending {
                    app.focus_address();
                }
            }
            UserEvent::FocusAddress => app.focus_address(),
            #[cfg(target_os = "linux")]
            UserEvent::ViewportChanged => app.viewport_changed(),
            #[cfg(target_os = "linux")]
            UserEvent::WindowStateChanged => app.sync_chrome(),
            #[cfg(target_os = "linux")]
            UserEvent::MaintenanceTick => app.tick(),
            UserEvent::WinClose => unreachable!("handled by the event loop"),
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
            UserEvent::ResizeTabbar(h) => app.set_tabstrip_height(h),
            UserEvent::TabbarResizeDone => save_settings(&app.settings),
            UserEvent::ExtInstall(id) => {
                if !extensions::valid_ext_id(&id) {
                    app.ext_status =
                        "Use the 32-letter extension ID from the store URL.".to_string();
                    app.sync_chrome();
                } else if let Some(proxy) = app.proxy.clone() {
                    app.ext_status = "Installing extension…".to_string();
                    app.sync_chrome();
                    std::thread::spawn(move || {
                        let result = extensions::fetch_crx(&id)
                            .and_then(|bytes| extensions::install_crx_bytes(&bytes, &id))
                            .map(|(_count, name)| name);
                        let _ = proxy.send_event(UserEvent::ExtInstallDone { id, result });
                    });
                }
            }
            UserEvent::ExtInstallDone { id, result } => {
                app.ext_status = match result {
                    Ok(name) => {
                        app.extensions_list =
                            extensions::discover_extensions(&extensions::extensions_dir());
                        format!("Installed {name} ({id}). Open a new tab to use it.")
                    }
                    Err(err) => format!("Install failed: {err}"),
                };
                app.sync_chrome();
            }
            UserEvent::DragWindow => {
                if let Some(w) = &app.window {
                    w.drag_window();
                }
            }
            UserEvent::MakeDefault(tab_id) => {
                let Some(view) = app
                    .tabs
                    .iter()
                    .find(|t| t.record.id.0 == tab_id && t.record.url == WELCOME_SENTINEL)
                    .and_then(|t| t.view.as_ref())
                else {
                    return;
                };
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
                let _ = view.evaluate_script(&format!("setDefaultResult({ok})"));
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
            UserEvent::TaskToggle => app.toggle_panel(Some(Panel::Tasks)),
            UserEvent::ShowDownloads => app.toggle_panel(Some(Panel::Downloads)),
            UserEvent::ShowExtensions => {
                if app.panel != Some(Panel::Extensions) {
                    app.extensions_list =
                        extensions::discover_extensions(&extensions::extensions_dir());
                }
                app.toggle_panel(Some(Panel::Extensions));
            }
            UserEvent::ClosePanel => app.toggle_panel(None),
            UserEvent::ClosePeek => {
                if app.peek_view.is_some() {
                    app.close_peek();
                }
            }
            UserEvent::ToggleLayout => app.toggle_layout(),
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
                    label,
                    status: "downloading".to_string(),
                    detail,
                    kind: "http",
                });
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
                }
                app.sync_chrome();
            }
            UserEvent::TorrentAdd(magnet) => {
                let magnet = magnet.trim().to_string();
                if magnet.starts_with("magnet:") {
                    app.ensure_torrent_service();
                    let id = app.next_download_id;
                    app.next_download_id += 1;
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
    }
}

impl App {
    fn new(proxy: EventLoopProxy<UserEvent>) -> Self {
        adblock::init();
        let settings = load_settings();
        let check_proxy = proxy.clone();
        let app = Self {
            proxy: Some(proxy),
            settings,
            #[cfg(target_os = "linux")]
            theme_dark: system_prefers_dark(),
            sidebar_width: SIDEBAR_W,
            spaces: default_spaces(),
            active_space: 1,
            next_tab_id: 1,
            next_handle: 1,
            budget: Some(MemoryBudget::for_system(
                total_ram_mib(),
                PerformanceMode::Balanced,
            )),
            extensions_list: extensions::init_extensions(),
            ..Self::default()
        };
        // One release check per launch: GitHub only, no browsing data.
        if !cfg!(test) && update_check_enabled(&app.settings) {
            spawn_update_check(check_proxy);
        }
        app
    }

    fn viewport_changed(&mut self) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        let size = window.content_size();
        if size.width <= 1 || size.height <= 1 {
            return;
        }
        if self.topbar.is_none() {
            if let Err(err) = self.init_views() {
                fatal_exit(&format!("failed to open browser views: {err}"));
            }
        } else {
            self.layout_all();
        }
    }

    fn init_views(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let window = self.window.as_ref().expect("window before views");
        let (header, sidebar, _) = self.regions(window.content_size());
        let theme = if self.theme_dark { "dark" } else { "light" };
        let proxy = self.proxy.as_ref().expect("event loop proxy");
        // WebView2 disallows sharing a data folder between environments
        // with different extension settings. Keep trusted UI out of the
        // tab environment entirely.
        #[cfg(target_os = "windows")]
        let chrome_context = RefCell::new(wry::WebContext::new(Some(
            config_dir_path().join("chrome-webview"),
        )));
        let build = |template: &str, visible: bool, bounds| {
            let proxy = proxy.clone();
            let html = template
                .replace("__THEME__", theme)
                .replace("__CHROME_CSS__", CHROME_CSS)
                .replace("__CHROME_JS__", CHROME_JS);
            #[cfg(target_os = "windows")]
            let mut context = chrome_context.borrow_mut();
            #[cfg(target_os = "windows")]
            let builder = WebViewBuilder::new_with_web_context(&mut context);
            #[cfg(not(target_os = "windows"))]
            let builder = WebViewBuilder::new();
            window.build_view(
                builder
                    .with_visible(visible)
                    .with_incognito(true)
                    .with_background_color(if self.theme_dark {
                        (28, 28, 31, 255)
                    } else {
                        (247, 247, 248, 255)
                    })
                    .with_focused(false)
                    .with_html(html)
                    .with_navigation_handler(|url| url == "about:blank")
                    .with_ipc_handler(move |req: wry::http::Request<String>| {
                        if let Some(event) = chrome_ipc_event(req.body()) {
                            let _ = proxy.send_event(event);
                        }
                    }),
                bounds,
            )
        };
        let bar = build(TOPBAR_HTML, true, header)?;
        #[cfg(target_os = "linux")]
        window.capture_drag_press(&bar);
        #[cfg(target_os = "windows")]
        connect_windows_shortcuts(&bar, proxy.clone());
        self.topbar = Some(bar);
        self.sidebar = Some(build(
            SIDEBAR_HTML,
            sidebar.is_some(),
            sidebar.unwrap_or_else(|| view_rect(0, 0, 1, 1)),
        )?);
        self.sidebar_shown.set(sidebar.is_some());
        #[cfg(target_os = "windows")]
        if let Some(sidebar) = &self.sidebar {
            connect_windows_shortcuts(sidebar, proxy.clone());
        }

        if self.restore_session_data() {
            startup_log("session restored");
        } else if welcome_needed() {
            self.add_tab(Some(WELCOME_SENTINEL.to_string()))?;
        } else {
            self.add_tab(Some(home_url()))?;
        }
        self.layout_all();
        self.sync_chrome();
        self.focus_address_pending = self
            .active_tab
            .and_then(|id| self.tabs.iter().find(|t| t.record.id == id))
            .is_some_and(|t| t.record.url != WELCOME_SENTINEL);
        startup_log("views ready");
        Ok(())
    }

    fn tick(&mut self) {
        #[cfg(target_os = "linux")]
        if self
            .last_theme_check
            .is_none_or(|t| t.elapsed().as_secs() >= 10)
        {
            self.last_theme_check = Some(Instant::now());
            let dark = system_prefers_dark();
            if dark != self.theme_dark {
                self.theme_dark = dark;
                apply_gtk_dark_preference(dark);
                self.sync_chrome();
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            if self
                .last_eviction_check
                .is_some_and(|t| t.elapsed().as_secs() < 5)
            {
                return;
            }
            self.last_eviction_check = Some(Instant::now());
        }
        if self.active_tab.is_some() {
            self.memory_pass();
        }
    }
}

#[cfg(not(target_os = "linux"))]
impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let size = event_loop
            .primary_monitor()
            .or_else(|| event_loop.available_monitors().next())
            .map(|monitor| initial_window_size(monitor.size().to_logical(monitor.scale_factor())))
            .unwrap_or(DEFAULT_WINDOW);
        let attrs = WindowAttributes::default()
            .with_title("Ruzt Browser")
            .with_inner_size(size)
            .with_min_inner_size(MIN_WINDOW)
            .with_window_icon(window_icon());
        #[cfg(target_os = "windows")]
        let attrs = {
            use winit::platform::windows::WindowAttributesExtWindows;
            attrs.with_decorations(false).with_undecorated_shadow(true)
        };
        #[cfg(target_os = "macos")]
        let attrs = {
            use winit::platform::macos::WindowAttributesExtMacOS;
            attrs
                .with_title_hidden(true)
                .with_titlebar_transparent(true)
                .with_titlebar_buttons_hidden(true)
                .with_fullsize_content_view(true)
        };
        let window = event_loop
            .create_window(attrs)
            .unwrap_or_else(|err| fatal_exit(&format!("failed to create window: {err}")));
        self.theme_dark = window.theme() == Some(winit::window::Theme::Dark);
        self.window = Some(PlatformWindow::new(window));
        self.viewport_changed();
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        if matches!(event, UserEvent::WinClose) {
            self.save_session_if_changed();
            event_loop.exit();
        } else {
            self.handle(event);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => self.user_event(event_loop, UserEvent::WinClose),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.viewport_changed();
                self.sync_chrome();
            }
            #[cfg(target_os = "windows")]
            WindowEvent::CursorMoved { position, .. } => {
                self.resize_direction = self
                    .window
                    .as_ref()
                    .and_then(|w| w.resize_direction(position));
            }
            #[cfg(target_os = "windows")]
            WindowEvent::CursorLeft { .. } => self.resize_direction = None,
            #[cfg(target_os = "windows")]
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: winit::event::MouseButton::Left,
                ..
            } => {
                if let (Some(window), Some(direction)) = (&self.window, self.resize_direction) {
                    window.begin_resize(direction);
                }
            }
            WindowEvent::ThemeChanged(theme) => {
                self.theme_dark = theme == winit::window::Theme::Dark;
                self.sync_chrome();
            }
            #[cfg(target_os = "macos")]
            WindowEvent::Focused(false) => self.modifiers = ModifiersState::empty(),
            #[cfg(target_os = "macos")]
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            #[cfg(target_os = "macos")]
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed && !event.repeat =>
            {
                let key = match &event.logical_key {
                    Key::Named(NamedKey::F11) => "F11",
                    Key::Named(NamedKey::Escape) => "Escape",
                    Key::Character(key) => key.as_str(),
                    _ => return,
                };
                let command = self.modifiers.super_key()
                    && !self.modifiers.alt_key()
                    && !self.modifiers.shift_key();
                if let Some(event) = browser_shortcut(key, command) {
                    self.handle(event);
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.tick();
        event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(
            Instant::now() + std::time::Duration::from_secs(5),
        ));
    }
}

#[cfg(target_os = "windows")]
fn connect_windows_load_diagnostics(view: &WebView) {
    use webview2_com::{Microsoft::Web::WebView2::Win32::*, NavigationCompletedEventHandler};
    use windows::core::BOOL;
    use wry::WebViewExtWindows;

    let handler = NavigationCompletedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else {
            return Ok(());
        };
        let mut success = BOOL::default();
        let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
        unsafe {
            args.IsSuccess(&mut success)?;
            if !success.as_bool() {
                args.WebErrorStatus(&mut status)?;
                if status != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED {
                    eprintln!("[ruzt] WebView2 navigation failed: {status:?}");
                }
            }
        }
        Ok(())
    }));
    let mut token = 0;
    if let Err(err) = unsafe { view.webview().add_NavigationCompleted(&handler, &mut token) } {
        eprintln!("[ruzt] WebView2 navigation diagnostics unavailable: {err}");
    }
}

#[cfg(target_os = "windows")]
fn connect_windows_shortcuts(view: &WebView, proxy: EventLoopProxy<UserEvent>) {
    use webview2_com::{AcceleratorKeyPressedEventHandler, Microsoft::Web::WebView2::Win32::*};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, VK_CONTROL, VK_ESCAPE, VK_F11, VK_MENU, VK_OEM_5, VK_SHIFT,
    };
    use wry::WebViewExtWindows;

    let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else {
            return Ok(());
        };
        let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
        let mut key = 0;
        // WebView2 supplies the keystroke and expects synchronous cancellation.
        unsafe {
            args.KeyEventKind(&mut kind)?;
            args.VirtualKey(&mut key)?;
        }
        if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN {
            return Ok(());
        }
        let mut buffer = [0; 4];
        let key = match key {
            key if key == u32::from(VK_F11.0) => "F11",
            key if key == u32::from(VK_ESCAPE.0) => "Escape",
            key if key == u32::from(VK_OEM_5.0) => "\\",
            key @ (48..=57 | 65..=90) => (key as u8 as char).encode_utf8(&mut buffer),
            _ => return Ok(()),
        };
        let down = |key: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY| unsafe {
            GetKeyState(i32::from(key.0)) < 0
        };
        let Some(event) =
            browser_shortcut(key, down(VK_CONTROL) && !down(VK_SHIFT) && !down(VK_MENU))
        else {
            return Ok(());
        };
        let mut status = COREWEBVIEW2_PHYSICAL_KEY_STATUS::default();
        unsafe {
            args.PhysicalKeyStatus(&mut status)?;
            if key != "Escape" {
                args.SetHandled(true)?;
            }
        }
        if !status.WasKeyDown.as_bool() {
            let _ = proxy.send_event(event);
        }
        Ok(())
    }));
    let mut token = 0;
    if let Err(err) = unsafe {
        view.controller()
            .add_AcceleratorKeyPressed(&handler, &mut token)
    } {
        eprintln!("WebView2 keyboard shortcuts unavailable: {err}");
    }
}

#[cfg(target_os = "linux")]
fn connect_linux_shortcuts(window: &gtk::ApplicationWindow, proxy: EventLoopProxy<UserEvent>) {
    use gtk::{
        gdk::{keys::constants, ModifierType},
        glib::Propagation,
        prelude::*,
    };

    let held = std::rc::Rc::new(RefCell::new(std::collections::HashSet::new()));
    let pressed = held.clone();
    window.connect_key_press_event(move |_, event| {
        let mut buffer = [0; 4];
        let key = match event.keyval() {
            constants::F11 => "F11",
            constants::Escape => "Escape",
            value => match value.to_unicode() {
                Some(c) => c.encode_utf8(&mut buffer),
                None => return Propagation::Proceed,
            },
        };
        let state = event.state();
        let command = state.contains(ModifierType::CONTROL_MASK)
            && !state.intersects(
                ModifierType::MOD1_MASK | ModifierType::MOD5_MASK | ModifierType::SHIFT_MASK,
            );
        let Some(action) = browser_shortcut(key, command) else {
            return Propagation::Proceed;
        };
        if key == "Escape" {
            let _ = proxy.send_event(action);
            return Propagation::Proceed;
        }
        if pressed.borrow_mut().insert(event.hardware_keycode()) {
            let _ = proxy.send_event(action);
        }
        Propagation::Stop
    });
    let released = held.clone();
    window.connect_key_release_event(move |_, event| {
        released.borrow_mut().remove(&event.hardware_keycode());
        Propagation::Proceed
    });
    window.connect_focus_out_event(move |_, _| {
        held.borrow_mut().clear();
        Propagation::Proceed
    });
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
            "--timeout",
            "2",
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

/// One GTK window; GTK chooses X11 or Wayland.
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
    use gtk::prelude::*;
    use tao::platform::unix::WindowExtUnix;

    let proxy = event_loop.create_proxy();
    let mut app = App::new(proxy.clone());
    apply_gtk_dark_preference(app.theme_dark);
    let size = gtk::gdk::Display::default()
        .and_then(|display| display.primary_monitor().or_else(|| display.monitor(0)))
        .map(|monitor| {
            let work = monitor.workarea();
            initial_window_size(LogicalSize::new(work.width(), work.height()))
        })
        .unwrap_or(DEFAULT_WINDOW);
    let win = WindowBuilder::new()
        .with_title("Ruzt Browser")
        .with_inner_size(size)
        .with_min_inner_size(MIN_WINDOW)
        .with_visible(false)
        .with_window_icon(window_icon())
        .build(&event_loop)
        .unwrap_or_else(|err| fatal_exit(&format!("failed to create window: {err}")));
    let gtk_window = win.gtk_window();
    // GTK themes give titlebars a minimum height even when empty. Keep
    // the CSD resize frame, but do not show a second row above our toolbar.
    let titlebar = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    titlebar.set_no_show_all(true);
    gtk_window.set_titlebar(Some(&titlebar));
    let layout = gtk::Layout::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    let vbox = win
        .default_vbox()
        .unwrap_or_else(|| fatal_exit("GTK window has no content box"));
    vbox.pack_start(&layout, true, true, 0);
    let viewport_proxy = proxy.clone();
    let last_size = Cell::new((0, 0));
    layout.connect_size_allocate(move |_, allocation| {
        let size = (allocation.width(), allocation.height());
        if last_size.replace(size) != size {
            let _ = viewport_proxy.send_event(UserEvent::ViewportChanged);
        }
    });
    let window_proxy = proxy.clone();
    gtk_window.connect_window_state_event(move |_, _| {
        let _ = window_proxy.send_event(UserEvent::WindowStateChanged);
        gtk::glib::Propagation::Proceed
    });
    let maintenance_proxy = proxy.clone();
    // Tao's blocking GTK iteration needs a GLib source to wake it when idle.
    gtk::glib::timeout_add_local(std::time::Duration::from_secs(5), move || {
        let _ = maintenance_proxy.send_event(UserEvent::MaintenanceTick);
        gtk::glib::ControlFlow::Continue
    });
    connect_linux_shortcuts(gtk_window, proxy);
    gtk_window.show_all();
    app.window = Some(PlatformWindow::new(win, layout));
    event_loop.run(move |event, _, control_flow| match event {
        Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        }
        | Event::UserEvent(UserEvent::WinClose) => {
            app.save_session_if_changed();
            *control_flow = ControlFlow::Exit;
        }
        Event::UserEvent(ev) => app.handle(ev),
        Event::MainEventsCleared => *control_flow = ControlFlow::Wait,
        _ => {}
    })
}

#[cfg(not(target_os = "linux"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = winit::event_loop::EventLoop::<UserEvent>::with_user_event().build()?;
    let mut app = App::new(event_loop.create_proxy());
    event_loop.run_app(&mut app)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chrome_keeps_the_page_inside_a_shrinking_window() {
        let mut app = App {
            sidebar_width: 460,
            ..App::default()
        };
        let coords = |rect: Rect| {
            let pos = rect.position.to_logical::<i32>(1.0);
            let size = rect.size.to_logical::<i32>(1.0);
            (pos.x, pos.y, size.width, size.height)
        };
        let (header, sidebar, page) = app.regions(LogicalSize::new(480, 320));
        assert_eq!(coords(header), (0, 0, 480, 44));
        assert_eq!(coords(sidebar.unwrap()), (0, 44, 180, 276));
        assert_eq!(coords(page), (180, 44, 300, 276));
        app.sidebar_mode = SidebarMode::Icons;
        assert_eq!(
            coords(app.regions(LogicalSize::new(480, 320)).2),
            (52, 44, 428, 276)
        );
        app.sidebar_mode = SidebarMode::Hidden;
        assert!(app.regions(LogicalSize::new(480, 320)).1.is_none());
        app.settings.layout = "tabstrip".to_string();
        app.settings.tabstrip_h = 84.0;
        app.suggest_height = 96;
        let (_, sidebar, page) = app.regions(LogicalSize::new(480, 320));
        assert!(sidebar.is_none());
        assert_eq!(coords(page), (0, 224, 480, 96));
        app.panel = Some(Panel::Extensions);
        assert_eq!(
            coords(app.regions(LogicalSize::new(480, 320)).1.unwrap()),
            (0, 224, 180, 96)
        );
    }

    #[test]
    fn update_pill_maps_to_the_release_page() {
        assert!(matches!(
            chrome_ipc_event("update"),
            Some(UserEvent::OpenUpdate)
        ));
        assert!(UPDATE_PAGE.starts_with("https://github.com/Zwart04/ruzt-browser/releases"));
    }

    #[test]
    fn partial_settings_can_disable_update_checks() {
        let settings: Settings = serde_json::from_str(r#"{"update_check":false}"#).unwrap();
        assert!(!settings.update_check);
        assert_eq!(settings.search_engine, "duckduckgo");
        let legacy: Settings = serde_json::from_str(r#"{"search_engine":"google"}"#).unwrap();
        assert_eq!(legacy.search_engine, "google");
        assert!(legacy.update_check);
    }

    #[test]
    fn release_check_compares_versions() {
        assert_eq!(version_tuple("v0.1.7"), Some((0, 1, 7)));
        assert_eq!(version_tuple("0.2"), Some((0, 2, 0)));
        assert_eq!(version_tuple("v0.1.7-rc.1+22"), Some((0, 1, 7)));
        assert_eq!(version_tuple("nightly"), None);
        assert_eq!(version_tuple("1.2.3.4"), None);
        assert!(newer_release("0.1.6", "v0.1.7"));
        assert!(!newer_release("0.1.7", "v0.1.7"));
        assert!(!newer_release("0.1.7", "v0.1.7-rc.2"));
        assert!(!newer_release("0.2.0", "garbage"));
    }

    #[test]
    fn error_page_escapes_hostile_url() {
        let html = error_html_kind("https://exa<mple.test/\"><script>alert(1)</script>", true);
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(html.contains("&quot;"));
    }

    #[test]
    fn error_page_offers_http_only_for_https() {
        let secure = error_html_kind("https://example.com/path", true);
        assert!(secure.contains("href=\"http://example.com/path\""));
        let plain = error_html_kind("http://example.com/", true);
        assert!(!plain.contains("id=\"http\""));
    }

    #[test]
    fn error_page_host_has_no_scheme() {
        let html = error_html_kind("https://example.com/a/b", true);
        assert!(html.contains("<code>example.com</code>"));
    }
}
