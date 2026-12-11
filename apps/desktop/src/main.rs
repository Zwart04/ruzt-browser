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
use winit::application::ApplicationHandler;
use winit::event::{KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::{Window, WindowAttributes, WindowId};
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{Rect, WebView, WebViewBuilder};

mod adblock;
mod extensions;
mod security;
mod session;
mod torrent;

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
    NavigateMain(String), // main view reports its current URL (address bar sync)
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
    RetryTab { tab_id: u64, url: String },
    PageTitle { tab_id: u64, title: String },
    Wakeup,
    WinClose,
    WinMin,
    WinMax,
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
    window: Option<Window>,
    chrome: Option<WebView>, // sidebar view (kept name from Phase-1 chrome)
    topbar: Option<WebView>,
    settings: Settings,
    layout_strip: bool,
    theme_dark: bool,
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
}

/// Move a background tab's view offscreen instead of hiding it.
/// `set_visible(false)` destroys the GTK/GLX surface, which raced winit's
/// X11 input-focus handling into a GLXBadWindow panic on this host.
/// A 1x1 view far offscreen keeps the surface alive (cheap) until the
/// memory manager discards the renderer entirely.
fn hide_view_offscreen(v: &WebView) {
    let _ = v.set_bounds(Rect {
        position: LogicalPosition::new(-10000.0, -10000.0).into(),
        size: LogicalSize::new(1.0, 1.0).into(),
    });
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

/// Turn user input into a URL the way Search/Safari do: schemeful strings
/// pass through, hostnames get https://, everything else is a search.
fn normalize(input: &str) -> String {
    let t = input.trim();
    if t.is_empty() {
        return home_url();
    }
    if t.contains("://") {
        return t.to_string();
    }
    let looks_like_host = !t.contains(' ') && t.contains('.') && !t.starts_with('.');
    if looks_like_host {
        format!("https://{t}")
    } else {
        let q = urlencoding(t);
        format!("https://duckduckgo.com/?q={q}")
    }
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
/// Internal sentinel URL for the first-run welcome tab (never navigated to).
const WELCOME_SENTINEL: &str = "ruzt://welcome";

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
    let path = config_dir_path().join("ruzst.log");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let line = format!("{} {msg}\n", now_s());
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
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

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct Settings {
    start_page: String,
    layout: String,
    tab_icons: String,
    controls: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            start_page: "duckduckgo".to_string(),
            layout: "sidebar".to_string(),
            tab_icons: "letters".to_string(),
            controls: "native".to_string(),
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
/// Linux: gsettings color-scheme/gtk-theme. macOS: AppleInterfaceStyle.
/// Windows: AppsUseLightTheme registry value. Falls back to light.
fn system_prefers_dark() -> bool {
    #[cfg(target_os = "linux")]
    {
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

/// Local error page shown when the engine reports a TLS/ load failure.
/// Certificate validation is NEVER disabled; this page only explains
/// the failure and offers an explicit user retry (or insecure HTTP).
fn error_html_for(url: &str) -> String {
    let host = url
        .split("://")
        .nth(1)
        .map(|rest| rest.split('/').next().unwrap_or(rest))
        .unwrap_or(url);
    ERROR_HTML.replace("__HOST__", host).replace("__URL__", url)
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
    } else if body == "drag_window" {
        Some(UserEvent::DragWindow)
    } else if body == "split" {
        Some(UserEvent::ToggleSplit)
    } else if body == "task" {
        Some(UserEvent::TaskToggle)
    } else if let Some(id) = body.strip_prefix("peek:").and_then(|s| s.parse::<u64>().ok()) {
        Some(UserEvent::PeekTab(id))
    } else if let Some(id) = body.strip_prefix("mute:").and_then(|s| s.parse::<u64>().ok()) {
        Some(UserEvent::ToggleMute(id))
    } else if let Some(id) = body.strip_prefix("discard:").and_then(|s| s.parse::<u64>().ok()) {
        Some(UserEvent::DiscardTab(id))
    } else if body == "show_downloads" {
        Some(UserEvent::ShowDownloads)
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
    } else if let Some(w) = body.strip_prefix("resize:").and_then(|s| s.parse::<f64>().ok()) {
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
        if self.layout_strip { 92.0 } else { TOPBAR_H }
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
        let size = window.inner_size().to_logical::<f64>(window.scale_factor());
        if let Some(sidebar) = &self.chrome {
            let _ = sidebar.set_bounds(self.sidebar_bounds(size.width, size.height));
        }
        if let Some(topbar) = &self.topbar {
            let _ = topbar.set_bounds(self.topbar_bounds(size.width, size.height));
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
                if Some(t.record.id) == self.active_tab {
                    let _ = v.set_bounds(Rect {
                        position: LogicalPosition::new(cx, cy).into(),
                        size: LogicalSize::new(left_w, ch).into(),
                    });
                } else if split_active && Some(t.record.id) == self.split_tab {
                    let _ = v.set_bounds(Rect {
                        position: LogicalPosition::new(cx + left_w, cy).into(),
                        size: LogicalSize::new((cw - left_w).max(1.0), ch).into(),
                    });
                }
            }
        }
        if let Some(peek) = &self.peek_view {
            let pw = cw * 0.62;
            let ph = ch * 0.72;
            let px = cx + (cw - pw) / 2.0;
            let py = cy + (ch - ph) / 2.0;
            let _ = peek.set_bounds(Rect {
                position: LogicalPosition::new(px, py).into(),
                size: LogicalSize::new(pw.max(1.0), ph.max(1.0)).into(),
            });
        }
    }

    fn tab_json(&self, t: &TabView) -> String {
        let on = Some(t.record.id) == self.active_tab;
        format!(
            "{{\"id\":{},\"url\":{},\"title\":{},\"on\":{},\"muted\":{},\"state\":{},\"live\":{},\"est\":{}}}",
            t.record.id.0,
            js_str(&t.record.url),
            js_str(&t.record.title),
            on,
            t.record.muted,
            js_str(&format!("{:?}", t.record.state)),
            t.view.is_some(),
            t.record.estimated_renderer_mib.map(|v| v.to_string()).unwrap_or_else(|| "null".to_string())
        )
    }

    fn sync_chrome(&self) {
        // Throttle: skip rebuilds when nothing rendered has changed
        // (navigation fires many times per page load).
        {
            let mut sig = String::new();
            sig.push_str(&format!("{:?}|{:?}|{}|", self.sidebar_mode, self.active_tab, self.active_space));
            for t in &self.tabs {
                sig.push_str(&format!("{}:{}:{}:{}:{}:{}:{:?};", t.record.id.0, t.record.url, t.record.title, t.record.pinned, t.record.space_id.0, t.record.muted, t.record.state));
            }
            for d in &self.downloads {
                sig.push_str(&format!("D{}:{}:{};", d.id, d.label, d.status));
            }
            sig.push_str(&format!("|ext{}|strip={}|dark={}|icons={}|ctl={}",
                self.extensions_list.len(), self.layout_strip, self.theme_dark,
                self.settings.tab_icons, self.settings.controls));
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
                if blocked > 0 { format!("ads blocked {blocked}") } else { "no extensions".to_string() }
            } else if blocked > 0 {
                format!("ext {} · ads blocked {}", self.extensions_list.len(), blocked)
            } else {
                format!("ext {}", self.extensions_list.len())
            };
            let _ = sidebar.evaluate_script(&format!("setExtInfo({})", js_str(&extinfo)));
            let mode_js = if self.sidebar_mode == SidebarMode::Icons { "icons" } else { "full" };
            let _ = sidebar.evaluate_script(&format!("setMode('{mode_js}')"));
            let theme_js = if self.theme_dark { "dark" } else { "light" };
            let _ = sidebar.evaluate_script(&format!("setTheme('{theme_js}')"));
            let _ = sidebar.evaluate_script(&format!("setIconStyle('{}')", self.settings.tab_icons));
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
            let _ = topbar.evaluate_script(&format!("setWinControls('{}')", self.settings.controls));
            let _ = topbar.evaluate_script(&format!("setStrip({})", self.layout_strip));
            if self.layout_strip {
                let strip_tabs: Vec<String> = self
                    .tabs
                    .iter()
                    .filter(|t| t.record.space_id.0 == self.active_space)
                    .map(|t| self.tab_json(t))
                    .collect();
                let _ = topbar.evaluate_script(&format!(
                    "renderTabsTop([{}])",
                    strip_tabs.join(",")
                ));
            }
            let _ = topbar.evaluate_script(&format!("setExt({})", self.extensions_list.len()));
            if let Some(active) = self
                .active_tab
                .and_then(|id| self.tabs.iter().find(|t| t.record.id == id))
            {
                let _ =
                    topbar.evaluate_script(&format!("setAddress({})", js_str(&active.record.url)));
            }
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
            .with_navigation_handler({
                let proxy = proxy.clone();
                move |u: String| {
                    let _ = proxy.send_event(UserEvent::NavigateMain(u));
                    true
                }
            })
            .with_document_title_changed_handler({
                let proxy = proxy.clone();
                move |title: String| {
                    let _ = proxy.send_event(UserEvent::PageTitle { tab_id, title });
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
        // First-run welcome tab is a bundled page, not a network URL.
        if url == WELCOME_SENTINEL {
            builder = builder.with_html(WELCOME_HTML);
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
                        adblock::BLOCKED_COUNT.fetch_add(count, std::sync::atomic::Ordering::Relaxed);
                    }
                } else if let Some(url) = body.strip_prefix("retry:") {
                    let _ = ipc_proxy.send_event(UserEvent::RetryTab {
                        tab_id,
                        url: url.to_string(),
                    });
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
            for (ext_name, src) in extensions::content_scripts_for(url, &self.extensions_list) {
                let wrapped = format!(
                    "/* ruzt-ext: {ext_name} */\n(function(){{try{{\n{src}\n}}catch(e){{console.error('[ruzt-ext {ext_name}]',e)}}}})();"
                );
                builder = builder.with_initialization_script(wrapped);
            }
        }
        let view = extensions::apply_extension_config(builder).build_as_child(&window)?;
        // Built-in adblock application (per-platform engine hooks).
        #[cfg(target_os = "linux")]
        adblock::apply_linux();
        #[cfg(target_os = "windows")]
        adblock::apply_windows(&view);
        let handle = RendererHandle(self.next_handle);
        self.next_handle += 1;
        let tab = &mut self.tabs[idx];
        tab.record.attach_renderer(handle, now_s())?;
        tab.view = Some(view);
        Ok(())
    }

    fn add_tab(&mut self, url: Option<String>) -> Result<(), Box<dyn std::error::Error>> {
        // Background the current tab (metadata stays; renderer stays alive
        // until the memory manager reclaims it).
        if let Some(active) = self.active_tab {
            if let Some(t) = self.tabs.iter_mut().find(|t| t.record.id == active) {
                let _ = t.record.transition_to(TabLifecycle::Background);
                if let Some(v) = &t.view {
                    hide_view_offscreen(v);
                }
            }
        }
        let id = TabId(self.next_tab_id);
        self.next_tab_id += 1;
        let start = url.as_deref().map(normalize).unwrap_or_else(home_url);
        self.tabs.push(TabView {
            record: TabRecord::new_saved(
                id,
                ProfileId(1),
                SpaceId(self.active_space),
                start.clone(),
                now_s(),
            ),
            view: None,
        });
        let idx = self.tabs.len() - 1;
        self.create_tab_view(idx, &start)?;
        self.tabs[idx].record.mark_active(now_s())?;
        self.tabs[idx].record.title = start.clone();
        if let Some(v) = self.tabs[idx].view.as_ref() {
            let _ = v.set_visible(true);
        }
        self.active_tab = Some(id);
        self.sync_chrome();
        self.save_session_if_changed();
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
                        hide_view_offscreen(v);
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
            self.active_tab = self.tabs.last().map(|t| t.record.id);
            if let Some(new_active) = self.active_tab {
                let _ = self.switch_tab(new_active);
                self.save_session_if_changed();
                return;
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
        if let Some(st) = self.split_tab.take() {
            if let Some(t) = self.tabs.iter().find(|t| t.record.id == st) {
                if let Some(v) = &t.view {
                    hide_view_offscreen(v);
                }
            }
            self.layout_all();
            self.sync_chrome();
            return Ok(());
        }
        let Some(orig) = self.active_tab else { return Ok(()) };
        self.add_tab(None)?;
        let new_id = self.active_tab.expect("new split tab active");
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
            v.load_url(&url)?;
            self.peek_tab = Some(TabId(tab_id));
            self.layout_all();
            return Ok(());
        }
        let window = self.window.as_ref().expect("window before peek");
        let view = WebViewBuilder::new()
            .with_url(&url)
            .build_as_child(window)?;
        self.peek_view = Some(view);
        self.peek_tab = Some(TabId(tab_id));
        self.layout_all();
        Ok(())
    }

    fn toggle_mute(&mut self, tab_id: u64) {
        let (muted, view_js) = {
            let Some(t) = self.tabs.iter_mut().find(|t| t.record.id.0 == tab_id) else { return };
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
        let Ok(text) = serde_json::to_string(&data) else { return };
        if text != self.last_session_json && session::save(&data).is_ok() {
            self.last_session_json = text;
        }
    }

    /// Restore tabs from the session file (lazy: only the active tab gets
    /// a renderer now). Returns true when a session was restored.
    fn restore_session_data(&mut self) -> bool {
        let Some(data) = session::load() else { return false };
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
            self.tabs.push(TabView { record: rec, view: None });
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
                    eprintln!("[ruzt] session restored: {} tabs ({} live)", self.tabs.len(), 1);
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
    relayouts: u32,
}

impl AppWithProxy {
    fn handle(&mut self, ev: UserEvent) {
        let app = &mut self.app;
        match ev {
            UserEvent::Navigate(u) => {
                if let Some(v) = app.active_view() {
                    let _ = v.load_url(&normalize(&u));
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
                let _ = app.add_tab(url);
            }
            UserEvent::SwitchTab(id) => {
                let _ = app.switch_tab(TabId(id));
            }
            UserEvent::CloseTab(id) => app.close_tab(TabId(id)),
            UserEvent::NavigateMain(url) => {
                let is_web = url.starts_with("http://") || url.starts_with("https://");
                if let (Some(id), Some(t)) = (
                    app.active_tab,
                    app.tabs
                        .iter_mut()
                        .find(|t| Some(t.record.id) == app.active_tab),
                ) {
                    let _ = id;
                    t.record.url = url.clone();
                    if t.record.title.is_empty() || t.record.title.starts_with("http") {
                        t.record.title = url.clone();
                    }
                }
                let _ = is_web; // title/TLS detection now via native handler
                app.sync_chrome();
            }
            UserEvent::WelcomeDone(payload) => {
                // Payload is wizard JSON {"start":..,"layout":..,"icons":..,"controls":..}
                // (legacy plain start-page keys still accepted).
                let parsed: Option<serde_json::Value> = serde_json::from_str(&payload).ok();
                let get = |k: &str| parsed.as_ref().and_then(|v| v.get(k)).and_then(|x| x.as_str()).map(|x| x.to_string());
                let start_key = get("start").unwrap_or_else(|| payload.clone());
                let layout = get("layout").unwrap_or_else(|| "sidebar".to_string());
                let icons = get("icons").unwrap_or_else(|| "letters".to_string());
                let controls = get("controls").unwrap_or_else(|| "native".to_string());
                app.settings = Settings {
                    start_page: start_key.clone(),
                    layout: layout.clone(),
                    tab_icons: icons,
                    controls,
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
                eprintln!("[ruzt] welcome done: start={start_url} layout={layout} marker={}", marker.display());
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
                    app.sync_chrome();
                }
            }
            UserEvent::ExtMessage { tab_id, body } => {
                app.handle_ext_message(tab_id, &body);
            }
            UserEvent::Wakeup => {}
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
            UserEvent::DragWindow => {
                #[cfg(not(target_os = "macos"))]
                if let Some(w) = &app.window {
                    let _ = w.drag_window();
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
                if let Some(sidebar) = &app.chrome {
                    let _ = sidebar.evaluate_script(
                        "var e=document.getElementById('extinfo'); if(e){e.scrollIntoView({block:'nearest'}); e.style.fontWeight='700'; setTimeout(function(){e.style.fontWeight='';},900);}",
                    );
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
    }
}

impl AppWithProxy {
    /// Create sidebar/topbar/tab webviews. Called on the first Resized
    /// event (window mapped): creating GtkSocket plugs before the X11
    /// window is mapped leaves them at 200x200 black boxes.
    fn init_views(&mut self) {
        let Some(window) = self.app.window.as_ref() else {
            return;
        };
        let size = window.inner_size().to_logical::<f64>(window.scale_factor());
        let proxy = self.proxy.clone().expect("proxy created in main()");
        self.app.proxy = Some(proxy.clone());
        // Sidebar view (Arc-style, left, full height).
        let sidebar_proxy = proxy.clone();
        let sidebar = WebViewBuilder::new()
            .with_bounds(Rect {
                position: LogicalPosition::new(0.0, 0.0).into(),
                size: LogicalSize::new(SIDEBAR_W, size.height).into(),
            })
            .with_html(SIDEBAR_HTML)
            .with_ipc_handler(move |req: wry::http::Request<String>| {
                if let Some(ev) = chrome_ipc_event(req.body()) {
                    let _ = sidebar_proxy.send_event(ev);
                }
            })
            .build_as_child(&window);
        match sidebar {
            Ok(c) => self.app.chrome = Some(c),
            Err(e) => eprintln!("failed to create sidebar view: {e}"),
        }

        // Topbar view (address pill over the content column).
        let topbar_proxy = proxy.clone();
        let topbar = WebViewBuilder::new()
            .with_bounds(Rect {
                position: LogicalPosition::new(SIDEBAR_W, 0.0).into(),
                size: LogicalSize::new((size.width - SIDEBAR_W).max(1.0), TOPBAR_H).into(),
            })
            .with_html(TOPBAR_HTML)
            .with_ipc_handler(move |req: wry::http::Request<String>| {
                if let Some(ev) = chrome_ipc_event(req.body()) {
                    let _ = topbar_proxy.send_event(ev);
                }
            })
            .build_as_child(&window);
        match topbar {
            Ok(c) => self.app.topbar = Some(c),
            Err(e) => eprintln!("failed to create topbar view: {e}"),
        }

        if self.app.restore_session_data() {
            startup_log("session restored");
        } else if welcome_needed() {
            eprintln!("[ruzt] first run: opening welcome setup tab");
            if let Err(e) = self.app.add_tab(Some(WELCOME_SENTINEL.to_string())) {
                eprintln!("failed to create welcome tab: {e}");
            }
        } else if let Err(e) = self.app.add_tab(None) {
            eprintln!("failed to create first tab: {e}");
        }
        self.app.layout_all();
        self.app.sync_chrome();
        startup_log("views ready");
    }
}

impl ApplicationHandler<UserEvent> for AppWithProxy {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        // Proxy was created before run_app() in main() (winit's
        // ActiveEventLoop has no create_proxy in 0.30).
        let proxy = self.proxy.clone().expect("proxy created in main()");
        self.app.proxy = Some(proxy.clone());
        // Safety net: if no Resized event arrives promptly, initialize
        // views anyway (see about_to_wait) so the window is never empty.
        self.ready_deadline = Some(Instant::now() + std::time::Duration::from_millis(700));
        // Wake the loop at the deadline even if no native event arrives
        // (about_to_wait alone never runs while the loop is asleep).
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
        #[cfg(target_os = "linux")]
        {
            use raw_window_handle::HasWindowHandle;
            match window.window_handle() {
                Ok(h) => eprintln!("[ruzt] native window handle: {:?}", h.as_raw()),
                Err(e) => eprintln!("[ruzt] window_handle() error: {e:?}"),
            }
        }

        self.app.window = Some(window);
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
            WindowEvent::Focused(true) => {
                self.app.layout_all();
                if !self.views_ready {
                    self.views_ready = true;
                    self.init_views();
                }
            }
            WindowEvent::Resized(_) => {
                self.app.layout_all();
                if !self.views_ready {
                    self.views_ready = true;
                    self.init_views();
                }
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
            } => {
                use winit::event::ElementState;
                if state != ElementState::Pressed {
                    return;
                }
                if code == KeyCode::Escape {
                    self.app.close_peek();
                    return;
                }
                let ctrl_or_cmd =
                    self.app.modifiers.control_key() || self.app.modifiers.super_key();
                if ctrl_or_cmd {
                    match code {
                        KeyCode::KeyL => {
                            if let Some(c) = &self.app.topbar {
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
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        // Sidebar slide animation: step toward target width; keep the
        // loop waking briefly so the animation actually plays.
        if self.views_ready && self.app.step_sidebar_animation() {
            if let Some(proxy) = self.proxy.clone() {
                let _ = proxy.send_event(UserEvent::Wakeup);
            }
        }
        if !self.views_ready
            && self
                .ready_deadline
                .map(|t| Instant::now() >= t)
                .unwrap_or(false)
        {
            self.views_ready = true;
            self.init_views();
        }
        // Re-apply bounds a few times early on (spread over ~2s):
        // GtkSocket plugs embed asynchronously and an early size can
        // otherwise stick at 200x200.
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
        #[cfg(target_os = "linux")]
        {
            while gtk::events_pending() {
                gtk::main_iteration_do(false);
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

// `App` needs to hand its proxy to create_tab_view without a field on the
// public struct literal dance; store it in a thread-local-free way via a
// small extension: we add the field through a wrapper below.
impl App {}

/// Linux: make sure an X11 display is reachable before GTK/winit start.
/// wry's Linux backend needs an Xlib window. On Wayland sessions that
/// normally comes from the session's Xwayland (DISPLAY=:0). If DISPLAY is
/// unset/stale (e.g. pure-Wayland session without a running Xwayland),
/// spawn `Xwayland :N` ourselves (it is a Wayland client, so this works
/// under GNOME/KDE/sway with Xwayland installed) and point DISPLAY at it.
/// If that also fails, callers surface a clear FATAL message instead of
/// a blank window or a panic deep inside wry.
#[cfg(target_os = "linux")]
fn ensure_x11_display() {
    fn socket_exists(display: &str) -> bool {
        let Some(tail) = display.rsplit(':').next() else {
            return false;
        };
        let n = tail.split('.').next().unwrap_or("");
        !n.is_empty() && std::path::Path::new(&format!("/tmp/.X11-unix/X{n}")).exists()
    }
    if let Ok(d) = std::env::var("DISPLAY") {
        if socket_exists(&d) {
            return;
        }
        eprintln!("[ruzt] DISPLAY={d} tidak aktif; mencoba menjalankan Xwayland…");
    }
    if std::env::var("WAYLAND_DISPLAY").is_err() {
        eprintln!("[ruzt] WAYLAND_DISPLAY tidak ada; tidak bisa menjalankan Xwayland.");
        return;
    }
    let Some(xw) = find_in_path("Xwayland") else {
        eprintln!("[ruzt] binary Xwayland tidak ditemukan di PATH; instal paket xwayland untuk sesi Wayland.");
        return;
    };
    let mut failures = 0u32;
    for n in 99..120u32 {
        let name = n.to_string();
        if socket_exists(&format!(":{name}")) {
            continue;
        }
        let spawned = std::process::Command::new(&xw)
            .arg(format!(":{name}"))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        let mut child = match spawned {
            Ok(c) => c,
            Err(_) => continue,
        };
        let mut ready = false;
        for _ in 0..30 {
            if socket_exists(&format!(":{name}")) {
                ready = true;
                break;
            }
            match child.try_wait() {
                Ok(Some(_)) => break, // exited early (e.g. cannot connect)
                Ok(None) => std::thread::sleep(std::time::Duration::from_millis(100)),
                Err(_) => break,
            }
        }
        if ready {
            std::env::set_var("DISPLAY", format!(":{name}"));
            eprintln!("[ruzt] Xwayland berjalan di :{name}");
            // Intentionally leaked: must outlive startup for the whole
            // session. When Ruzt exits, Xwayland loses its client and
            // terminates by itself on normal setups.
            Box::leak(Box::new(child));
            return;
        }
        let _ = child.kill();
        failures += 1;
        if failures >= 3 {
            break;
        }
    }
    eprintln!("[ruzt] gagal menjalankan Xwayland (perlu X11/Xwayland aktif untuk Linux saat ini)");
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

fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "linux")]
    {
        use gtk::prelude::DisplayExtManual;
        ensure_x11_display();
        // wry's Linux backend parents WebViews into an X11 window. On GNOME
        // Wayland sessions GTK would otherwise pick the Wayland backend and
        // wry would panic downcasting the display. Force X11 (Xwayland)
        // before GTK reads the environment — this is what made the app
        // "not open" when launched without GDK_BACKEND preset.
        std::env::set_var("GDK_BACKEND", "x11");
        if let Err(e) = gtk::init() {
            fatal_exit(&format!("GTK initialization failed ({e}). Ruzt on Linux currently requires X11/Xwayland (WebKitGTK 4.1 via wry)."));
        }
        startup_log("starting (linux)");
        let backend = gtk::gdk::Display::default().map(|d| format!("{:?}", d.backend()));
        eprintln!("[ruzt] GTK backend: {backend:?}");
        winit::platform::x11::register_xlib_error_hook(Box::new(|_display, error| {
            let error = error as *mut x11_dl::xlib::XErrorEvent;
            // 170 = BadWindow, 168/169 = GLXBadDrawable/GLXBadContext:
            // all can occur transiently while views are created/destroyed
            // under Xwayland; ignoring them prevents winit focus panics.
            matches!(unsafe { (*error).error_code }, 168..=170)
        }));
    }

    // wry's Linux backend parents WebViews into an X11 window, so on Linux
    // we ask winit for its X11 backend explicitly (WINIT_UNIX_BACKEND is
    // not honoured by winit 0.30). If X11 is unavailable (pure Wayland),
    // fall back to the default backend; webview creation will then fail
    // with a clear log line — the WebKitGTK 6.0 adapter is a later phase.
    #[cfg(target_os = "linux")]
    let event_loop = {
        use winit::platform::x11::EventLoopBuilderExtX11;
        let mut builder = winit::event_loop::EventLoop::<UserEvent>::with_user_event();
        builder.with_x11();
        match builder.build() {
            Ok(el) => el,
            Err(e) => {
                // No X11/Xwayland: continuing on Wayland would panic inside
                // wry (it requires an Xlib window handle on Linux). Fail
                // fast with an actionable message instead of a blank window.
                fatal_exit(&format!("X11 event loop unavailable ({e:?}). Ruzt on Linux currently requires X11 or Xwayland; the Wayland-native WebKitGTK 6.0 adapter is tracked in MASTER_PROMPT §5.3."));
            }
        }
    };
    #[cfg(not(target_os = "linux"))]
    let event_loop = winit::event_loop::EventLoop::<UserEvent>::with_user_event().build()?;
    let proxy = event_loop.create_proxy();
    adblock::init();
    let extensions_list = extensions::init_extensions();
    let settings = load_settings();
    let layout_strip_init = settings.layout == "tabstrip";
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
            ..App::default()
        },
        proxy: Some(proxy),
        views_ready: false,
        ready_deadline: None,
        relayouts: 0,
    };
    event_loop.run_app(&mut handler)?;
    Ok(())
}
