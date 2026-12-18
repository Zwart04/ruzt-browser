#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

//! Ruzt desktop shell over WebView2, WKWebView or WebKitGTK.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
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
#[cfg(target_os = "linux")]
mod capture;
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
fn start_url_override() -> Option<String> {
    std::env::var("RUZT_START_URL")
        .ok()
        .filter(|url| !url.trim().is_empty())
}

/// Desktop entry passes one URL (%u). Never turn an OS argument into script
/// or send a malformed URL to a search provider.
fn launch_url(arg: &str) -> Option<String> {
    if let Some(url) = web_url(arg) {
        return Some(url.into());
    }
    let path = std::path::Path::new(arg);
    let file = if path.is_absolute() {
        path.to_owned()
    } else {
        url::Url::parse(arg).ok()?.to_file_path().ok()?
    };
    if !file.is_file() {
        return None;
    }
    url::Url::from_file_path(file).ok().map(String::from)
}

fn home_url(engine: &str) -> String {
    start_url_override().unwrap_or_else(|| start_url_for(engine))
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
    NewTabSearch(u64, String),
    #[cfg(target_os = "linux")]
    PrepareSite,
    #[cfg(target_os = "linux")]
    EmptyNewTab(TabId, RendererHandle, u64),
    #[cfg(target_os = "linux")]
    IdlePage(TabId, RendererHandle, u64),
    Back,
    Forward,
    Reload,
    #[cfg(target_os = "linux")]
    Stop,
    NewTab(Option<String>),
    PrivateTab(Option<String>),
    Popup(u64, Option<String>),
    SwitchTab(u64),
    CloseTab(u64),
    NavigateMain {
        tab_id: u64,
        url: String,
    }, // a tab view reports its committed main-frame URL
    PageFinished(u64, String),
    #[cfg(target_os = "linux")]
    LoadingChanged(u64),
    #[cfg(target_os = "linux")]
    HistoryAddressChanged(u64),
    #[cfg(target_os = "linux")]
    FocusPane(TabId),
    #[cfg(target_os = "linux")]
    TabAudioChanged {
        tab_id: u64,
        playing: bool,
    },
    ExtMessage {
        tab_id: u64,
        extension: String,
        body: String,
    }, // extension-runtime IPC (macOS/Linux)
    ToggleSidebar,
    TogglePinActive,
    SwitchSpace(u64),
    ToggleLayout,
    ClosePanel,
    Escape,
    FocusAddress,
    ToolbarReady,
    SidebarReady,
    PanelReady,
    #[cfg(target_os = "linux")]
    WindowStateChanged,
    #[cfg(target_os = "linux")]
    SystemTheme(bool),
    #[cfg(target_os = "linux")]
    ViewportChanged,
    #[cfg(target_os = "linux")]
    MaintenanceTick,
    DownloadStarted {
        tab_id: u64,
        path: String,
    },
    DownloadFinished {
        tab_id: u64,
        path: String,
        success: bool,
    },
    DownloadsFolder,
    TorrentAdd(String),
    PrivateTorrent(String),
    OpenSetup,
    WelcomeDone {
        tab_id: u64,
        choice: Option<WelcomeChoice>,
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
    RendererStopped(TabId, RendererHandle),
    #[cfg(target_os = "linux")]
    LoadFailed {
        tab_id: u64,
        tls: bool,
        uri: String,
    },
    #[cfg(not(target_os = "linux"))]
    Favicon {
        origin: String,
        icon: Option<String>,
    },
    DocumentIcon {
        tab_id: u64,
        url: String,
        icon: String,
    },
    /// A newer GitHub release than this build (release tag name).
    UpdateAvailable(String),
    OpenUpdate,
    ShowTranslate,
    Translate(String),
    Print,
    Zoom(i16),
    #[cfg(target_os = "linux")]
    Capture,
    #[cfg(target_os = "linux")]
    CaptureDone(Result<String, String>),
    SetPreference(String, String),
    EditSpace {
        id: u64,
        name: String,
    },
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
    ShowMenu,
    ShowAdblock,
    ShowSettings(&'static str),
    ShowLibrary(Panel),
    Bookmark,
    RemoveBookmark(String),
    ClearHistory,
    Reopen,
    #[cfg(target_os = "linux")]
    Find(String),
    #[cfg(target_os = "linux")]
    Matches(u64, u32),
    ShowDownloads,
    ShowExtensions,
    MakeDefault(u64),
    SwitchTabIndex(usize),
    #[cfg(target_os = "linux")]
    CycleTab {
        backwards: bool,
    },
    ToggleSplit,
    PeekTab(u64),
    ToggleMute(u64),
    DiscardTab(u64),
    TaskToggle,
}

const PRIVATE: ProfileId = ProfileId(2);

impl TabView {
    // Wry exposes the permission kind, not the requesting frame. This is a
    // top-level site veto only; never grant on behalf of an embedded frame.
    fn update_capture(&self, settings: &Settings, origin: Option<&str>) {
        self.block_capture.store(
            self.record.profile_id == PRIVATE
                || origin.is_some_and(|site| settings.blocked_capture.contains(site)),
            std::sync::atomic::Ordering::Relaxed,
        );
    }
}

struct TabView {
    block_capture: std::sync::Arc<std::sync::atomic::AtomicBool>,
    record: TabRecord,
    view: Option<WebView>, // None == discarded/unloaded (metadata only)
    icon: Option<Rc<str>>, // favicon data URL shared with the origin cache
    shown: Cell<bool>,
    #[cfg(target_os = "linux")]
    visibility_epoch: Cell<u64>,
    #[cfg(target_os = "linux")]
    local_start: bool,
    #[cfg(target_os = "linux")]
    saved_navigation: Option<webkit2gtk::WebViewSessionState>,
    #[cfg(target_os = "linux")]
    idle_checked: Cell<bool>,
    #[cfg(target_os = "linux")]
    load_failed: bool,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct SpaceDef {
    id: u64,
    name: String,
    color: String,
}

fn default_spaces() -> Vec<SpaceDef> {
    vec![
        SpaceDef {
            id: 1,
            name: "Personal".into(),
            color: "#71869b".into(),
        },
        SpaceDef {
            id: 2,
            name: "Work".into(),
            color: "#668470".into(),
        },
        SpaceDef {
            id: 3,
            name: "Study".into(),
            color: "#94746f".into(),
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

// Wry omits the destination on failure and on all macOS completions.
// Reserve paths across tabs; keep source URLs only until completion.
#[derive(Default)]
struct PendingDownloads(Vec<(u64, String, std::path::PathBuf)>);

impl PendingDownloads {
    fn finish(
        &mut self,
        tab: u64,
        url: &str,
        path: Option<&std::path::Path>,
    ) -> Option<std::path::PathBuf> {
        let index = self.0.iter().position(|(owner, source, dest)| {
            *owner == tab && path.map_or_else(|| source == url, |path| path == dest)
        })?;
        Some(self.0.remove(index).2)
    }
}

// Wry 0.57 unconditionally adds a default destination handler for every
// WebView. Remove only that new handler, before the first page can load.
#[cfg(target_os = "linux")]
fn detach_wry_downloads(
    context: &webkit2gtk::WebContext,
    own: Option<&gtk::glib::SignalHandlerId>,
) {
    use gtk::glib::{gobject_ffi as ffi, prelude::*, subclass::SignalId, translate::IntoGlib};
    let signal =
        SignalId::lookup("download-started", context.type_()).expect("WebKit download signal");
    if let Some(id) = own {
        context.block_signal(id);
    }
    // SAFETY: this live, application-owned context is only accessed on the GTK
    // thread. With our handler blocked, the only listener is Wry's new one.
    unsafe {
        let object = context.as_ptr().cast();
        let id = ffi::g_signal_handler_find(
            object,
            ffi::G_SIGNAL_MATCH_ID | ffi::G_SIGNAL_MATCH_UNBLOCKED,
            signal.into_glib(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        if id != 0 {
            ffi::g_signal_handler_disconnect(object, id);
        }
    }
    if let Some(id) = own {
        context.unblock_signal(id);
    }
}

// Wry registers downloads on the whole GTK context, not on the originating tab.
#[cfg(target_os = "linux")]
fn connect_downloads(
    context: &webkit2gtk::WebContext,
    pending: Rc<RefCell<PendingDownloads>>,
    proxy: EventLoopProxy<UserEvent>,
) -> gtk::glib::SignalHandlerId {
    use gtk::prelude::WidgetExt;
    use webkit2gtk::{DownloadExt, WebContextExt};
    context.connect_download_started(move |_, download| {
        let destination = Rc::new(RefCell::new(None));
        let failed = Rc::new(Cell::new(false));
        download.connect_failed({
            let failed = failed.clone();
            move |_, _| failed.set(true)
        });
        download.connect_decide_destination({
            let pending = pending.clone();
            let proxy = proxy.clone();
            let destination = destination.clone();
            move |download, name| {
                // WebKit can report a download without an originating view. Zero is
                // reserved: protect all live views until that transfer finishes.
                let tab_id = download
                    .web_view()
                    .and_then(|v| v.widget_name().parse::<u64>().ok())
                    .unwrap_or(0);
                let mut pending = pending.borrow_mut();
                let path = unique_download_path(&downloads_dir(), name.as_ref(), &pending);
                let text = path.display().to_string();
                pending.0.push((tab_id, String::new(), path.clone()));
                *destination.borrow_mut() = Some((tab_id, path));
                drop(pending);
                let _ = proxy.send_event(UserEvent::DownloadStarted {
                    tab_id,
                    path: text.clone(),
                });
                download.set_destination(&text);
                true
            }
        });
        let pending = pending.clone();
        let proxy = proxy.clone();
        download.connect_finished(move |_| {
            if let Some((tab_id, path)) = destination.borrow_mut().take() {
                pending.borrow_mut().finish(tab_id, "", Some(&path));
                let _ = proxy.send_event(UserEvent::DownloadFinished {
                    tab_id,
                    path: path.display().to_string(),
                    success: !failed.get(),
                });
            }
        });
    })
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

fn unique_download_path(
    dir: &std::path::Path,
    suggested: &std::path::Path,
    pending: &PendingDownloads,
) -> std::path::PathBuf {
    let name = suggested
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty() && !name.contains([':', '\\', '/']))
        .unwrap_or("download");
    let mut candidate = dir.join(name);
    let mut n = 1u32;
    while candidate.symlink_metadata().is_ok()
        || pending.0.iter().any(|(_, _, path)| *path == candidate)
    {
        let (stem, ext) = match name.rsplit_once('.') {
            Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
            _ => (name, String::new()),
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
    Menu,
    Translate,
    Settings,
    Adblock,
    Downloads,
    Extensions,
    Tasks,
    History,
    Bookmarks,
    #[cfg(target_os = "linux")]
    Find,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct PageLink {
    url: String,
    title: String,
}

fn library_url(address: &str) -> bool {
    address.len() <= 8192
        && web_url(address).is_some_and(|url| url.username().is_empty() && url.password().is_none())
}

// Session files may come from another machine. Never replay script URLs or
// persist embedded credentials, including in a fallback title.
fn session_page<'a>(url: &'a str, title: &'a str) -> (&'a str, &'a str) {
    if matches!(url, NEW_TAB_URL | WELCOME_SENTINEL)
        || url::Url::parse(url).is_ok_and(|u| {
            !url.contains('\0')
                && matches!(u.scheme(), "http" | "https" | "file")
                && u.username().is_empty()
                && u.password().is_none()
        })
    {
        (url, title)
    } else {
        (NEW_TAB_URL, "")
    }
}

fn page_link(record: &TabRecord) -> Option<PageLink> {
    if !library_url(&record.url) {
        return None;
    }
    Some(PageLink {
        url: record.url.clone(),
        title: tab_title(record).chars().take(160).collect(),
    })
}

fn chrome_background(dark: bool) -> (u8, u8, u8, u8) {
    if dark {
        (28, 28, 31, 255)
    } else {
        (247, 247, 248, 255)
    }
}

fn view_rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
    Rect {
        position: LogicalPosition::new(x, y).into(),
        size: LogicalSize::new(width.max(1), height.max(1)).into(),
    }
}

#[cfg(target_os = "linux")]
struct PreparedSite {
    tab: TabId,
    view: WebView,
    started: Instant,
    destination: Rc<Cell<Option<String>>>,
}

#[cfg(target_os = "linux")]
type StartupKeys = Rc<RefCell<Option<Vec<gtk::gdk::EventKey>>>>;

#[derive(Default)]
struct App {
    #[cfg(target_os = "linux")]
    network_filter: Option<adblock::linux::Filter>,
    // Normal tabs share profile storage, never the privileged chrome context.
    #[cfg(target_os = "linux")]
    tab_context: Option<wry::WebContext>,
    #[cfg(target_os = "linux")]
    prepared: Option<PreparedSite>,
    #[cfg(target_os = "linux")]
    download_handler: Option<gtk::glib::SignalHandlerId>,
    sidebar: Option<WebView>,
    sidebar_shown: Cell<bool>,
    layout_size: Cell<Option<LogicalSize<i32>>>,
    topbar: Option<WebView>,
    #[cfg(target_os = "linux")]
    showing_stop: Cell<bool>,
    settings: Settings,
    theme_dark: bool,
    #[cfg(target_os = "linux")]
    last_cache_check: Option<Instant>,
    #[cfg(target_os = "linux")]
    theme_portal: Rc<std::cell::OnceCell<gtk::gio::DBusProxy>>,
    #[cfg(target_os = "linux")]
    history_cache: bool,
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    last_tab_drop: Option<Instant>,
    sidebar_mode: SidebarMode,
    sidebar_width: i32,
    panel: Option<Panel>,
    settings_section: &'static str,
    history: Vec<PageLink>,
    bookmarks: Option<Vec<PageLink>>,
    closed: Vec<(u64, String)>,
    library_error: &'static str,
    panel_view: Option<WebView>,
    panel_ready: bool,
    tool_status: String,
    #[cfg(target_os = "linux")]
    capturing: bool,
    ext_status: String,
    /// Newer release tag reported by the update check, if any.
    update_version: Option<String>,
    last_update_check: Option<Instant>,
    chrome_scripts: RefCell<(String, String, String)>,
    spaces: Vec<SpaceDef>,
    active_space: u64,
    downloads: Vec<DownloadItem>,
    pending_downloads: std::rc::Rc<RefCell<PendingDownloads>>,
    magnet_error: Option<&'static str>,
    next_download_id: u64,
    split: Option<[TabId; 2]>,
    peek_view: Option<WebView>,
    peek_tab: Option<TabId>,
    saved_session: Option<session::SessionData>,
    private_window: bool,
    session_locked: bool,
    torrent_tx: Option<tokio::sync::mpsc::UnboundedSender<torrent::TorrentCmd>>,
    tabs: Vec<TabView>,
    active_tab: Option<TabId>,
    next_tab_id: u64,
    next_handle: u64,
    #[cfg(target_os = "macos")]
    modifiers: ModifiersState,
    #[cfg(target_os = "windows")]
    resize_direction: Option<winit::window::ResizeDirection>,
    #[cfg(not(target_os = "linux"))]
    next_maintenance: Option<Instant>,
    budget: Option<MemoryBudget>,
    proxy: Option<EventLoopProxy<UserEvent>>,
    extensions_list: Vec<extensions::ExtensionInfo>,
    #[cfg(target_os = "linux")]
    startup_keys: StartupKeys,
    focus_address_pending: bool,
    topbar_ready: bool,
    sidebar_ready: bool,
    suggest_height: i32,
    /// Keep only successful results; transient failures can recover on reload.
    favicon_cache: std::collections::HashMap<String, Rc<str>>,
    #[cfg(not(target_os = "linux"))]
    favicon_pending: std::collections::HashSet<String>,
    window: Option<PlatformWindow>,
}

fn now_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn trim_heap() {
    unsafe extern "C" {
        fn malloc_trim(pad: usize) -> std::ffi::c_int;
    }
    // SAFETY: glibc's thread-safe malloc_trim accepts any size_t pad.
    unsafe { malloc_trim(0) };
}

#[cfg(target_os = "linux")]
fn linux_memory() -> Option<(u64, u64)> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let mib = |key: &str| {
        info.lines()
            .find_map(|line| line.strip_prefix(key))?
            .split_whitespace()
            .next()?
            .parse::<u64>()
            .ok()
            .map(|kib| kib / 1024)
    };
    let total = mib("MemTotal:")?;
    let available = mib("MemAvailable:")?;
    (total > 0 && available <= total).then_some((total, available))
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

fn is_magnet(input: &str) -> bool {
    input
        .get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("magnet:"))
}

/// Resolve user input only. URLs supplied by the engine are not search terms.
fn normalize_with(input: &str, engine: &str) -> Option<String> {
    let t = input.trim();
    if t.is_empty() {
        return Some(home_url(engine));
    }
    if matches!(t, "about:blank" | NEW_TAB_URL) {
        return Some(NEW_TAB_URL.to_string());
    }
    if t.split_once(':').is_some_and(|(scheme, _)| {
        ["about", "blob", "data", "javascript", "mailto", "ruzt"]
            .iter()
            .any(|name| scheme.eq_ignore_ascii_case(name))
    }) {
        return None;
    }
    if t.split_once("://").is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
    }) {
        let url = url::Url::parse(t).ok()?;
        return matches!(url.scheme(), "http" | "https" | "file").then(|| url.into());
    }
    if !t.contains(char::is_whitespace) && !t.starts_with(['/', '.']) {
        if t.bytes().all(|b| b.is_ascii_alphabetic()) {
            let name = t.to_ascii_lowercase();
            if name == "localhost" {
                return Some("https://localhost/".into());
            }
            if let Some(site) = known_site(&name) {
                return Some(format!("https://{site}/"));
            }
        } else if let Ok(url) = url::Url::parse(&format!("https://{t}")) {
            if url.username().is_empty()
                && url.password().is_none()
                && match url.host() {
                    Some(url::Host::Domain(name)) => name == "localhost" || name.contains('.'),
                    Some(url::Host::Ipv4(_)) => t
                        .split([':', '/', '?', '#'])
                        .next()
                        .is_some_and(|host| host.parse::<std::net::Ipv4Addr>().is_ok()),
                    Some(url::Host::Ipv6(_)) => true,
                    None => false,
                }
            {
                return Some(url.into());
            }
        }
    }
    let prefix = match engine {
        "bing" => "https://www.bing.com/search?q=",
        "duckduckgo" => "https://duckduckgo.com/?q=",
        _ => "https://www.google.com/search?q=",
    };
    let mut url = String::with_capacity(prefix.len() + t.len());
    url.push_str(prefix);
    for b in t.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                url.push(b as char)
            }
            _ => {
                const HEX: &[u8; 16] = b"0123456789ABCDEF";
                url.push('%');
                url.push(HEX[(b >> 4) as usize] as char);
                url.push(HEX[(b & 15) as usize] as char);
            }
        }
    }
    Some(url)
}

fn web_url(address: &str) -> Option<url::Url> {
    let url = url::Url::parse(address).ok()?;
    matches!(url.scheme(), "http" | "https").then_some(url)
}

fn favicon_origin(address: &str) -> Option<String> {
    Some(web_url(address)?.origin().ascii_serialization())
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

fn stable_update(current: &str, body: &str) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Release {
        tag_name: String,
        draft: bool,
        prerelease: bool,
    }
    let release: Release = serde_json::from_str(body).ok()?;
    let tag = release.tag_name;
    let digits = tag.strip_prefix('v').unwrap_or(&tag);
    (!release.draft
        && !release.prerelease
        && tag.len() <= 32
        && digits.split('.').count() == 3
        && digits.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && newer_release(current, &tag))
    .then_some(tag)
}

const UPDATE_INTERVAL: u64 = 24 * 60 * 60;

fn update_cache_fresh(checked: u64, now: u64) -> bool {
    now.checked_sub(checked)
        .is_some_and(|age| age < UPDATE_INTERVAL)
}

fn spawn_update_check(proxy: EventLoopProxy<UserEvent>) {
    std::thread::spawn(move || {
        use std::io::Read as _;
        let cache = config_dir_path().join("release-check.json");
        let now = now_s();
        let cached = std::fs::read(&cache)
            .ok()
            .and_then(|data| serde_json::from_slice::<(u64, Option<String>)>(&data).ok());
        if let Some((_, tag)) = cached.filter(|(checked, _)| update_cache_fresh(*checked, now)) {
            if let Some(tag) = tag.filter(|tag| newer_release(current_version(), tag)) {
                let _ = proxy.send_event(UserEvent::UpdateAvailable(tag));
            }
            return;
        }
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
        let available = stable_update(current_version(), &body);
        if let Ok(data) = serde_json::to_vec(&(now, &available)) {
            if let Err(err) = std::fs::write(cache, data) {
                eprintln!("[ruzt] update cache: {err}");
            }
        }
        if let Some(tag) = available {
            let _ = proxy.send_event(UserEvent::UpdateAvailable(tag));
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

// Page scripts can post arbitrary messages. Never fetch a supplied URL or
// render arbitrary markup in chrome. Accept only small, decoded PNG tiles.
fn document_icon(data: &str) -> Option<String> {
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.strip_prefix("data:image/png;base64,")?)
        .ok()?;
    if bytes.len() > 8192 || bytes.get(16..24)? != [0, 0, 0, 32, 0, 0, 0, 32] {
        return None;
    }
    let icon = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).ok()?;
    let mut output = std::io::Cursor::new(Vec::new());
    icon.write_to(&mut output, image::ImageFormat::Png).ok()?;
    Some(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(output.into_inner())
    ))
}

#[cfg(not(target_os = "linux"))]
/// Fetch the origin's favicon without sending credentials or the page URL.
fn spawn_favicon_fetch(proxy: EventLoopProxy<UserEvent>, origin: String) {
    std::thread::spawn(move || {
        let icon = fetch_favicon(&origin);
        let _ = proxy.send_event(UserEvent::Favicon { origin, icon });
    });
}

#[cfg(not(target_os = "linux"))]
fn fetch_favicon(origin: &str) -> Option<String> {
    use base64::Engine as _;
    use std::io::Read as _;
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(6)))
        .max_redirects(0)
        .build()
        .new_agent();
    let resp = agent
        .get(&format!("{origin}/favicon.ico"))
        .header(
            "User-Agent",
            "RuztBrowser/0.1 (+https://github.com/Zwart04/ruzt-browser)",
        )
        .call()
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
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
    } else if buf.starts_with(b"RIFF") && buf.get(8..12) == Some(b"WEBP") {
        "image/webp"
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

fn js_str(s: &str) -> String {
    serde_json::to_string(s).expect("string is valid JSON input")
}

const SIDEBAR_HTML: &str = include_str!("../assets/sidebar.html");
const PANEL_HTML: &str = include_str!("../assets/panel.html");
const TOPBAR_HTML: &str = include_str!("../assets/topbar.html");
const CHROME_JS: &str = include_str!("../assets/chrome.js");
const CHROME_CSS: &str = include_str!("../assets/chrome.css");
const CRAB: &str = include_str!("../assets/crab.svg");
const WELCOME_HTML: &str = include_str!("../assets/welcome.html");
const NEW_TAB_HTML: &str = include_str!("../assets/newtab.html");
/// Internal sentinel URL for the first-run welcome tab (never navigated to).
const WELCOME_SENTINEL: &str = "ruzt://welcome";
const NEW_TAB_URL: &str = "ruzt://newtab";
#[cfg(not(target_os = "windows"))]
const NEW_TAB_DOCUMENT: &str = "ruzt://localhost/newtab";
// Wry routes this synthetic WebView2 origin to the local protocol handler.
#[cfg(target_os = "windows")]
const NEW_TAB_DOCUMENT: &str = "http://ruzt.localhost/newtab";

fn tab_document(url: &str) -> &str {
    if url == NEW_TAB_URL {
        NEW_TAB_DOCUMENT
    } else {
        url
    }
}

fn eviction_record(tab: &TabRecord, blocked: bool) -> TabRecord {
    TabRecord {
        url: String::new(),
        title: String::new(),
        original_pinned_url: None,
        protected: blocked
            || tab.protected
            || matches!(tab.url.as_str(), NEW_TAB_URL | WELCOME_SENTINEL),
        ..*tab
    }
}

// Keep page-controlled titles bounded in session snapshots and UI messages.
fn short_title(title: &str) -> &str {
    match title.char_indices().nth(256) {
        Some((end, _)) => &title[..end],
        None => title,
    }
}

fn tab_title(tab: &TabRecord) -> std::borrow::Cow<'_, str> {
    if !tab.title.is_empty() && tab.title != tab.url {
        return tab.title.as_str().into();
    }
    if tab.url == NEW_TAB_URL {
        return "New Tab".into();
    }
    web_url(&tab.url)
        .and_then(|url| url.host_str().map(str::to_owned))
        .map_or_else(|| tab.url.as_str().into(), Into::into)
}

fn tab_builder<'a>(builder: WebViewBuilder<'a>, search_key: &'a str) -> WebViewBuilder<'a> {
    use std::borrow::Cow;
    #[cfg(not(target_os = "linux"))]
    let search_key = search_key.to_owned();
    #[cfg(target_os = "linux")]
    let builder = builder.with_id(search_key);
    builder.with_custom_protocol("ruzt".into(), move |_id, request| {
        // WebKit registers schemes per context, so select the requesting view's key.
        #[cfg(target_os = "linux")]
        let search_key = _id;
        #[cfg(not(target_os = "linux"))]
        let search_key = search_key.as_str();
        let page = request
            .uri()
            .authority()
            .is_some_and(|host| host.as_str() == "localhost")
            && request
                .uri()
                .path_and_query()
                .is_some_and(|path| path.as_str() == "/newtab");
        wry::http::Response::builder()
            .status(if page { 200 } else { 404 })
            .header("Content-Type", "text/html; charset=utf-8")
            .header("Cache-Control", "no-store")
            .body(if page {
                Cow::Owned(
                    NEW_TAB_HTML
                        .replace("__CRAB__", CRAB)
                        .replace("__SEARCH_KEY__", search_key)
                        .into_bytes(),
                )
            } else {
                Cow::Borrowed(&b"Not found"[..])
            })
            .expect("static response metadata")
    })
}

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
    layout: String,
    tab_icons: String,
    controls: String,
    search_engine: String,
    /// Tab-strip row height in tabstrip layout (draggable, clamped).
    tabstrip_h: f64,
    startup: String,
    language: String,
    zoom: u16,
    update_check: bool,
    memory_saver: bool,
    remember_history: bool,
    blocked_popups: std::collections::BTreeSet<String>,
    blocked_capture: std::collections::BTreeSet<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            layout: "sidebar".to_string(),
            tab_icons: "site".to_string(),
            controls: default_controls().to_string(),
            search_engine: "google".to_string(),
            tabstrip_h: 40.0,
            update_check: true,
            startup: "restore".into(),
            language: "id".into(),
            zoom: 100,
            memory_saver: false,
            remember_history: true,
            blocked_popups: Default::default(),
            blocked_capture: Default::default(),
        }
    }
}

fn read_bookmarks() -> Result<Vec<PageLink>, String> {
    let encrypted = match std::fs::read_to_string(config_dir_path().join("bookmarks.json")) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    serde_json::from_slice(&security::decrypt_for_device(&encrypted)?).map_err(|e| e.to_string())
}

fn save_bookmarks(items: &[PageLink]) -> Result<(), String> {
    let text =
        security::encrypt_for_device(&serde_json::to_vec(items).map_err(|e| e.to_string())?)?;
    let path = config_dir_path().join("bookmarks.json");
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text)
        .and_then(|_| std::fs::rename(tmp, path))
        .map_err(|e| e.to_string())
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

fn save_settings(settings: &Settings) -> std::io::Result<()> {
    std::fs::create_dir_all(config_dir_path())?;
    let path = settings_path();
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(settings)?)?;
    std::fs::rename(tmp, path)
}

fn start_url_for(engine: &str) -> String {
    match engine {
        "bing" => "https://www.bing.com/",
        "duckduckgo" => "https://duckduckgo.com/",
        _ => "https://www.google.com/",
    }
    .to_string()
}

fn translation_page(address: &str) -> Option<url::Url> {
    let mut page = web_url(address)?;
    let domain = page.domain()?.trim_end_matches('.');
    if !domain.contains('.')
        || ["localhost", "local", "internal", "home.arpa"]
            .iter()
            .any(|suffix| domain == *suffix || domain.ends_with(&format!(".{suffix}")))
        || !page.username().is_empty()
        || page.password().is_some()
        || page.port().is_some()
    {
        return None;
    }
    page.set_fragment(None);
    Some(page)
}

fn known_language(language: &str) -> bool {
    matches!(
        language,
        "id" | "en" | "ja" | "ko" | "zh-CN" | "de" | "fr" | "es" | "ar"
    )
}

fn translation_url(address: &str, language: &str) -> Option<String> {
    if !known_language(language) {
        return None;
    }
    let page = translation_page(address)?;
    let mut target = url::Url::parse("https://translate.google.com/translate").ok()?;
    target
        .query_pairs_mut()
        .append_pair("sl", "auto")
        .append_pair("tl", language)
        .append_pair("u", page.as_str());
    Some(target.into())
}

fn known_engine(engine: &str) -> bool {
    matches!(engine, "google" | "duckduckgo" | "bing")
}

#[cfg(target_os = "linux")]
thread_local! {
    static DESKTOP_SETTINGS: Option<gtk::gio::Settings> = gtk::gio::SettingsSchemaSource::default()
        .and_then(|source| source.lookup("org.gnome.desktop.interface", true))
        .filter(|schema| schema.has_key("color-scheme"))
        .map(|schema| gtk::gio::Settings::new_full(&schema, None::<&gtk::gio::SettingsBackend>, None));
}

#[cfg(target_os = "linux")]
fn gtk_prefers_dark() -> bool {
    use gtk::prelude::*;
    if let Some(dark) = DESKTOP_SETTINGS.with(|desktop| {
        let settings = desktop.as_ref()?;
        match settings.string("color-scheme").as_str() {
            "prefer-dark" => Some(true),
            "prefer-light" => Some(false),
            _ => (settings.settings_schema()?.has_key("gtk-theme")
                && settings
                    .string("gtk-theme")
                    .to_ascii_lowercase()
                    .contains("dark"))
            .then_some(true),
        }
    }) {
        return dark;
    }
    gtk::Settings::default()
        .and_then(|s| s.gtk_theme_name())
        .is_some_and(|name| name.to_ascii_lowercase().contains("dark"))
}

fn welcome_marker_path() -> std::path::PathBuf {
    config_dir_path().join("welcome.done")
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
    let location = web_url(url);
    let host = location
        .as_ref()
        .and_then(url::Url::host_str)
        .unwrap_or(url);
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
    #[cfg(target_os = "linux")]
    if body == "stop" {
        return Some(UserEvent::Stop);
    }
    if body == "back" {
        Some(UserEvent::Back)
    } else if body == "forward" {
        Some(UserEvent::Forward)
    } else if body == "reload" {
        Some(UserEvent::Reload)
    } else if body == "private" {
        Some(UserEvent::PrivateTab(None))
    } else if body == "prepare_site" {
        #[cfg(target_os = "linux")]
        {
            Some(UserEvent::PrepareSite)
        }
        #[cfg(not(target_os = "linux"))]
        {
            None
        }
    } else if body == "newtab" {
        Some(UserEvent::NewTab(None))
    } else if body == "toggle_sidebar" {
        Some(UserEvent::ToggleSidebar)
    } else if body == "toggle_layout" {
        Some(UserEvent::ToggleLayout)
    } else if body == "translate" {
        Some(UserEvent::ShowTranslate)
    } else if let Some(language) = body
        .strip_prefix("translate:")
        .filter(|lang| known_language(lang))
    {
        Some(UserEvent::Translate(language.into()))
    } else if body == "languages" {
        Some(UserEvent::ShowSettings("languages"))
    } else if body == "print" {
        Some(UserEvent::Print)
    } else if body == "capture" {
        #[cfg(target_os = "linux")]
        {
            Some(UserEvent::Capture)
        }
        #[cfg(not(target_os = "linux"))]
        {
            None
        }
    } else if body == "zoom-in" {
        Some(UserEvent::Zoom(10))
    } else if body == "zoom-out" {
        Some(UserEvent::Zoom(-10))
    } else if body == "zoom-reset" {
        Some(UserEvent::Zoom(0))
    } else if body == "menu" {
        Some(UserEvent::ShowMenu)
    } else if body == "adblock" {
        Some(UserEvent::ShowAdblock)
    } else if body == "settings" {
        Some(UserEvent::ShowSettings("start"))
    } else if body == "manage_spaces" {
        Some(UserEvent::ShowSettings("spaces"))
    } else if body == "history" {
        Some(UserEvent::ShowLibrary(Panel::History))
    } else if body == "bookmarks" {
        Some(UserEvent::ShowLibrary(Panel::Bookmarks))
    } else if body == "bookmark" {
        Some(UserEvent::Bookmark)
    } else if body == "clear_history" {
        Some(UserEvent::ClearHistory)
    } else if body == "reopen" {
        Some(UserEvent::Reopen)
    } else if body == "close_active" {
        Some(UserEvent::CloseActiveTab)
    } else if let Some(url) = body.strip_prefix("remove_bookmark:") {
        Some(UserEvent::RemoveBookmark(url.into()))
    } else if let Some(url) = body.strip_prefix("visit:") {
        library_url(url).then(|| UserEvent::NewTab(Some(url.into())))
    } else if body == "find" {
        #[cfg(target_os = "linux")]
        {
            Some(UserEvent::ShowLibrary(Panel::Find))
        }
        #[cfg(not(target_os = "linux"))]
        {
            None
        }
    } else if let Some(query) = body.strip_prefix("find:") {
        #[cfg(target_os = "linux")]
        {
            Some(UserEvent::Find(query.to_string()))
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = query;
            None
        }
    } else if body == "setup" {
        Some(UserEvent::OpenSetup)
    } else if body == "close_panel" {
        Some(UserEvent::ClosePanel)
    } else if body == "chrome_ready" {
        Some(UserEvent::ToolbarReady)
    } else if body == "chrome_ready:sidebar" {
        Some(UserEvent::SidebarReady)
    } else if body == "chrome_ready:panel" {
        Some(UserEvent::PanelReady)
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
    } else if body == "downloads_folder" {
        Some(UserEvent::DownloadsFolder)
    } else if let Some(q) = body.strip_prefix("suggestq:") {
        Some(UserEvent::SuggestQuery(q.to_string()))
    } else if let Some(rows) = body
        .strip_prefix("suggest:")
        .and_then(|n| n.parse::<u8>().ok())
    {
        Some(UserEvent::SuggestRows(rows))
    } else if let Some(pref) = body.strip_prefix("pref:") {
        let (key, value) = pref.split_once(':')?;
        Some(UserEvent::SetPreference(key.into(), value.into()))
    } else if let Some(edit) = body.strip_prefix("workspace:") {
        let (id, name) = edit.split_once(':')?;
        Some(UserEvent::EditSpace {
            id: id.parse().ok()?,
            name: name.trim().into(),
        })
    } else if body == "ext_menu" {
        Some(UserEvent::ShowExtensions)
    } else if body == "home" {
        Some(UserEvent::Navigate(String::new()))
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
    } else if let Some(data) = body.strip_prefix("private_torrent:") {
        Some(UserEvent::PrivateTorrent(data.to_owned()))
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

    fn regions(&self, size: LogicalSize<i32>) -> (Rect, Option<Rect>, Rect, Option<Rect>) {
        let sidebar_width = if self.uses_tabstrip() {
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
        // The left rail never moves when opening tools. Reserve a separate
        // slice of the page so native child views never overlap or steal clicks.
        let available = size.width - sidebar_width;
        let tools = if self.panel == Some(Panel::Settings) {
            (available - 1).max(0)
        } else if self.panel.is_some() {
            (available - 300)
                .clamp(184, 272)
                .min((available - 1).max(0))
        } else {
            0
        };
        let height = size.height - top;
        (
            view_rect(0, 0, size.width, top),
            (sidebar_width > 0).then(|| view_rect(0, top, sidebar_width, height)),
            view_rect(sidebar_width, top, available - tools, height),
            (tools > 0).then(|| view_rect(size.width - tools, top, tools, height)),
        )
    }

    fn tabstrip_height(&self) -> i32 {
        self.settings.tabstrip_h.clamp(28.0, 84.0).round() as i32
    }

    #[cfg(target_os = "linux")]
    fn idle_webview(&self, tab: &TabView) -> Option<webkit2gtk::WebView> {
        use webkit2gtk::{MediaCaptureState, WebViewExt};
        use wry::WebViewExtUnix;
        if !self.can_discard(tab)
            || tab.record.pinned
            || tab.shown.get()
            || tab.load_failed
            || self.peek_tab == Some(tab.record.id)
            || !library_url(&tab.record.url)
        {
            return None;
        }
        let raw = tab.view.as_ref()?.webview();
        (!raw.is_loading()
            && raw.is_web_process_responsive()
            && raw.uri().as_deref() == Some(tab.record.url.as_str())
            && !raw.is_playing_audio()
            && raw.camera_capture_state() == MediaCaptureState::None
            && raw.microphone_capture_state() == MediaCaptureState::None
            && raw.display_capture_state() == MediaCaptureState::None)
            .then_some(raw)
    }

    #[cfg(target_os = "linux")]
    fn check_idle_page(&self, tab: &TabView) {
        use webkit2gtk::WebViewExt;
        let (Some(raw), Some(handle), Some(proxy)) = (
            self.idle_webview(tab),
            tab.record.renderer,
            self.proxy.as_ref(),
        ) else {
            return;
        };
        tab.idle_checked.set(true);
        let id = tab.record.id;
        let epoch = tab.visibility_epoch.get();
        let proxy = proxy.clone();
        // The isolated world only returns a boolean. A failed check keeps the tab live.
        raw.run_javascript_in_world(
            "window.ruztUntouched === true && document.hidden && !scrollX && !scrollY && document.readyState === 'complete' && !document.querySelector('iframe,frame,object,embed,video,audio,input,textarea,select,[contenteditable]') && document.designMode !== 'on'",
            "ruzt-idle", None::<&gtk::gio::Cancellable>, move |result| {
                if result.ok().and_then(|r| r.js_value()).is_some_and(|v| v.to_string() == "true") {
                    let _ = proxy.send_event(UserEvent::IdlePage(id, handle, epoch));
                }
            });
    }

    // Read the draft only after losing visibility. Never transmit search text.
    #[cfg(target_os = "linux")]
    fn check_empty_tab(&self, tab: &TabView) {
        use webkit2gtk::WebViewExt;
        use wry::WebViewExtUnix;
        if tab.record.url != NEW_TAB_URL || tab.record.pinned || !self.can_discard(tab) {
            return;
        }
        let (Some(view), Some(handle), Some(proxy)) =
            (&tab.view, tab.record.renderer, self.proxy.as_ref())
        else {
            return;
        };
        let raw = view.webview();
        if raw.is_loading() || (!tab.local_start && raw.uri().as_deref() != Some(NEW_TAB_DOCUMENT))
        {
            return;
        }
        let id = tab.record.id;
        let epoch = tab.visibility_epoch.get();
        let proxy = proxy.clone();
        let _ = view.evaluate_script_with_callback(
            "document.getElementById('query')?.value === ''",
            move |empty| {
                if empty == "true" {
                    let _ = proxy.send_event(UserEvent::EmptyNewTab(id, handle, epoch));
                }
            },
        );
    }

    fn layout_tab(&self, window: &PlatformWindow, tab: &TabView, bounds: Option<Rect>) {
        let Some(view) = &tab.view else { return };
        let bounds = bounds.filter(|_| self.panel != Some(Panel::Settings));
        let shown = bounds.is_some();
        if tab.shown.replace(shown) != shown {
            let _ = view.set_visible(shown);
            #[cfg(target_os = "windows")]
            set_windows_memory_target(view, shown);
            #[cfg(target_os = "linux")]
            if shown {
                tab.idle_checked.set(false);
                tab.visibility_epoch
                    .set(tab.visibility_epoch.get().wrapping_add(1));
            } else {
                self.check_empty_tab(tab);
            }
        }
        if let Some(bounds) = bounds {
            window.set_view_bounds(view, bounds);
        }
    }

    fn layout_switch(&self, previous: Option<usize>, next: usize) {
        let Some(window) = &self.window else { return };
        // Chrome geometry only changes on a full layout. A resize event may
        // still be queued, and startup has not laid out the toolbar yet.
        let size = window.content_size();
        if self.layout_size.get() != Some(size) {
            self.layout_all();
            return;
        }
        let page = self.regions(size).2;
        if let Some(idx) = previous {
            self.layout_tab(window, &self.tabs[idx], None);
        }
        self.layout_tab(window, &self.tabs[next], Some(page));
    }

    fn layout_all(&self) {
        let Some(window) = &self.window else { return };
        let size = window.content_size();
        if size.width <= 1 || size.height <= 1 {
            self.layout_size.set(None);
            return;
        }
        let (header, sidebar, page, panel) = self.regions(size);
        self.layout_size.set(Some(size));
        if let (Some(view), Some(bounds)) = (&self.panel_view, panel) {
            window.set_view_bounds(view, bounds);
        }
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
        for tab in &self.tabs {
            let id = tab.record.id;
            let bounds = match self.split {
                Some([left, _]) if id == left => Some(view_rect(x, y, width / 2, height)),
                Some([_, right]) if id == right => {
                    Some(view_rect(x + width / 2, y, width - width / 2, height))
                }
                _ if Some(id) == self.active_tab => Some(page),
                _ if tab.shown.get() => None,
                _ => continue,
            };
            self.layout_tab(window, tab, bounds);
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

    fn can_discard(&self, tab: &TabView) -> bool {
        Some(tab.record.id) != self.active_tab
            && !self.split.is_some_and(|pair| pair.contains(&tab.record.id))
            && tab.view.is_some()
            && tab.record.state == TabLifecycle::Background
            && tab.record.is_auto_evictable()
            && !self
                .pending_downloads
                .borrow()
                .0
                .iter()
                .any(|(id, _, _)| *id == 0)
    }

    fn write_tab_json(&self, out: &mut String, t: &TabView, tasks: bool, icon: &str) {
        use std::fmt::Write;
        let record = &t.record;
        let title = tab_title(record);
        let title = if record.profile_id == PRIVATE {
            format!("Private · {title}").into()
        } else {
            title
        };
        if tasks {
            write!(
                out,
                "{{\"id\":{},\"title\":{},\"state\":\"{:?}\",\"live\":{},\"discardable\":{}}}",
                record.id.0,
                js_str(&title),
                record.state,
                t.view.is_some(),
                self.can_discard(t)
                    && !matches!(record.url.as_str(), WELCOME_SENTINEL | NEW_TAB_URL),
            )
            .unwrap();
            return;
        }
        let glyph = match record.url.as_str() {
            NEW_TAB_URL => "plus",
            WELCOME_SENTINEL => "home",
            _ => "",
        };
        write!(out,
            "{{\"id\":{},\"title\":{},\"on\":{},\"pinned\":{},\"muted\":{},\"audioControl\":{},\"glyph\":\"{}\",\"icon\":{}}}",
            record.id.0,
            js_str(&title),
            Some(record.id) == self.active_tab,
            record.pinned,
            record.muted,
            cfg!(not(target_os = "linux")) || record.has_active_media || record.muted,
            glyph,
            icon,
        ).unwrap();
    }

    // Repeated favicons reference the first row instead of copying its data URL
    // into every tab, the cached script and the IPC message.
    fn write_visible_tabs(&self, list: &mut String) {
        use std::collections::hash_map::Entry;
        let mut icons = std::collections::HashMap::new();
        for (index, tab) in self
            .tabs
            .iter()
            .filter(|t| t.record.space_id.0 == self.active_space)
            .enumerate()
        {
            if index != 0 {
                list.push(',');
            }
            let value = tab
                .icon
                .as_deref()
                .filter(|_| self.settings.tab_icons == "site")
                .map(|icon| match icons.entry(icon) {
                    Entry::Occupied(first) => usize::to_string(first.get()),
                    Entry::Vacant(first) => {
                        first.insert(index);
                        js_str(icon)
                    }
                });
            self.write_tab_json(list, tab, false, value.as_deref().unwrap_or("null"));
        }
    }

    #[cfg(target_os = "linux")]
    fn sync_load_button(&self) {
        use webkit2gtk::WebViewExt;
        use wry::WebViewExtUnix;
        let Some(bar) = self.topbar.as_ref().filter(|_| self.topbar_ready) else {
            return;
        };
        let loading = self
            .active_record()
            .filter(|tab| !tab.local_start)
            .and_then(|tab| tab.view.as_ref())
            .is_some_and(|view| view.webview().is_loading());
        if self.showing_stop.replace(loading) != loading {
            let _ = bar.evaluate_script(if loading {
                "setLoading(true)"
            } else {
                "setLoading(false)"
            });
        }
    }

    fn sync_chrome(&self) {
        #[cfg(target_os = "linux")]
        self.sync_load_button();
        let theme = if self.theme_dark { "dark" } else { "light" };
        let icons = self.settings.tab_icons == "site";
        if !self.topbar_ready && !self.sidebar_ready && !self.panel_ready {
            return;
        }
        let active = self.active_record();
        let address = active.map_or("", |t| address_display(&t.record.url));
        let private = active.is_some_and(|t| t.record.profile_id == PRIVATE);
        #[cfg(target_os = "linux")]
        let (back, forward) =
            active
                .and_then(|tab| tab.view.as_ref())
                .map_or((false, false), |view| {
                    (
                        view.can_go_back().unwrap_or(false),
                        view.can_go_forward().unwrap_or(false),
                    )
                });
        // ponytail: keep controls usable until non-GTK adapters observe same-document history.
        #[cfg(not(target_os = "linux"))]
        let (back, forward) = (active.is_some(), active.is_some());
        let (panel, panel_data) = match self.panel {
            Some(Panel::Menu) => ("menu", serde_json::json!({
                "zoom":self.settings.zoom,
                "capture":cfg!(target_os="linux"), "status":self.tool_status,
                "find":cfg!(target_os="linux"),
                "split":self.split.is_some(), "strip":self.uses_tabstrip(),
                "reopen":self.closed.iter().any(|(space,_)| *space == self.active_space),
                "pinned":active.is_some_and(|t| t.record.pinned),
                "translate":translation_page(address).is_some(),
            }).to_string()),
            Some(Panel::Translate) => ("translate", serde_json::json!({
                "host":translation_page(address).and_then(|u|u.host_str().map(str::to_owned)),
                "language":self.settings.language, "private":private, "status":self.tool_status,
            }).to_string()),
            Some(Panel::Settings) => ("settings", serde_json::json!({
                "engine": self.settings.search_engine, "icons": self.settings.tab_icons,
                "section":self.settings_section, "history":self.settings.remember_history,
                "site":active.filter(|_| !private).and_then(|t|favicon_origin(&t.record.url)),
                "blockedPopups":self.settings.blocked_popups,
                "blockedCapture":self.settings.blocked_capture,
                "layout": self.settings.layout, "controls": self.settings.controls,
                "updates": self.settings.update_check, "active":self.active_space, "spaces":self.spaces,
                "startup":self.settings.startup, "language":self.settings.language, "zoom":self.settings.zoom,
                "version":current_version(), "folder":downloads_dir().display().to_string(),
                "memorySaver":cfg!(target_os="linux").then_some(self.settings.memory_saver)
            }).to_string()),
            Some(Panel::History) => ("history", serde_json::json!({"items":self.history,"enabled":self.settings.remember_history}).to_string()),
            Some(Panel::Bookmarks) => ("bookmarks", serde_json::json!({
                "items":self.bookmarks.as_deref().unwrap_or_default(), "error":self.library_error, "locked":self.bookmarks.is_none(),
                "current":active.filter(|_| !private).and_then(|t|page_link(&t.record)).map(|p|p.url),
            }).to_string()),
            #[cfg(target_os="linux")]
            Some(Panel::Find) => ("find", String::new()),
            Some(Panel::Adblock) => {
                let rules = adblock::rules();
                let host = active
                    .and_then(|t| web_url(&t.record.url))
                    .and_then(|url| url.host_str().map(str::to_owned));
                #[cfg(target_os = "windows")]
                let mode = format!("Brave adblock-rust · {} domain rules via WebView2.", rules.host_count);
                #[cfg(not(target_os = "windows"))]
                let mode = {
                    let site = active.map_or(0, |t| rules.selectors(&t.record.url).len());
                    #[cfg(target_os = "linux")]
                    let network = if self.network_filter.is_some() { "WebKit blocks selected third-party ad and tracking requests." } else { "Network filter unavailable." };
                    #[cfg(not(target_os = "linux"))]
                    let network = "Network requests are not blocked.";
                    format!("Brave adblock-rust · {network} Cosmetic selectors: {site}.")
                };
                ("adblock", format!("{},{}", js_str(host.as_deref().unwrap_or("Internal page")), js_str(&mode)))
            }
            Some(Panel::Downloads) => (
                "downloads",
                self.downloads
                    .iter().rev()
                    .map(|d| {
                        serde_json::json!({
                            "id":d.id, "label":d.label, "detail":!d.detail.is_empty(), "status":d.status, "kind":d.kind
                        }).to_string()
                    })
                    .collect::<Vec<_>>()
                    .join(","),
            ),
            Some(Panel::Extensions) => ("extensions", ext_items_json(&self.extensions_list)),
            Some(Panel::Tasks) => {
                let mut rows = String::new();
                for tab in &self.tabs {
                    if !rows.is_empty() { rows.push(','); }
                    self.write_tab_json(&mut rows, tab, true, "null");
                }
                ("tasks", rows)
            }
            None => ("", String::new()),
        };
        let controls = match self.settings.controls.as_str() {
            "macos" => "macos",
            "windows" => "windows",
            _ => default_controls(),
        };
        let tabstrip = self.uses_tabstrip();
        let fullscreen = self
            .window
            .as_ref()
            .is_some_and(PlatformWindow::is_fullscreen);
        use std::fmt::Write;
        let mut scripts = self.chrome_scripts.borrow_mut();
        if let Some(view) = self.topbar.as_ref().filter(|_| self.topbar_ready) {
            let maximized = self
                .window
                .as_ref()
                .is_some_and(PlatformWindow::is_maximized);
            let mut top = format!("updateToolbar('{theme}', '{controls}', {tabstrip}, {}, {icons}, {}, {fullscreen}, {maximized}, {back}, {forward}, '{panel}', [",
                self.tabstrip_height(), js_str(address));
            if tabstrip {
                self.write_visible_tabs(&mut top);
            }
            write!(
                top,
                "], {}, {}, {}, {private})",
                js_str(self.update_version.as_deref().unwrap_or("")),
                self.downloads.len(),
                self.extensions_list.len()
            )
            .unwrap();
            if scripts.0 != top {
                let _ = view.evaluate_script(&top);
                scripts.0 = top;
            }
        }
        if let Some(view) = self.sidebar.as_ref().filter(|_| self.sidebar_ready) {
            if !self.sidebar_shown.get() {
                // Release hidden rows (including private titles and decoded icons) once.
                if !scripts.1.is_empty() {
                    let _ = view.evaluate_script("updateSidebar('', false, false, [], [])");
                    scripts.1 = String::new();
                }
            } else {
                let mut side = format!(
                    "updateSidebar('{theme}', {}, {icons}, [",
                    self.sidebar_mode == SidebarMode::Icons
                );
                for (index, space) in self.spaces.iter().enumerate() {
                    if index != 0 {
                        side.push(',');
                    }
                    write!(
                        side,
                        "{{id:{},name:{},color:{},on:{}}}",
                        space.id,
                        js_str(&space.name),
                        js_str(&space.color),
                        space.id == self.active_space
                    )
                    .unwrap();
                }
                side.push_str("], [");
                self.write_visible_tabs(&mut side);
                side.push_str("])");
                if scripts.1 != side {
                    let _ = view.evaluate_script(&side);
                    scripts.1 = side;
                }
            }
        }
        if self.panel_ready {
            if let Some(view) = &self.panel_view {
                let message = if self.panel == Some(Panel::Downloads) {
                    self.magnet_error.unwrap_or("")
                } else {
                    &self.ext_status
                };
                let tools = format!(
                    "updatePanel('{theme}', '{panel}', [{panel_data}], {}, {fullscreen})",
                    js_str(message)
                );
                if scripts.2 != tools {
                    let _ = view.evaluate_script(&tools);
                    scripts.2 = tools;
                }
            }
        }
    }

    fn focus_address(&mut self) {
        if !self.topbar_ready {
            self.focus_address_pending = true;
        } else if let (Some(window), Some(view)) = (&self.window, &self.topbar) {
            self.focus_address_pending = false;
            let _ = view.evaluate_script("focusAddress()");
            window.focus_view(view);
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

    fn cache_icon(&mut self, origin: String, icon: Rc<str>) {
        if self.favicon_cache.len() >= 128 && !self.favicon_cache.contains_key(&origin) {
            if let Some(key) = self.favicon_cache.keys().next().cloned() {
                self.favicon_cache.remove(&key);
            }
        }
        for tab in &mut self.tabs {
            if tab.record.profile_id != PRIVATE
                && tab.icon.is_none()
                && favicon_origin(&tab.record.url).as_ref() == Some(&origin)
            {
                tab.icon = Some(icon.clone());
            }
        }
        self.favicon_cache.insert(origin, icon);
    }

    fn remember_page(&mut self, tab_id: u64, url: &str) {
        if !self.settings.remember_history {
            return;
        }
        let Some(link) = self
            .tabs
            .iter()
            .find(|t| {
                t.record.id.0 == tab_id && t.record.profile_id != PRIVATE && t.record.url == url
            })
            .and_then(|t| page_link(&t.record))
        else {
            return;
        };
        self.history.retain(|p| p.url != url);
        self.history.insert(0, link);
        self.history.truncate(100);
        if self.panel == Some(Panel::History) {
            self.sync_chrome();
        }
    }

    // Keep the encrypted library off the startup path, including private launches.
    fn load_bookmarks(&mut self) {
        if self.bookmarks.is_some() {
            return;
        }
        match read_bookmarks() {
            Ok(items) => {
                self.bookmarks = Some(items);
                self.library_error = "";
            }
            Err(err) => {
                eprintln!("[ruzt] reading bookmarks: {err}");
                self.library_error = "Cannot read bookmarks. The original file was not changed.";
            }
        }
    }

    fn edit_bookmark(&mut self, remove: Option<String>) {
        self.load_bookmarks();
        let Some(items) = self.bookmarks.as_mut() else {
            return;
        };
        self.library_error = "";
        let removed = if let Some(url) = remove {
            let Some(index) = items.iter().position(|p| p.url == url) else {
                return;
            };
            Some((index, items.remove(index)))
        } else {
            let Some(page) = self
                .tabs
                .iter()
                .find(|t| Some(t.record.id) == self.active_tab)
                .filter(|t| t.record.profile_id != PRIVATE)
                .and_then(|t| page_link(&t.record))
            else {
                return;
            };
            if items.iter().any(|p| p.url == page.url) {
                return;
            }
            items.insert(0, page);
            None
        };
        if let Err(err) = save_bookmarks(items) {
            if let Some((index, link)) = removed {
                items.insert(index, link);
            } else {
                items.remove(0);
            }
            eprintln!("[ruzt] saving bookmarks: {err}");
            self.library_error = "Could not save bookmarks. No changes were made.";
        }
    }

    fn record_navigation(&mut self, tab_id: u64, mut url: String, same_document: bool) {
        // Welcome and the local error document are loaded without an engine URL.
        if url.is_empty() || url == "about:blank" {
            return;
        }
        if url == NEW_TAB_DOCUMENT {
            url = NEW_TAB_URL.to_string();
        }
        if self.panel == Some(Panel::Translate)
            && self.active_tab == Some(TabId(tab_id))
            && self.active_record().is_some_and(|t| t.record.url != url)
        {
            self.toggle_panel(None);
        }
        let Some(tab) = self.tabs.iter_mut().find(|t| t.record.id.0 == tab_id) else {
            return;
        };
        #[cfg(target_os = "linux")]
        {
            if tab.view.is_none() {
                return;
            }
            tab.idle_checked.set(false);
            tab.visibility_epoch
                .set(tab.visibility_epoch.get().wrapping_add(1));
        }
        let origin = favicon_origin(&url);
        let changed_origin = favicon_origin(&tab.record.url) != origin;
        if changed_origin {
            tab.update_capture(&self.settings, origin.as_deref());
        }
        if changed_origin || !same_document && tab.icon.is_none() {
            tab.icon = None;
            if let Some(origin) = origin.filter(|_| tab.record.profile_id != PRIVATE) {
                if let Some(cached) = self.favicon_cache.get(&origin) {
                    tab.icon = Some(cached.clone());
                }
                // WebKitGTK already requests /favicon.ico and reports decoded icons.
                #[cfg(not(target_os = "linux"))]
                if let Some(proxy) = self.proxy.as_ref().filter(|_| tab.icon.is_none()) {
                    if self.favicon_pending.len() < 8 && self.favicon_pending.insert(origin.clone())
                    {
                        spawn_favicon_fetch(proxy.clone(), origin);
                    }
                }
            }
        }
        #[cfg(target_os = "linux")]
        if !same_document && std::mem::take(&mut tab.load_failed) {
            tab.record.title.clear();
        }
        if changed_origin || !same_document && tab.record.url != url {
            tab.record.title.clear();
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
            rows.push((site.to_string(), format!("https://{site}/"), "Visit"));
        }
        if self
            .active_record()
            .is_some_and(|t| t.record.profile_id == PRIVATE)
        {
            return rows;
        }
        for tab in self.tabs.iter().rev().filter(|t| {
            t.record.profile_id != PRIVATE
                && t.record.space_id.0 == self.active_space
                && Some(t.record.id) != self.active_tab
        }) {
            let url = &tab.record.url;
            if !library_url(url) || rows.iter().any(|(_, found, _)| found == url) {
                continue;
            }
            if url.to_lowercase().contains(&q) || tab.record.title.to_lowercase().contains(&q) {
                rows.push((tab_title(&tab.record).into_owned(), url.clone(), "Visit"));
                if rows.len() == 5 {
                    break;
                }
            }
        }
        rows
    }
    fn toggle_panel(&mut self, panel: Option<Panel>) {
        let Some(window) = &self.window else { return };
        #[cfg(target_os = "linux")]
        if self.panel == Some(Panel::Find) {
            use webkit2gtk::{FindControllerExt, WebViewExt};
            use wry::WebViewExtUnix;
            if let Some(controller) = self
                .active_view()
                .and_then(|v| v.webview().find_controller())
            {
                controller.search_finish();
            }
        }
        if panel == Some(Panel::Settings) {
            self.peek_view = None;
            self.peek_tab = None;
        }
        self.panel = if self.panel == panel { None } else { panel };
        // WebKitGTK can retain a context after its widget is dropped. Reuse
        // one lazy tools view instead of creating another after every idle.
        if self.panel.is_some() && self.panel_view.is_none() {
            let bounds = self
                .regions(window.content_size())
                .3
                .unwrap_or_else(|| view_rect(0, 0, 1, 1));
            match self.build_chrome(PANEL_HTML, false, bounds) {
                Ok(view) => self.panel_view = Some(view),
                Err(err) => {
                    self.panel = None;
                    eprintln!("[ruzt] cannot open tools: {err}");
                    return;
                }
            }
        }
        // GTK ignores size allocations on hidden widgets. Show the reused
        // settings view before shrinking it back to the narrow tools panel.
        if let Some(view) = &self.panel_view {
            let _ = view.set_visible(self.panel.is_some());
        }
        self.layout_all();
        // Give the native view focus before its document selects the input.
        if let Some(view) = &self.panel_view {
            if self.panel.is_some() && self.panel_ready {
                window.focus_view(view);
            }
        }
        self.sync_chrome();
        if self.panel.is_none() {
            if let Some(view) = &self.topbar {
                window.focus_view(view);
                let _ = view.evaluate_script("focusPanelButton()");
            }
        }
    }

    fn persist_settings(&self) {
        if let Err(err) = save_settings(&self.settings) {
            eprintln!("[ruzt] failed to save settings: {err}");
        }
    }

    /// Tab activation must replace the address text even when the user
    /// has unsubmitted edits: otherwise the previous tab's URL stays
    /// shown (and Enter would navigate the new tab to it). Typing in
    /// the active tab is still protected by the dirty flag in JS for
    /// ordinary load/title syncs.
    fn force_active_address(&self) {
        if !self.topbar_ready {
            return;
        }
        if let (Some(topbar), Some(active)) = (
            &self.topbar,
            self.active_tab
                .and_then(|id| self.tabs.iter().find(|t| t.record.id == id)),
        ) {
            let _ = topbar.evaluate_script(&format!(
                "activateAddress({}, {})",
                active.record.id.0,
                js_str(address_display(&active.record.url))
            ));
        }
    }

    #[cfg(target_os = "linux")]
    fn sync_new_tab_theme(&self, tab: &TabView) {
        let Some(view) = &tab.view else { return };
        if tab.local_start || view.url().as_deref().ok() == Some(NEW_TAB_DOCUMENT) {
            // WebKit's media query may disagree with the desktop portal.
            let media = if self.theme_dark { "all" } else { "not all" };
            let _ = view.evaluate_script(&format!(
                "if (location.href === '{}' || location.href === 'about:blank') {{
                    const sheet = document.getElementById('night');
                    if (sheet && sheet.media !== '{media}') sheet.media = '{media}';
                }}",
                NEW_TAB_DOCUMENT
            ));
        }
    }

    // A blank tab can share the trusted UI process, never its IPC commands.
    // It cannot navigate: the first address gets a separate site view below.
    #[cfg(target_os = "linux")]
    fn create_start_view(&mut self, idx: usize) -> Result<(), Box<dyn std::error::Error>> {
        use gtk::prelude::WidgetExt;
        use webkit2gtk::{
            HardwareAccelerationPolicy, SettingsExt, UserContentManagerExt, WebViewExt,
        };
        use wry::{WebViewBuilderExtUnix, WebViewExtUnix};
        let window = self.window.as_ref().expect("window before views");
        let bar = self.topbar.as_ref().expect("toolbar before tabs");
        let proxy = self.proxy.clone().expect("event loop before views");
        let tab = &mut self.tabs[idx];
        let id = tab.record.id;
        let builder = WebViewBuilder::new()
            .with_related_view(bar.webview())
            .with_incognito(true)
            .with_visible(false)
            .with_focused(false)
            .with_navigation_handler(|url| url == "about:blank")
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_permission_handler(|_| wry::PermissionResponse::Deny);
        let view = window.build_view(builder, view_rect(0, 0, 1, 1))?;
        let raw = view.webview();
        if let Some(settings) = WebViewExt::settings(&raw) {
            settings.set_enable_page_cache(false);
            settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Never);
        }
        let manager = raw
            .user_content_manager()
            .ok_or(wry::Error::InitScriptError)?;
        let search = proxy.clone();
        manager.connect_script_message_received(Some("ipc"), move |_, message| {
            if let Some(value) = message.js_value() {
                let text = value.to_string();
                if text == "prepare" {
                    let _ = search.send_event(UserEvent::PrepareSite);
                } else if let Some(input) = text.strip_prefix("submit:").filter(|s| s.len() <= 8192)
                {
                    let _ = search.send_event(UserEvent::NewTabSearch(id.0, input.to_owned()));
                }
            }
        });
        if !manager.register_script_message_handler("ipc") {
            return Err(wry::Error::InitScriptError.into());
        }
        let ready = proxy.clone();
        raw.connect_load_changed(move |_, event| {
            if event == webkit2gtk::LoadEvent::Finished {
                let _ = ready.send_event(UserEvent::PageFinished(id.0, NEW_TAB_DOCUMENT.into()));
            }
        });
        raw.connect_focus_in_event(move |_, _| {
            let _ = proxy.send_event(UserEvent::FocusPane(id));
            gtk::glib::Propagation::Proceed
        });
        if self.settings.zoom != 100 {
            view.zoom(self.settings.zoom.clamp(50, 200) as f64 / 100.0)?;
        }
        view.load_html(
            &NEW_TAB_HTML
                .replace(
                    "(prefers-color-scheme: dark)",
                    if self.theme_dark { "all" } else { "not all" },
                )
                .replace("__CRAB__", CRAB)
                .replace("__SEARCH_KEY__", "submit:"),
        )?;
        tab.record
            .attach_renderer(RendererHandle(self.next_handle), now_s())?;
        self.next_handle += 1;
        tab.local_start = true;
        tab.shown.set(false);
        tab.view = Some(view);
        Ok(())
    }

    fn create_tab_view(&mut self, idx: usize, url: &str) -> Result<(), Box<dyn std::error::Error>> {
        #[cfg(target_os = "linux")]
        if url == NEW_TAB_URL
            && self.tabs[idx].saved_navigation.is_none()
            && self.tabs[idx].record.profile_id != PRIVATE
        {
            return self.create_start_view(idx);
        }
        self.build_site_view(idx, url, false)
    }

    fn build_site_view(
        &mut self,
        idx: usize,
        url: &str,
        _prepare: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let window = self.window.as_ref().expect("window before views");
        let proxy = self
            .proxy
            .clone()
            .expect("event loop proxy set in resumed()");
        let tab_id = self.tabs[idx].record.id.0;
        let private = self.tabs[idx].record.profile_id == PRIVATE;
        use base64::Engine as _;
        let mut bytes = [0; 24];
        getrandom::fill(&mut bytes).map_err(std::io::Error::other)?;
        let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
        let search_key = format!("search:{token}:");
        let icon_key = format!("icon:{token}:");
        let page = self.regions(window.content_size()).2;
        #[cfg(target_os = "linux")]
        let page = if _prepare {
            let size = page.size.to_logical::<i32>(1.0);
            view_rect(-size.width, 0, size.width, size.height)
        } else {
            page
        };
        #[cfg(target_os = "linux")]
        let mut new_context = None;
        #[cfg(target_os = "linux")]
        let builder = if private {
            tab_builder(WebViewBuilder::new(), &search_key)
        } else {
            match &mut self.tab_context {
                Some(context) => WebViewBuilder::new_with_web_context(context).with_id(&search_key),
                None => tab_builder(
                    WebViewBuilder::new_with_web_context(
                        new_context.insert(wry::WebContext::default()),
                    ),
                    &search_key,
                ),
            }
        };
        #[cfg(target_os = "windows")]
        let mut private_context;
        #[cfg(target_os = "windows")]
        let builder = tab_builder(
            if private {
                private_context =
                    wry::WebContext::new(Some(config_dir_path().join("private-webview")));
                WebViewBuilder::new_with_web_context(&mut private_context)
            } else {
                WebViewBuilder::new()
            },
            &search_key,
        );
        #[cfg(target_os = "macos")]
        let builder = tab_builder(WebViewBuilder::new(), &search_key);
        self.tabs[idx].update_capture(&self.settings, favicon_origin(url).as_deref());
        let blocked = self.tabs[idx].block_capture.clone();
        let builder = builder
            .with_incognito(private)
            .with_permission_handler(move |kind| {
                if matches!(
                    kind,
                    wry::PermissionKind::Camera | wry::PermissionKind::Microphone
                ) && blocked.load(std::sync::atomic::Ordering::Relaxed)
                {
                    wry::PermissionResponse::Deny
                } else {
                    wry::PermissionResponse::Default
                }
            });
        // wry 0.57's GTK IPC callback owns its WebView through the content
        // manager. Register a body-only callback below so closed tabs can die.
        #[cfg(target_os = "linux")]
        let builder = builder.with_initialization_script(
            "Object.defineProperty(window,'ipc',{value:Object.freeze({postMessage:x=>window.webkit.messageHandlers.ipc.postMessage(x)})})",
        );
        let builder = builder
            .with_visible(false)
            .with_focused(false)
            .with_document_title_changed_handler({
                let proxy = proxy.clone();
                move |title: String| {
                    let _ = proxy.send_event(UserEvent::PageTitle { tab_id, title });
                }
            })
            .with_new_window_req_handler({
                let proxy = proxy.clone();
                move |u, _features| {
                    if web_url(&u).is_some() || u == "about:blank" {
                        let _ = proxy.send_event(UserEvent::Popup(
                            tab_id,
                            (u != "about:blank").then_some(u),
                        ));
                    }
                    wry::NewWindowResponse::Deny
                }
            });
        #[cfg(not(target_os = "linux"))]
        let mut builder = builder
            .with_download_started_handler({
                let proxy = proxy.clone();
                let pending = self.pending_downloads.clone();
                move |url, path| {
                    let mut pending = pending.borrow_mut();
                    *path = unique_download_path(&downloads_dir(), path, &pending);
                    pending.0.push((tab_id, url, path.clone()));
                    let _ = proxy.send_event(UserEvent::DownloadStarted {
                        tab_id,
                        path: path.display().to_string(),
                    });
                    true
                }
            })
            .with_download_completed_handler({
                let proxy = proxy.clone();
                let pending = self.pending_downloads.clone();
                move |url, path, success| {
                    if let Some(dest) = pending.borrow_mut().finish(tab_id, &url, path.as_deref()) {
                        let _ = proxy.send_event(UserEvent::DownloadFinished {
                            tab_id,
                            path: dest.display().to_string(),
                            success,
                        });
                    }
                }
            });
        #[cfg(target_os = "linux")]
        let mut builder = builder.with_background_color(chrome_background(self.theme_dark));
        #[cfg(not(target_os = "linux"))]
        {
            let load_proxy = proxy.clone();
            builder = builder.with_on_page_load_handler(move |event, url| {
                let _ = load_proxy.send_event(match event {
                    wry::PageLoadEvent::Started => UserEvent::NavigateMain { tab_id, url },
                    wry::PageLoadEvent::Finished => UserEvent::PageFinished(tab_id, url),
                });
            });
        }
        // Only the bundled welcome document receives this capability.
        let welcome_key = if url == WELCOME_SENTINEL {
            use base64::Engine as _;
            let mut random = [0; 16];
            getrandom::fill(&mut random).map_err(std::io::Error::other)?;
            let key = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(random) + ":";
            let state = serde_json::json!({
                "key": key,
                "start": self.settings.search_engine,
                "layout": self.settings.layout,
                "icons": self.settings.tab_icons,
                "controls": self.settings.controls,
            });
            let state = state.to_string().replace('<', "\\u003c");
            builder = builder.with_html(
                WELCOME_HTML
                    .replace("__CRAB__", CRAB)
                    .replace("__WELCOME_STATE__", &state),
            );
            Some(key)
        } else {
            #[cfg(not(target_os = "linux"))]
            {
                if !private {
                    builder = builder.with_url(tab_document(url));
                }
            }
            None
        };
        #[cfg(target_os = "windows")]
        let bridges = std::collections::HashMap::<String, String>::new();
        #[cfg(not(target_os = "windows"))]
        let mut bridges = std::collections::HashMap::new();
        #[cfg(not(target_os = "windows"))]
        for ext in self.extensions_list.iter().filter(|_| !private) {
            use base64::Engine as _;
            let mut bytes = [0; 24];
            getrandom::fill(&mut bytes).map_err(std::io::Error::other)?;
            let key = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
            for script in extensions::injected_scripts(ext, &key) {
                builder = builder.with_initialization_script(script);
                bridges.insert(key.clone(), ext.dir_name.clone());
            }
        }
        builder = builder.with_initialization_script(
            include_str!("../assets/favicon.js").replace("__ICON_KEY__", &icon_key),
        );
        let ipc_proxy = proxy.clone();
        let search_key = search_key.clone();
        let handle_message = move |body: &str| {
            if let Some(input) = body
                .strip_prefix(&search_key)
                .filter(|input| input.len() <= 8192)
            {
                let _ = ipc_proxy.send_event(UserEvent::NewTabSearch(tab_id, input.to_owned()));
            } else if let Some(action) = welcome_key.as_ref().and_then(|key| body.strip_prefix(key))
            {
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
            } else if let Some(data) = body.strip_prefix(&icon_key).filter(|v| v.len() <= 16384) {
                if let Ok((url, icon)) = serde_json::from_str::<(String, String)>(data) {
                    let _ = ipc_proxy.send_event(UserEvent::DocumentIcon { tab_id, url, icon });
                }
            } else if let Some((key, rest)) = body.split_once(':') {
                if let Some(extension) = bridges.get(key) {
                    let _ = ipc_proxy.send_event(UserEvent::ExtMessage {
                        tab_id,
                        extension: extension.clone(),
                        body: rest.to_string(),
                    });
                }
            }
        };
        #[cfg(not(target_os = "linux"))]
        let builder = builder.with_ipc_handler(move |req| handle_message(req.body()));
        #[cfg(target_os = "windows")]
        let builder = if private {
            builder
        } else {
            extensions::apply_extension_config(builder)
        };
        let view = window.build_view(builder, page)?;
        if self.settings.zoom != 100 {
            view.zoom(self.settings.zoom.clamp(50, 200) as f64 / 100.0)?;
        }
        #[cfg(target_os = "windows")]
        connect_windows_shortcuts(&view, proxy.clone());
        #[cfg(target_os = "windows")]
        adblock::apply_windows(&view);
        #[cfg(not(target_os = "linux"))]
        if private {
            #[cfg(target_os = "windows")]
            {
                use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_13;
                use windows::core::Interface;
                use wry::WebViewExtWindows;
                let mut enabled = Default::default();
                // Older WebView2 controllers may ignore InPrivate. Check before loading any URL.
                unsafe {
                    view.webview()
                        .cast::<ICoreWebView2_13>()?
                        .Profile()?
                        .IsInPrivateModeEnabled(&mut enabled)?;
                }
                if !enabled.as_bool() {
                    return Err("InPrivate unavailable".into());
                }
            }
            view.load_url(tab_document(url))?;
        }
        // WebKitGTK reports TLS and provisional load failures separately.
        #[cfg(target_os = "linux")]
        {
            use gtk::prelude::*;
            use webkit2gtk::{UserContentManagerExt, WebViewExt as _};
            use wry::WebViewExtUnix;
            let raw = view.webview();
            if !self.history_cache {
                set_history_cache(&view, false);
            }
            let manager = raw
                .user_content_manager()
                .ok_or(wry::Error::InitScriptError)?;
            if let Some(filter) = &self.network_filter {
                filter.install(&manager);
            }
            if !private {
                manager.add_script(&webkit2gtk::UserScript::for_world(
                    "window.ruztUntouched = true; for (const type of ['input','pointerdown','drop','submit','scroll']) addEventListener(type, () => { window.ruztUntouched = false; }, {capture:true, once:true}); addEventListener('keydown', e => { if (!['Control','Shift','Alt','Meta'].includes(e.key)) window.ruztUntouched = false; }, true);",
                    webkit2gtk::UserContentInjectedFrames::TopFrame,
                    webkit2gtk::UserScriptInjectionTime::Start,
                    "ruzt-idle", &["https://*/*", "http://*/*"], &[],
                ));
            }
            manager.connect_script_message_received(Some("ipc"), move |_, message| {
                if let Some(value) = message.js_value() {
                    handle_message(&value.to_string());
                }
            });
            if !manager.register_script_message_handler("ipc") {
                return Err(wry::Error::InitScriptError.into());
            }
            if let Some(controller) = raw.find_controller() {
                use webkit2gtk::FindControllerExt;
                let found = proxy.clone();
                controller.connect_found_text(move |_, n| {
                    let _ = found.send_event(UserEvent::Matches(tab_id, n));
                });
                let failed = proxy.clone();
                controller.connect_failed_to_find_text(move |_| {
                    let _ = failed.send_event(UserEvent::Matches(tab_id, 0));
                });
            }
            raw.set_is_muted(self.tabs[idx].record.muted);
            raw.set_widget_name(&tab_id.to_string());
            let context = raw.context().ok_or(wry::Error::InitScriptError)?;
            if private {
                if !raw.is_ephemeral() {
                    return Err("Private WebKit storage unavailable".into());
                }
                detach_wry_downloads(&context, None);
                connect_downloads(&context, self.pending_downloads.clone(), proxy.clone());
            } else {
                detach_wry_downloads(&context, self.download_handler.as_ref());
            }
            if let Some(profile) = new_context {
                self.tab_context = Some(profile);
                use webkit2gtk::WebContextExt;
                self.download_handler = Some(connect_downloads(
                    &context,
                    self.pending_downloads.clone(),
                    proxy.clone(),
                ));
                let cache = gtk::glib::user_cache_dir().join("ruzt/favicons");
                if let Some(path) = cache.to_str() {
                    context.set_favicon_database_directory(Some(path));
                }
            }
            let icon_proxy = proxy.clone();
            raw.connect_favicon_notify(move |view| {
                let (Some(uri), Some(surface)) = (view.uri(), view.favicon()) else {
                    return;
                };
                let Ok(image) = gtk::cairo::ImageSurface::try_from(surface) else {
                    return;
                };
                let (w, h) = (image.width(), image.height());
                if !(1..=512).contains(&w) || !(1..=512).contains(&h) {
                    return;
                }
                let Some(tile) = gtk::gdk::pixbuf_get_from_surface(&image, 0, 0, w, h)
                    .and_then(|p| p.scale_simple(32, 32, gtk::gdk_pixbuf::InterpType::Bilinear))
                else {
                    return;
                };
                if let Ok(bytes) = tile.save_to_bufferv("png", &[]) {
                    let icon = format!(
                        "data:image/png;base64,{}",
                        base64::engine::general_purpose::STANDARD.encode(bytes)
                    );
                    let _ = icon_proxy.send_event(UserEvent::DocumentIcon {
                        tab_id,
                        url: uri.to_string(),
                        icon,
                    });
                }
            });
            let audio_proxy = proxy.clone();
            raw.connect_is_playing_audio_notify(move |view| {
                let _ = audio_proxy.send_event(UserEvent::TabAudioChanged {
                    tab_id,
                    playing: view.is_playing_audio(),
                });
            });
            let focus_proxy = proxy.clone();
            raw.connect_focus_in_event(move |_, _| {
                let _ = focus_proxy.send_event(UserEvent::FocusPane(TabId(tab_id)));
                gtk::glib::Propagation::Proceed
            });
            use webkit2gtk::LoadEvent;
            let provisional = std::rc::Rc::new(Cell::new(false));
            let history_proxy = proxy.clone();
            let loading = provisional.clone();
            raw.connect_uri_notify(move |_| {
                if !loading.get() {
                    let _ = history_proxy.send_event(UserEvent::HistoryAddressChanged(tab_id));
                }
            });
            if let Some(history) = raw.back_forward_list() {
                // Back within a document can update history with is-loading set.
                let history_proxy = proxy.clone();
                let loading = provisional.clone();
                history.connect_local("changed", false, move |_| {
                    if !loading.get() {
                        let _ = history_proxy.send_event(UserEvent::HistoryAddressChanged(tab_id));
                    }
                    None
                });
            }
            let initial = Cell::new(true);
            let load_proxy = proxy.clone();
            let destination = Rc::new(Cell::new(
                (self.tabs[idx].local_start && !_prepare).then(|| url.to_owned()),
            ));
            let first_address = destination.clone();
            raw.connect_load_changed(move |view, event| match event {
                LoadEvent::Started => {
                    provisional.set(true);
                    let _ = load_proxy.send_event(UserEvent::LoadingChanged(tab_id));
                }
                LoadEvent::Committed => {
                    provisional.set(false);
                    if initial.replace(false) {
                        // Only tint the initial empty surface, not web content.
                        view.set_background_color(&gtk::gdk::RGBA::new(1.0, 1.0, 1.0, 1.0));
                    }
                    if let Some(uri) = view.uri() {
                        let _ = load_proxy.send_event(UserEvent::NavigateMain {
                            tab_id,
                            url: uri.to_string(),
                        });
                    }
                }
                LoadEvent::Finished => {
                    provisional.set(false);
                    if let Some(address) = first_address.take() {
                        if view.uri().as_deref() == Some(NEW_TAB_DOCUMENT) {
                            view.load_uri(&address);
                            return;
                        }
                    }
                    if let Some(uri) = view.uri() {
                        let _ =
                            load_proxy.send_event(UserEvent::PageFinished(tab_id, uri.to_string()));
                    }
                    let _ = load_proxy.send_event(UserEvent::HistoryAddressChanged(tab_id));
                }
                _ => {}
            });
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
            if let Some(state) = self.tabs[idx].saved_navigation.as_ref() {
                use webkit2gtk::BackForwardListExt;
                raw.restore_session_state(state);
                let item = raw
                    .back_forward_list()
                    .and_then(|list| list.current_item())
                    .ok_or("Cannot restore tab navigation")?;
                raw.go_to_back_forward_list_item(&item);
                self.tabs[idx].saved_navigation = None;
            } else if self.tabs[idx].local_start {
                // Allocate the native surface while typing. Keep it hidden and
                // load only the local Back entry until the user submits.
                if _prepare {
                    raw.set_sensitive(false);
                    view.set_visible(true)?;
                }
                view.load_url(NEW_TAB_DOCUMENT)?;
                if _prepare {
                    self.prepared = Some(PreparedSite {
                        tab: TabId(tab_id),
                        view,
                        started: Instant::now(),
                        destination,
                    });
                    return Ok(());
                }
            } else if url != WELCOME_SENTINEL {
                // Install error handlers before starting the first request.
                view.load_url(tab_document(url))?;
            }
        }
        self.attach_site(idx, view)
    }

    fn attach_site(&mut self, idx: usize, view: WebView) -> Result<(), Box<dyn std::error::Error>> {
        let handle = RendererHandle(self.next_handle);
        self.next_handle += 1;
        let tab = &mut self.tabs[idx];
        tab.record.attach_renderer(handle, now_s())?;
        #[cfg(target_os = "linux")]
        {
            use webkit2gtk::WebViewExt;
            use wry::WebViewExtUnix;
            let proxy = self.proxy.clone().expect("event loop before views");
            let id = tab.record.id;
            view.webview().connect_web_process_terminated(move |_, _| {
                let _ = proxy.send_event(UserEvent::RendererStopped(id, handle));
            });
        }
        #[cfg(target_os = "linux")]
        if std::mem::take(&mut tab.local_start) {
            tab.record.mark_active(now_s())?;
        }
        tab.shown.set(false);
        tab.view = Some(view);
        Ok(())
    }

    fn add_tab(&mut self, url: Option<String>) -> Result<(), Box<dyn std::error::Error>> {
        self.open_tab(url, ProfileId(1))
    }

    fn open_tab(
        &mut self,
        url: Option<String>,
        profile: ProfileId,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let profile = if self.private_window {
            PRIVATE
        } else {
            profile
        };
        let previous = self.active_tab;
        let id = TabId(self.next_tab_id);
        self.next_tab_id += 1;
        let start = url.unwrap_or_else(|| NEW_TAB_URL.to_string());
        self.tabs.push(TabView {
            block_capture: Default::default(),
            record: TabRecord::new_saved(
                id,
                profile,
                SpaceId(self.active_space),
                start.clone(),
                now_s(),
            ),
            view: None,
            icon: None,
            shown: Cell::new(false),
            #[cfg(target_os = "linux")]
            visibility_epoch: Cell::new(0),
            #[cfg(target_os = "linux")]
            local_start: false,
            #[cfg(target_os = "linux")]
            saved_navigation: None,
            #[cfg(target_os = "linux")]
            idle_checked: Cell::new(false),
            #[cfg(target_os = "linux")]
            load_failed: false,
        });
        let idx = self.tabs.len() - 1;
        // Recreating an ephemeral store would silently lose the live login.
        self.tabs[idx].record.protected = profile == PRIVATE;
        if let Err(err) = self.create_tab_view(idx, &start) {
            self.tabs.pop();
            return Err(err);
        }
        self.close_peek();
        self.split = None;
        self.tabs[idx].record.mark_active(now_s())?;
        self.tabs[idx].record.title = match start.as_str() {
            NEW_TAB_URL => "New Tab".to_string(),
            WELCOME_SENTINEL => "Welcome to Ruzt".to_string(),
            _ => String::new(),
        };
        if let Some(prev) = previous.and_then(|id| self.tabs.iter_mut().find(|t| t.record.id == id))
        {
            prev.record.last_activity_s = now_s();
            let _ = prev.record.transition_to(TabLifecycle::Background);
        }
        #[cfg(target_os = "linux")]
        {
            self.prepared = None;
        }
        self.active_tab = Some(id);
        self.force_active_address();
        if start == NEW_TAB_URL {
            self.focus_address();
        }
        self.layout_all();
        self.sync_chrome();
        self.save_session_if_changed();
        Ok(())
    }

    fn open_setup(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if let Some(tab) = self.tabs.iter().find(|tab| {
            tab.record.space_id.0 == self.active_space && tab.record.url == WELCOME_SENTINEL
        }) {
            self.switch_tab(tab.record.id)?;
        } else {
            self.add_tab(Some(WELCOME_SENTINEL.to_string()))?;
        }
        if let (Some(window), Some(view)) = (&self.window, self.active_view()) {
            window.focus_view(view);
        }
        Ok(())
    }

    fn switch_tab(&mut self, id: TabId) -> Result<(), Box<dyn std::error::Error>> {
        let Some(idx) = self.tabs.iter().position(|t| t.record.id == id) else {
            return Ok(());
        };
        self.close_peek();
        if Some(id) == self.active_tab {
            return Ok(());
        }
        if self.panel == Some(Panel::Translate) {
            self.toggle_panel(None);
        }
        if self.tabs[idx].view.is_none() {
            // Discarded/unloaded: lazy recreation from preserved metadata.
            let url = self.tabs[idx].record.url.clone();
            self.create_tab_view(idx, &url)?;
        }
        let now = now_s();
        self.tabs[idx].record.mark_active(now)?;
        let previous = self
            .active_tab
            .and_then(|id| self.tabs.iter().position(|t| t.record.id == id));
        if let Some(prev) = previous {
            let record = &mut self.tabs[prev].record;
            record.last_activity_s = now;
            let _ = record.transition_to(TabLifecycle::Background);
        }
        self.active_space = self.tabs[idx].record.space_id.0;
        #[cfg(target_os = "linux")]
        {
            self.prepared = None;
        }
        self.active_tab = Some(id);
        if let Some(pair) = self.split {
            // Moving focus between visible split panes needs no layout.
            if !pair.contains(&id) {
                self.split = None;
                self.layout_all();
            } else if !self.tabs[idx].shown.get() {
                self.layout_all();
            }
        } else {
            self.layout_switch(previous, idx);
        }
        self.sync_chrome();
        self.force_active_address();
        self.save_session_if_changed();
        Ok(())
    }

    fn close_tab(&mut self, id: TabId) {
        let partner = self
            .split
            .filter(|pair| pair.contains(&id))
            .map(|[left, right]| {
                self.split = None;
                if id == left {
                    right
                } else {
                    left
                }
            });
        if self.peek_tab == Some(id) {
            self.close_peek();
        }
        #[cfg(target_os = "linux")]
        if self.prepared.as_ref().is_some_and(|p| p.tab == id) {
            self.prepared = None;
        }
        if let Some(pos) = self.tabs.iter().rposition(|t| t.record.id == id) {
            let removed = self.tabs.remove(pos);
            if let Some(bar) = self.topbar.as_ref().filter(|_| self.topbar_ready) {
                let _ = bar.evaluate_script(&format!("forgetAddress({})", id.0));
            }
            #[cfg(all(target_os = "linux", target_env = "gnu"))]
            if removed.view.is_some() {
                self.last_tab_drop = Some(Instant::now());
            }
            #[cfg(target_os = "linux")]
            if removed.shown.get() && self.active_tab == Some(id) {
                if let Some(view) = removed.view {
                    // WebKit posts the next view's visibility change on the GLib loop.
                    // Unmap now, but let that dispatch run before destroying this renderer.
                    let _ = view.set_visible(false);
                    gtk::glib::idle_add_local_once(move || drop(view));
                }
            }
            if removed.record.profile_id != PRIVATE
                && self.settings.remember_history
                && library_url(&removed.record.url)
            {
                if self.closed.len() == 20 {
                    self.closed.remove(0);
                }
                self.closed
                    .push((removed.record.space_id.0, removed.record.url));
            }
        }
        if self.active_tab == Some(id) {
            self.active_tab = None;
            let next = partner.or_else(|| {
                self.tabs
                    .iter()
                    .rfind(|t| t.record.space_id.0 == self.active_space)
                    .map(|t| t.record.id)
            });
            if let Some(next) = next {
                // Use the same native focus handoff as a sidebar or Ctrl+number switch.
                self.handle(UserEvent::SwitchTab(next.0));
            } else if let Err(err) = self.add_tab(None) {
                eprintln!("failed to open next tab: {err}");
            }
            // A successful switch or open already laid out and saved the remaining tabs.
            if self.active_tab.is_some() {
                return;
            }
        }
        if self.active_tab.is_none() || partner.is_some() {
            self.layout_all();
        }
        self.sync_chrome();
        self.save_session_if_changed();
    }

    fn active_view(&self) -> Option<&WebView> {
        self.active_record()?.view.as_ref()
    }

    fn active_record(&self) -> Option<&TabView> {
        let id = self.active_tab?;
        self.tabs.iter().find(|tab| tab.record.id == id)
    }

    /// Ctrl+B / collapse button cycles Full -> Icons -> Hidden -> Full
    /// (Search's icons-only column is the middle state).
    fn toggle_sidebar(&mut self) {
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

    // A top-strip profile needs no second chrome view until it switches layout.
    fn ensure_sidebar(&mut self) -> wry::Result<()> {
        if self.sidebar.is_none() && !self.uses_tabstrip() {
            let size = self
                .window
                .as_ref()
                .expect("window before views")
                .content_size();
            if let Some(bounds) = self.regions(size).1 {
                self.sidebar = Some(self.build_chrome(SIDEBAR_HTML, true, bounds)?);
                self.sidebar_shown.set(true);
            }
        }
        Ok(())
    }

    fn toggle_layout(&mut self) {
        self.sidebar_mode = SidebarMode::Full;
        self.settings.layout = if self.uses_tabstrip() {
            "sidebar"
        } else {
            "tabstrip"
        }
        .to_string();
        if let Err(err) = self.ensure_sidebar() {
            self.settings.layout = "tabstrip".into();
            eprintln!("[ruzt] could not show sidebar: {err}");
            return;
        }
        self.persist_settings();
        self.layout_all();
        self.sync_chrome();
    }

    fn set_sidebar_width(&mut self, width: i32) {
        self.sidebar_width = width.clamp(180, 460);
        self.layout_all();
    }

    fn edit_space(&mut self, id: u64, name: String) -> Result<u64, &'static str> {
        if self.private_window || self.session_locked {
            return Err("Workspaces cannot be saved in this window.");
        }
        if name.is_empty() || name.chars().count() > 40 || name.chars().any(char::is_control) {
            return Err("Use a workspace name of 1 to 40 characters.");
        }
        let folded = name.to_lowercase();
        if self
            .spaces
            .iter()
            .any(|s| s.id != id && s.name.to_lowercase() == folded)
        {
            return Err("That workspace name is already in use.");
        }
        let mut data = self.session_data();
        let target = if id == 0 {
            let next = self
                .spaces
                .iter()
                .map(|s| s.id)
                .max()
                .unwrap_or(0)
                .checked_add(1)
                .filter(|n| *n < 1 << 53)
                .ok_or("No more workspace IDs available.")?;
            let colors = ["#8979a8", "#ae815e", "#508c98", "#a76176", "#6586b0"];
            let color = colors[self.spaces.len() % colors.len()];
            data.spaces.push(SpaceDef {
                id: next,
                name,
                color: color.into(),
            });
            next
        } else {
            let space = data
                .spaces
                .iter_mut()
                .find(|s| s.id == id)
                .ok_or("Workspace not found.")?;
            space.name = name;
            id
        };
        session::save(&data).map_err(|_| "Could not save workspace. Check the session folder.")?;
        self.spaces = data.spaces;
        Ok(target)
    }

    fn switch_space(&mut self, space_id: u64) -> Result<(), Box<dyn std::error::Error>> {
        if space_id == self.active_space || !self.spaces.iter().any(|space| space.id == space_id) {
            return Ok(());
        }
        // Activate the most recent tab in this space, or open a fresh one.
        let target = self
            .tabs
            .iter()
            .filter(|t| t.record.space_id.0 == space_id)
            .max_by_key(|t| t.record.last_activity_s)
            .map(|t| t.record.id);
        if let Some(id) = target {
            self.switch_tab(id)
        } else {
            let previous = std::mem::replace(&mut self.active_space, space_id);
            self.add_tab(None)
                .inspect_err(|_| self.active_space = previous)
        }
    }

    fn add_download(&mut self, item: DownloadItem) {
        self.downloads.push(item);
        self.sync_chrome();
    }

    fn add_magnet(&mut self, mut magnet: String) -> Result<(), &'static str> {
        if let Some(scheme) = magnet.get_mut(..7) {
            scheme.make_ascii_lowercase();
        }
        let label = torrent::magnet_label(&magnet)?;
        self.queue_torrent(torrent::Source::Magnet(magnet), label)
    }

    fn queue_torrent(
        &mut self,
        source: torrent::Source,
        label: String,
    ) -> Result<(), &'static str> {
        if self.torrent_tx.is_none() {
            let dir = downloads_dir().join("torrents");
            std::fs::create_dir_all(&dir).map_err(|_| "Cannot create the torrents folder.")?;
            let proxy = self.proxy.clone().ok_or("Torrent service unavailable.")?;
            self.torrent_tx = Some(
                torrent::start(dir, proxy).map_err(|_| "Could not start the torrent service.")?,
            );
        }
        let id = self.next_download_id;
        let tx = self
            .torrent_tx
            .as_ref()
            .ok_or("Torrent service unavailable.")?;
        if tx.send(torrent::TorrentCmd { id, source }).is_err() {
            self.torrent_tx = None;
            return Err("Torrent service stopped. Please try again.");
        }
        self.next_download_id += 1;
        self.add_download(DownloadItem {
            id,
            label,
            status: "Fetching metadata…".into(),
            detail: downloads_dir().join("torrents").display().to_string(),
            kind: "torrent",
        });
        Ok(())
    }

    fn toggle_split(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if self.split.take().is_none() {
            let Some(left) = self.active_tab else {
                return Ok(());
            };
            self.add_tab(None)?;
            self.split = Some([left, self.active_tab.expect("new tab active")]);
        }
        self.layout_all();
        self.sync_chrome();
        Ok(())
    }

    fn close_peek(&mut self) {
        self.peek_view = None;
        self.peek_tab = None;
    }

    fn toggle_peek(&mut self, tab_id: u64) -> Result<(), Box<dyn std::error::Error>> {
        if self.peek_tab == Some(TabId(tab_id)) {
            self.close_peek();
            return Ok(());
        }
        let Some(tab) = self.tabs.iter().find(|t| t.record.id.0 == tab_id) else {
            return Ok(());
        };
        if tab.record.profile_id == PRIVATE
            || matches!(tab.record.url.as_str(), WELCOME_SENTINEL | NEW_TAB_URL)
        {
            return self.switch_tab(TabId(tab_id));
        }
        let url = tab_document(&tab.record.url);
        if let Some(v) = &self.peek_view {
            v.load_url(url)?;
            self.peek_tab = Some(TabId(tab_id));
            return Ok(());
        }
        let window = self.window.as_ref().expect("window before peek");
        let peek_builder =
            WebViewBuilder::new().with_permission_handler(|_| wry::PermissionResponse::Deny);
        #[cfg(target_os = "windows")]
        let peek_builder = extensions::apply_extension_config(peek_builder);
        let view = window.build_view(peek_builder, self.regions(window.content_size()).2)?;
        #[cfg(target_os = "linux")]
        set_history_cache(&view, false);
        #[cfg(target_os = "linux")]
        if let Some(filter) = &self.network_filter {
            use webkit2gtk::WebViewExt;
            use wry::WebViewExtUnix;
            let manager = view
                .webview()
                .user_content_manager()
                .ok_or(wry::Error::InitScriptError)?;
            filter.install(&manager);
        }
        #[cfg(target_os = "windows")]
        adblock::apply_windows(&view);
        view.load_url(url)?;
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
        let Some(tab) = self.tabs.iter_mut().find(|t| t.record.id.0 == tab_id) else {
            return;
        };
        tab.record.muted = !tab.record.muted;
        if let Some(view) = &tab.view {
            #[cfg(target_os = "linux")]
            {
                use webkit2gtk::WebViewExt;
                use wry::WebViewExtUnix;
                view.webview().set_is_muted(tab.record.muted);
            }
            #[cfg(not(target_os = "linux"))]
            let _ = view.evaluate_script(&format!(
                "document.querySelectorAll('video,audio').forEach(m=>m.muted={})",
                tab.record.muted
            ));
        }
        self.sync_chrome();
    }

    fn discard_tab(&mut self, tab_id: u64) {
        let Some(idx) = self.tabs.iter().position(|tab| tab.record.id.0 == tab_id) else {
            return;
        };
        if !self.can_discard(&self.tabs[idx]) {
            return;
        }
        let tab = &mut self.tabs[idx];
        tab.view = None;
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        {
            self.last_tab_drop = Some(Instant::now());
        }
        let _ = tab.record.transition_to(TabLifecycle::Discarding);
        let _ = tab.record.transition_to(TabLifecycle::Discarded);
        self.sync_chrome();
        // Persist after manual discard too.
        self.save_session_if_changed();
    }

    fn saved_active(&self) -> Option<u64> {
        self.tabs
            .iter()
            .filter(|t| t.record.profile_id != PRIVATE && t.record.space_id.0 == self.active_space)
            .max_by_key(|t| {
                (
                    Some(t.record.id) == self.active_tab,
                    t.record.last_activity_s,
                )
            })
            .map(|t| t.record.id.0)
    }

    fn session_data(&self) -> session::SessionData {
        let tabs = self
            .tabs
            .iter()
            .filter(|t| t.record.profile_id != PRIVATE)
            .map(|t| {
                let (url, title) = session_page(&t.record.url, &t.record.title);
                session::SessionTab {
                    id: t.record.id.0,
                    url: url.to_owned(),
                    title: title.to_owned(),
                    pinned: t.record.pinned,
                    space_id: t.record.space_id.0,
                }
            })
            .collect();
        session::SessionData {
            version: 1,
            active_space: self.active_space,
            spaces: self.spaces.clone(),
            active_tab: self.saved_active(),
            tabs,
        }
    }

    fn session_changed(&self) -> bool {
        let Some(saved) = &self.saved_session else {
            return true;
        };
        let tabs = self.tabs.iter().filter(|t| t.record.profile_id != PRIVATE);
        saved.active_space != self.active_space
            || saved.active_tab != self.saved_active()
            || saved.spaces != self.spaces
            || saved.tabs.len() != tabs.clone().count()
            || saved.tabs.iter().zip(tabs).any(|(old, tab)| {
                let t = &tab.record;
                old.id != t.id.0
                    || ((old.url != t.url || old.title != t.title)
                        && (old.url.as_str(), old.title.as_str()) != session_page(&t.url, &t.title))
                    || old.pinned != t.pinned
                    || old.space_id != t.space_id.0
            })
    }

    fn save_session_if_changed(&mut self) {
        // Compare borrowed metadata before cloning or serializing hundreds of idle tabs.
        if self.private_window
            || self.session_locked
            || self.tabs.is_empty()
            || !self.session_changed()
        {
            return;
        }
        let data = self.session_data();
        match session::save(&data) {
            Ok(()) => self.saved_session = Some(data),
            Err(err) => eprintln!("[ruzt] could not save session: {err}"),
        }
    }

    /// Restore metadata only. Startup decides which tab to render first.
    fn restore_session_data(&mut self) -> Option<TabId> {
        let data = match session::load() {
            Ok(data) => data?,
            Err(err) => {
                self.session_locked = true;
                eprintln!("[ruzt] session unreadable; saving disabled: {err}");
                return None;
            }
        };
        let mut ids = std::collections::HashSet::with_capacity(data.spaces.len());
        let space_count = data.spaces.len();
        let spaces: Vec<_> = data
            .spaces
            .into_iter()
            .filter(|space| {
                space.id > 0
                    && space.id < 1 << 53
                    && !space.name.trim().is_empty()
                    && space.name.chars().count() <= 40
                    && space.color.len() == 7
                    && space.color.starts_with('#')
                    && space.color[1..].bytes().all(|b| b.is_ascii_hexdigit())
                    && ids.insert(space.id)
            })
            .collect();
        // Recover usable entries without overwriting a partially readable snapshot.
        self.session_locked |= spaces.len() != space_count;
        if spaces.is_empty() {
            ids.extend(self.spaces.iter().map(|space| space.id));
        } else {
            self.spaces = spaces;
        }
        self.active_space = self.spaces[0].id;
        if ids.contains(&data.active_space) {
            self.active_space = data.active_space;
        }
        let mut seen = std::collections::HashSet::with_capacity(data.tabs.len());
        self.tabs.reserve(data.tabs.len());
        let restored_at = now_s();
        for mut st in data.tabs {
            if st.id == 0 || st.id >= 1 << 53 || !seen.insert(st.id) {
                self.session_locked = true;
                continue;
            }
            let id = TabId(st.id);
            if session_page(&st.url, &st.title).0 != st.url {
                st.url = NEW_TAB_URL.to_string();
                st.title.clear();
            }
            let mut rec = TabRecord::new_saved(
                id,
                ProfileId(1),
                SpaceId(if ids.contains(&st.space_id) {
                    st.space_id
                } else {
                    self.active_space
                }),
                st.url,
                restored_at,
            );
            if st.title != rec.url {
                let title = short_title(&st.title);
                rec.title = if title.len() == st.title.len() {
                    st.title
                } else {
                    title.to_owned()
                };
            }
            rec.pinned = st.pinned;
            self.tabs.push(TabView {
                block_capture: Default::default(),
                record: rec,
                view: None,
                icon: None,
                shown: Cell::new(false),
                #[cfg(target_os = "linux")]
                visibility_epoch: Cell::new(0),
                #[cfg(target_os = "linux")]
                local_start: false,
                #[cfg(target_os = "linux")]
                saved_navigation: None,
                #[cfg(target_os = "linux")]
                idle_checked: Cell::new(false),
                #[cfg(target_os = "linux")]
                load_failed: false,
            });
            if id.0 >= self.next_tab_id {
                self.next_tab_id = id.0 + 1;
            }
        }
        data.active_tab
            .filter(|id| self.tabs.iter().any(|t| t.record.id.0 == *id))
            .map(TabId)
            .or_else(|| self.tabs.first().map(|t| t.record.id))
    }

    /// Extension-runtime IPC reply path (macOS/Linux injected shim).
    /// The IPC handler resolves the extension ID before forwarding the body:
    /// {reqid, kind, area?, op?, keys?, values?, query?, url?}
    fn handle_ext_message(&mut self, tab_id: u64, extension: &str, body: &str) {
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
                let area = req.get("area").and_then(|v| v.as_str()).unwrap_or("local");
                match extensions::storage_apply(extension, area, body) {
                    Ok(reply) => reply,
                    Err(error) => {
                        eprintln!("[ruzt] extension storage unavailable: {error}");
                        if let Some(view) = self
                            .tabs
                            .iter()
                            .find(|t| t.record.id.0 == tab_id)
                            .and_then(|t| t.view.as_ref())
                        {
                            let _ = view.evaluate_script(&format!(
                                "window.__ruzt_ext_reply?.({}, null, 'Storage unavailable')",
                                js_str(&reqid)
                            ));
                        }
                        return;
                    }
                }
            }
            "tabs.query" => {
                let active = req
                    .get("query")
                    .and_then(|q| q.get("active"))
                    .and_then(|v| v.as_bool());
                let list: Vec<serde_json::Value> = self
                    .tabs
                    .iter()
                    .filter(|t| {
                        t.record.profile_id != PRIVATE
                            && active
                                .is_none_or(|want| want == (Some(t.record.id) == self.active_tab))
                    })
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
                let address = req.get("url").and_then(|v| v.as_str());
                let result = match address {
                    Some(url) if web_url(url).is_some() => {
                        Some(self.add_tab(Some(url.to_string())))
                    }
                    None | Some("about:blank") => Some(self.add_tab(None)),
                    Some(_) => None,
                };
                match result {
                    Some(Ok(())) => {
                        serde_json::json!({ "id": self.active_tab.map(|t| t.0) }).to_string()
                    }
                    Some(Err(e)) => {
                        eprintln!("[ruzt] ext tabs.create failed: {e}");
                        "null".to_string()
                    }
                    None => "null".to_string(),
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
                    "window.__ruzt_ext_reply?.({}, {})",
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
        #[cfg(target_os = "linux")]
        let reduced;
        #[cfg(target_os = "linux")]
        let budget = if self.history_cache {
            budget
        } else {
            reduced = if self.settings.memory_saver {
                budget.always_save()
            } else {
                budget.under_pressure()
            };
            &reduced
        };
        // Restored metadata cannot be evicted. Avoid copying URLs and titles
        // on every maintenance tick when only the foreground view is live.
        let live = self.tabs.iter().filter(|t| t.record.state.holds_renderer());
        let now = now_s();
        #[cfg(target_os = "linux")]
        let blocked = |t: &TabView| {
            t.idle_checked.get() || t.load_failed || self.peek_tab == Some(t.record.id)
        };
        #[cfg(not(target_os = "linux"))]
        let blocked = |_: &TabView| false;
        if !live.clone().any(|t| {
            !blocked(t)
                && !t.record.pinned
                && !matches!(t.record.url.as_str(), NEW_TAB_URL | WELCOME_SENTINEL)
                && now.saturating_sub(t.record.last_activity_s) >= budget.discard_after_s
                && self.can_discard(t)
        }) {
            return;
        }
        // Blocked views still count against the budget. Otherwise a vetoed
        // oldest page can consume the only planned discard on every tick.
        let records: Vec<_> = live
            .map(|t| eviction_record(&t.record, blocked(t)))
            .collect();
        let plan = plan_eviction(
            &records,
            now,
            active,
            self.split.as_ref().map_or(&[], |pair| pair.as_slice()),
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
            #[cfg(target_os = "linux")]
            if let Some(tab) = self.tabs.iter().find(|t| t.record.id == id) {
                self.check_idle_page(tab);
            }
            #[cfg(not(target_os = "linux"))]
            if let Some(t) = self.tabs.iter_mut().find(|t| t.record.id == id) {
                t.view = None; // destroy renderer first: actually frees memory
                let _ = t.record.transition_to(TabLifecycle::Discarding);
                let _ = t.record.transition_to(TabLifecycle::Discarded);
            }
        }
        #[cfg(not(target_os = "linux"))]
        self.sync_chrome();
    }
}

fn browser_shortcut(key: &str, command: bool, shift: bool) -> Option<UserEvent> {
    match key {
        "F11" => return Some(UserEvent::WinFull),
        "Escape" => return Some(UserEvent::Escape),
        _ => {}
    }
    if !command {
        return None;
    }
    if shift {
        return match key {
            "n" | "N" => Some(UserEvent::PrivateTab(None)),
            #[cfg(target_os = "linux")]
            "o" | "O" => Some(UserEvent::ShowLibrary(Panel::Bookmarks)),
            "t" | "T" => Some(UserEvent::Reopen),
            _ => None,
        };
    }
    Some(match key {
        "l" | "L" => UserEvent::FocusAddress,
        "d" | "D" => UserEvent::Bookmark,
        #[cfg(not(target_os = "macos"))]
        "h" | "H" => UserEvent::ShowLibrary(Panel::History),
        #[cfg(target_os = "linux")]
        "f" | "F" => UserEvent::ShowLibrary(Panel::Find),
        "," => UserEvent::ShowSettings("start"),
        "j" | "J" => UserEvent::ShowDownloads,
        "p" | "P" => UserEvent::Print,
        #[cfg(target_os = "linux")]
        "m" | "M" => UserEvent::Capture,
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
    fn show_invalid_address(&self, input: &str) {
        if let Some(topbar) = &self.topbar {
            let _ = topbar.evaluate_script(&format!("showInvalidAddress({})", js_str(input)));
        }
    }

    fn navigate(&mut self, url: String, input: &str) {
        self.close_peek();
        let Some(index) = self
            .tabs
            .iter()
            .position(|tab| Some(tab.record.id) == self.active_tab)
        else {
            return;
        };
        #[cfg(target_os = "linux")]
        if self.tabs[index].local_start {
            if url == NEW_TAB_URL {
                self.focus_address();
                return;
            }
            let result = if let Some(prepared) = self
                .prepared
                .take()
                .filter(|p| p.tab == self.tabs[index].record.id)
            {
                use gtk::prelude::WidgetExt;
                use webkit2gtk::WebViewExt;
                use wry::WebViewExtUnix;
                let raw = prepared.view.webview();
                raw.set_sensitive(true);
                self.tabs[index].update_capture(&self.settings, favicon_origin(&url).as_deref());
                if raw.is_loading() {
                    prepared.destination.set(Some(url));
                } else {
                    raw.load_uri(&url);
                }
                self.attach_site(index, prepared.view)
            } else {
                self.create_tab_view(index, &url)
            };
            if let Err(err) = result {
                eprintln!("[ruzt] site view unavailable: {err}");
                self.show_invalid_address(input);
                return;
            }
            if self.split.is_some() {
                self.layout_all();
            } else {
                self.layout_switch(None, index);
            }
            if let (Some(window), Some(view)) = (&self.window, &self.tabs[index].view) {
                window.focus_view(view);
            }
            return;
        }
        if let (Some(window), Some(view)) = (&self.window, &self.tabs[index].view) {
            if let Err(err) = view.load_url(tab_document(&url)) {
                eprintln!("[ruzt] navigation failed: {err}");
                self.show_invalid_address(input);
            } else {
                window.focus_view(view);
            }
        }
    }

    fn handle(&mut self, ev: UserEvent) {
        let app = self;
        #[cfg(target_os = "linux")]
        if app.panel == Some(Panel::Find)
            && (matches!(
                ev,
                UserEvent::SwitchTab(_)
                    | UserEvent::SwitchTabIndex(_)
                    | UserEvent::SwitchSpace(_)
                    | UserEvent::FocusPane(_)
                    | UserEvent::CloseTab(_)
            ) || matches!(ev,UserEvent::NavigateMain {tab_id,..} if app.active_tab == Some(TabId(tab_id))))
        {
            app.toggle_panel(None);
        }
        if app.panel == Some(Panel::Translate)
            && matches!(
                ev,
                UserEvent::FocusAddress | UserEvent::CloseTab(_) | UserEvent::PeekTab(_)
            )
        {
            app.toggle_panel(None);
        }
        if app.panel == Some(Panel::Settings)
            && matches!(
                ev,
                UserEvent::SwitchTab(_)
                    | UserEvent::SwitchTabIndex(_)
                    | UserEvent::FocusAddress
                    | UserEvent::PeekTab(_)
            )
        {
            app.toggle_panel(None);
        }
        if app.panel.is_some()
            && matches!(
                ev,
                UserEvent::Navigate(_)
                    | UserEvent::NewTab(_)
                    | UserEvent::PrivateTab(_)
                    | UserEvent::Back
                    | UserEvent::Forward
                    | UserEvent::Reload
                    | UserEvent::OpenUpdate
                    | UserEvent::OpenSetup
                    | UserEvent::Reopen
                    | UserEvent::CloseActiveTab
                    | UserEvent::ToggleSplit
                    | UserEvent::ToggleLayout
                    | UserEvent::WinFull
            )
        {
            app.toggle_panel(None);
        }
        match ev {
            UserEvent::ShowTranslate => {
                app.tool_status.clear();
                app.toggle_panel(Some(Panel::Translate));
            }
            UserEvent::Translate(language) => {
                if app.panel != Some(Panel::Translate) {
                    return;
                }
                let target = app
                    .active_view()
                    .and_then(|view| view.url().ok())
                    .filter(|address| {
                        app.active_record()
                            .is_some_and(|tab| tab.record.url == *address)
                    })
                    .and_then(|address| translation_url(&address, &language));
                if let Some(url) = target {
                    app.handle(
                        if app
                            .active_record()
                            .is_some_and(|t| t.record.profile_id == PRIVATE)
                        {
                            UserEvent::PrivateTab(Some(url))
                        } else {
                            UserEvent::NewTab(Some(url))
                        },
                    );
                } else {
                    app.tool_status =
                        "Only public web pages without credentials can be translated.".into();
                    app.sync_chrome();
                }
            }
            UserEvent::Print => {
                app.toggle_panel(None);
                if let Some(view) = app.active_view() {
                    if let Err(err) = view.print() {
                        app.tool_status = format!("Print failed: {err}");
                        app.toggle_panel(Some(Panel::Menu));
                    }
                }
            }
            UserEvent::Zoom(step) => {
                let zoom = if step == 0 {
                    100
                } else {
                    (app.settings.zoom.clamp(50, 200) as i16 + step).clamp(50, 200)
                };
                app.handle(UserEvent::SetPreference("zoom".into(), zoom.to_string()));
            }
            #[cfg(target_os = "linux")]
            UserEvent::Capture => {
                if app.panel.is_some() {
                    app.toggle_panel(None);
                }
                if !app.capturing {
                    if let (Some(view), Some(proxy)) = (app.active_view(), app.proxy.clone()) {
                        capture::start(view, proxy);
                        app.capturing = true;
                        app.tool_status = "Capturing full page…".into();
                        app.sync_chrome();
                    }
                }
            }
            #[cfg(target_os = "linux")]
            UserEvent::CaptureDone(result) => {
                app.capturing = false;
                app.tool_status = match result {
                    Ok(path) => {
                        let id = app.next_download_id;
                        app.next_download_id += 1;
                        app.add_download(DownloadItem {
                            id,
                            label: "Full-page screenshot".into(),
                            status: "Completed".into(),
                            detail: path.clone(),
                            kind: "http",
                        });
                        format!("Saved: {path}")
                    }
                    Err(err) => format!("Capture failed: {err}"),
                };
                if app.panel.is_none() {
                    app.toggle_panel(Some(Panel::Menu));
                } else {
                    app.sync_chrome();
                }
            }
            #[cfg(target_os = "linux")]
            UserEvent::IdlePage(id, handle, epoch) => {
                use webkit2gtk::WebViewExt;
                let Some(index) = app.tabs.iter().position(|t| t.record.id == id) else {
                    return;
                };
                let tab = &app.tabs[index];
                if tab.record.renderer != Some(handle) || tab.visibility_epoch.get() != epoch {
                    return;
                }
                let Some(raw) = app.idle_webview(tab) else {
                    return;
                };
                let Some(state) = raw.session_state() else {
                    return;
                };
                // Native history lives in RAM only; never serialize form data to disk.
                app.tabs[index].saved_navigation = Some(state);
                app.discard_tab(id.0);
            }
            #[cfg(target_os = "linux")]
            UserEvent::EmptyNewTab(id, handle, epoch) => {
                use webkit2gtk::WebViewExt;
                use wry::WebViewExtUnix;
                let Some(tab) = app.tabs.iter().find(|t| t.record.id == id) else {
                    return;
                };
                // The asynchronous reply may belong to an earlier view or navigation.
                if tab.record.renderer != Some(handle)
                    || tab.visibility_epoch.get() != epoch
                    || tab.record.url != NEW_TAB_URL
                    || tab.record.pinned
                    || tab.shown.get()
                    || !app.can_discard(tab)
                {
                    return;
                }
                if let Some(view) = &tab.view {
                    let raw = view.webview();
                    if (tab.local_start || raw.uri().as_deref() == Some(NEW_TAB_DOCUMENT))
                        && !raw.is_loading()
                        && !raw.can_go_back()
                        && !raw.can_go_forward()
                    {
                        app.discard_tab(id.0);
                    }
                }
            }
            #[cfg(target_os = "linux")]
            UserEvent::PrepareSite => {
                // Never speculate on a destination, keep a second renderer under pressure,
                // or run extension scripts before the user commits a navigation.
                if app.prepared.is_none() && app.extensions_list.is_empty() {
                    let Some(idx) = app
                        .tabs
                        .iter()
                        .position(|tab| tab.local_start && Some(tab.record.id) == app.active_tab)
                    else {
                        return;
                    };
                    if linux_memory()
                        .is_some_and(|(total, free)| keep_history_cache(total, free, true))
                    {
                        if let Err(err) = app.build_site_view(idx, NEW_TAB_URL, true) {
                            eprintln!("[ruzt] cannot prepare site view: {err}");
                        }
                    }
                }
            }
            UserEvent::NewTabSearch(id, input) => {
                let Some(tab) = app
                    .active_record()
                    .filter(|t| t.record.id.0 == id && t.record.url == NEW_TAB_URL)
                else {
                    return;
                };
                let Some(view) = &tab.view else { return };
                #[cfg(target_os = "linux")]
                let internal = tab.local_start;
                #[cfg(not(target_os = "linux"))]
                let internal = false;
                if !internal && view.url().as_deref().ok() != Some(NEW_TAB_DOCUMENT) {
                    return;
                }
                let input = input.trim();
                let target = if input.is_empty() || is_magnet(input) {
                    None
                } else {
                    normalize_with(input, &app.settings.search_engine)
                        .filter(|url| web_url(url).is_some())
                };
                if let Some(url) = target {
                    if app.panel.is_some() {
                        app.toggle_panel(None);
                    }
                    app.navigate(url, input);
                } else {
                    let _ = view.evaluate_script("document.getElementById('error').hidden=false");
                }
            }
            UserEvent::Navigate(u) => {
                if is_magnet(u.trim()) {
                    app.magnet_error = app.add_magnet(u.trim().to_string()).err();
                    app.toggle_panel(Some(Panel::Downloads));
                    app.force_active_address();
                } else if let Some(url) = normalize_with(&u, &app.settings.search_engine) {
                    app.navigate(url, &u);
                } else {
                    app.show_invalid_address(&u);
                }
            }
            UserEvent::Back | UserEvent::Forward => {
                app.close_peek();
                if let Some(view) = app.active_view() {
                    let result = if matches!(ev, UserEvent::Back) {
                        view.go_back()
                    } else {
                        view.go_forward()
                    };
                    if let Err(err) = result {
                        eprintln!("[ruzt] history navigation failed: {err}");
                    }
                }
            }
            #[cfg(target_os = "linux")]
            UserEvent::Stop => {
                use webkit2gtk::WebViewExt;
                use wry::WebViewExtUnix;
                if let Some(view) = app
                    .active_record()
                    .filter(|tab| !tab.local_start)
                    .and_then(|tab| tab.view.as_ref())
                {
                    let raw = view.webview();
                    if raw.is_loading() {
                        raw.stop_loading();
                    }
                }
            }
            UserEvent::Reload => {
                app.close_peek();
                if let Some(tab) = app.active_record() {
                    if let Some(view) = &tab.view {
                        #[cfg(target_os = "linux")]
                        if tab.load_failed {
                            if let Err(err) = view.load_url(tab_document(&tab.record.url)) {
                                eprintln!("[ruzt] retry failed: {err}");
                            }
                            return;
                        }
                        if let Err(err) = view.reload() {
                            eprintln!("[ruzt] reload failed: {err}");
                        }
                    }
                }
            }
            UserEvent::Popup(id, url) => {
                let Some(tab) = app.tabs.iter().find(|t| t.record.id.0 == id) else {
                    return;
                };
                if favicon_origin(&tab.record.url)
                    .is_some_and(|site| app.settings.blocked_popups.contains(&site))
                {
                    return;
                }
                app.handle(if tab.record.profile_id == PRIVATE {
                    UserEvent::PrivateTab(url)
                } else {
                    UserEvent::NewTab(url)
                });
            }
            UserEvent::PrivateTab(url) => {
                if let Err(error) = app.open_tab(url, PRIVATE) {
                    eprintln!("[ruzt] private browsing unavailable: {error}");
                    app.tool_status =
                        "Private browsing unavailable. No normal tab was opened.".into();
                    app.toggle_panel(Some(Panel::Menu));
                }
            }
            UserEvent::NewTab(url) => {
                if let Err(err) = app.add_tab(url) {
                    eprintln!("failed to open tab: {err}");
                    app.force_active_address();
                }
            }
            UserEvent::SwitchTab(id) => {
                if let Err(err) = app.switch_tab(TabId(id)) {
                    eprintln!("[ruzt] failed to restore tab: {err}");
                } else if let (Some(window), Some(view)) = (&app.window, app.active_view()) {
                    window.focus_view(view);
                }
            }
            UserEvent::CloseTab(id) => app.close_tab(TabId(id)),
            UserEvent::NavigateMain { tab_id, url } => app.record_navigation(tab_id, url, false),
            #[cfg(target_os = "linux")]
            UserEvent::LoadingChanged(id) => {
                if app.active_tab == Some(TabId(id)) {
                    app.sync_load_button();
                }
            }
            UserEvent::PageFinished(tab_id, url) => {
                #[cfg(target_os = "linux")]
                if url == NEW_TAB_DOCUMENT {
                    if let Some(tab) = app.tabs.iter().find(|t| t.record.id.0 == tab_id) {
                        app.sync_new_tab_theme(tab);
                        app.check_empty_tab(tab);
                    }
                    return;
                }
                app.remember_page(tab_id, &url);
                #[cfg(not(target_os = "windows"))]
                if let Some(view) = app
                    .tabs
                    .iter()
                    .find(|t| t.record.id.0 == tab_id)
                    .and_then(|t| t.view.as_ref())
                {
                    if let Some(script) = adblock::cosmetic_script_for(&url, &adblock::rules()) {
                        let _ = view.evaluate_script(&script);
                    }
                }
                #[cfg(target_os = "windows")]
                let _ = (tab_id, url);
                #[cfg(not(target_os = "linux"))]
                app.sync_chrome();
            }
            #[cfg(target_os = "linux")]
            UserEvent::HistoryAddressChanged(id) => {
                use webkit2gtk::{BackForwardListExt, BackForwardListItemExt, WebViewExt};
                use wry::WebViewExtUnix;
                let url = app
                    .tabs
                    .iter()
                    .find(|tab| tab.record.id.0 == id)
                    .and_then(|tab| {
                        let view = tab.view.as_ref()?.webview();
                        let current = view.back_forward_list()?.current_item()?.uri()?;
                        // A provisional redirect/error must not replace the committed URL.
                        (!tab.load_failed
                            && view.uri().as_ref() == Some(&current)
                            && current.as_str() != tab_document(&tab.record.url))
                        .then(|| current.to_string())
                    });
                if let Some(url) = url {
                    app.record_navigation(id, url, true);
                } else {
                    app.sync_chrome();
                }
            }
            #[cfg(target_os = "linux")]
            UserEvent::FocusPane(id) => {
                if app.split.is_some_and(|pair| pair.contains(&id)) {
                    if let Err(err) = app.switch_tab(id) {
                        eprintln!("[ruzt] failed to focus split pane: {err}");
                    }
                }
            }
            #[cfg(target_os = "linux")]
            UserEvent::TabAudioChanged { tab_id, playing } => {
                if let Some(tab) = app.tabs.iter_mut().find(|tab| tab.record.id.0 == tab_id) {
                    tab.record.has_active_media = playing;
                    app.sync_chrome();
                }
            }
            UserEvent::OpenSetup => {
                if let Err(err) = app.open_setup() {
                    eprintln!("[ruzt] failed to open setup: {err}");
                }
            }
            UserEvent::WelcomeDone { tab_id, choice } => {
                let Some(tab) = app
                    .tabs
                    .iter_mut()
                    .find(|t| t.record.id.0 == tab_id && t.record.url == WELCOME_SENTINEL)
                else {
                    return;
                };
                let settings = if let Some(choice) = choice {
                    if !known_engine(&choice.start)
                        || !matches!(choice.layout.as_str(), "sidebar" | "tabstrip")
                        || !matches!(choice.icons.as_str(), "site" | "letters")
                        || !matches!(choice.controls.as_str(), "macos" | "windows")
                    {
                        return;
                    }
                    Some(Settings {
                        search_engine: choice.start,
                        layout: choice.layout,
                        tab_icons: choice.icons,
                        controls: choice.controls,
                        ..app.settings.clone()
                    })
                } else {
                    None
                };
                let saved = (|| -> std::io::Result<()> {
                    if let Some(settings) = &settings {
                        save_settings(settings)?;
                    }
                    let marker = welcome_marker_path();
                    if !marker.is_file() {
                        std::fs::create_dir_all(config_dir_path())?;
                        std::fs::write(marker, b"")?;
                    }
                    Ok(())
                })();
                if let Err(err) = saved {
                    eprintln!("[ruzt] failed to save setup: {err}");
                    if let Some(view) = &tab.view {
                        let _ = view
                            .evaluate_script("document.getElementById('setuperror').hidden=false");
                    }
                    return;
                }
                if let Some(settings) = settings {
                    app.settings = settings;
                    app.sidebar_mode = SidebarMode::Full;
                }
                let url = start_url_for(&app.settings.search_engine);
                tab.record.title.clone_from(&url);
                tab.record.url = url;
                if let Some(view) = &tab.view {
                    // Back must not re-open the spent welcome document.
                    let _ = view
                        .evaluate_script(&format!("location.replace({})", js_str(&tab.record.url)));
                }
                if let Err(err) = app.ensure_sidebar() {
                    app.settings.layout = "tabstrip".into();
                    eprintln!("[ruzt] could not show sidebar: {err}");
                }
                app.save_session_if_changed();
                app.layout_all();
                app.sync_chrome();
                if app.active_tab == Some(TabId(tab_id)) {
                    app.force_active_address();
                }
            }
            UserEvent::ResizeSidebar(w) => app.set_sidebar_width(w),
            UserEvent::PageTitle { tab_id, title } => {
                let title = short_title(title.trim());
                if !title.is_empty() {
                    if let Some(tab) = app.tabs.iter_mut().find(|t| t.record.id.0 == tab_id) {
                        if tab.record.title == title {
                            return;
                        }
                        title.clone_into(&mut tab.record.title);
                        if let Some(link) = app
                            .history
                            .iter_mut()
                            .find(|p| tab.record.profile_id != PRIVATE && p.url == tab.record.url)
                        {
                            link.title = title.chars().take(160).collect();
                        }
                        app.sync_chrome();
                    }
                }
            }
            #[cfg(target_os = "linux")]
            UserEvent::RendererStopped(id, handle) => {
                let Some(tab) = app.tabs.iter_mut().find(|t| {
                    t.record.id == id && t.record.renderer == Some(handle) && !t.load_failed
                }) else {
                    return;
                };
                // Never replay a form submission or loop on a crashing site.
                tab.load_failed = true;
                tab.record.has_active_media = false;
                tab.record.title = "Page stopped".into();
                if let Some(view) = &tab.view {
                    let _ = view.load_html(
                        "<!doctype html><meta name=color-scheme content='light dark'>\
                         <title>Page stopped</title><h1>Page stopped</h1>\
                         <p>Reload to try again. Unsaved changes may have been lost.</p>",
                    );
                }
                app.sync_chrome();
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
                    if t.record.url != url || !t.load_failed {
                        t.load_failed = true;
                        let location = web_url(&url);
                        t.record.title = format!(
                            "{} — connection error",
                            location
                                .as_ref()
                                .and_then(url::Url::host_str)
                                .unwrap_or("Page")
                        );
                        if favicon_origin(&t.record.url) != favicon_origin(&url) {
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
            UserEvent::ExtMessage {
                tab_id,
                extension,
                body,
            } => {
                app.handle_ext_message(tab_id, &extension, &body);
            }
            UserEvent::UpdateAvailable(tag) => {
                if !update_check_enabled(&app.settings) {
                    return;
                }
                app.update_version = Some(tag);
                app.sync_chrome();
            }
            UserEvent::OpenUpdate => {
                if let Err(err) = app.add_tab(Some(UPDATE_PAGE.to_string())) {
                    eprintln!("failed to open the release page: {err}");
                }
            }
            UserEvent::DocumentIcon { tab_id, url, icon } => {
                let Some(tab) = app
                    .tabs
                    .iter_mut()
                    .find(|t| t.record.id.0 == tab_id && t.record.url == url && t.view.is_some())
                else {
                    return;
                };
                let Some(origin) = favicon_origin(&url) else {
                    return;
                };
                let Some(icon) = document_icon(&icon) else {
                    return;
                };
                if tab.icon.as_deref() == Some(icon.as_str()) {
                    return;
                }
                let icon: Rc<str> = icon.into();
                tab.icon = Some(icon.clone());
                if tab.record.profile_id != PRIVATE {
                    app.cache_icon(origin, icon);
                }
                app.sync_chrome();
            }
            #[cfg(not(target_os = "linux"))]
            UserEvent::Favicon { origin, icon } => {
                app.favicon_pending.remove(&origin);
                if let Some(icon) = icon.filter(|_| !app.favicon_cache.contains_key(&origin)) {
                    app.cache_icon(origin, icon.into());
                    app.sync_chrome();
                }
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
            UserEvent::EditSpace { id, name } => {
                let result = app.edit_space(id, name).and_then(|target| {
                    app.switch_space(target)
                        .map_err(|_| "Workspace saved, but the tab could not open.")
                });
                app.sync_chrome();
                if let Some(view) = &app.panel_view {
                    let _ = view.evaluate_script(&format!(
                        "spaceResult({})",
                        js_str(result.err().unwrap_or(""))
                    ));
                }
            }
            UserEvent::SetPreference(key, value) => {
                let mut settings = app.settings.clone();
                match (key.as_str(), value.as_str()) {
                    ("engine", engine) if known_engine(engine) => settings.search_engine = value,
                    ("icons", "site" | "letters") => settings.tab_icons = value,
                    ("controls", "windows" | "macos") => settings.controls = value,
                    ("layout", "sidebar" | "tabstrip") => settings.layout = value,
                    ("updates", "true" | "false") => settings.update_check = value == "true",
                    ("history", "true" | "false") => settings.remember_history = value == "true",
                    ("popup" | "capture", _) => {
                        let Some((choice, site)) = value.split_once(':') else {
                            return;
                        };
                        let sites = if key == "popup" {
                            &mut settings.blocked_popups
                        } else {
                            &mut settings.blocked_capture
                        };
                        if choice == "block"
                            && app
                                .active_record()
                                .filter(|t| t.record.profile_id != PRIVATE)
                                .and_then(|t| favicon_origin(&t.record.url))
                                .as_deref()
                                == Some(site)
                        {
                            sites.insert(site.into());
                        } else if choice == "reset" {
                            sites.remove(site);
                        } else {
                            return;
                        }
                    }
                    #[cfg(target_os = "linux")]
                    ("memorySaver", "true" | "false") => settings.memory_saver = value == "true",
                    ("startup", "restore" | "newtab" | "home") => settings.startup = value,
                    ("language", lang) if known_language(lang) => settings.language = value,
                    ("zoom", _) => {
                        let Ok(zoom @ 50..=200) = value.parse::<u16>() else {
                            return;
                        };
                        settings.zoom = zoom;
                    }
                    _ => return,
                }
                if let Err(err) = save_settings(&settings) {
                    eprintln!("[ruzt] failed to save settings: {err}");
                    if let Some(view) = &app.panel_view {
                        let _ = view.evaluate_script("preferenceFailed()");
                    }
                    return;
                }
                if settings.blocked_capture != app.settings.blocked_capture {
                    for tab in &app.tabs {
                        tab.update_capture(&settings, favicon_origin(&tab.record.url).as_deref());
                    }
                }
                if settings.zoom != app.settings.zoom {
                    for view in app.tabs.iter().filter_map(|t| t.view.as_ref()) {
                        if let Err(err) = view.zoom(settings.zoom as f64 / 100.0) {
                            app.tool_status = format!("Zoom failed: {err}");
                        }
                    }
                }
                if settings.layout != app.settings.layout {
                    app.sidebar_mode = SidebarMode::Full;
                }
                if !settings.remember_history {
                    app.history.clear();
                    app.closed.clear();
                }
                if !settings.update_check {
                    app.update_version = None;
                    app.last_update_check = None;
                }
                app.settings = settings;
                if let Err(err) = app.ensure_sidebar() {
                    app.settings.layout = "tabstrip".into();
                    eprintln!("[ruzt] could not show sidebar: {err}");
                }
                #[cfg(target_os = "linux")]
                app.refresh_history_cache(linux_memory);
                app.check_for_updates();
                app.layout_all();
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
            UserEvent::ToolbarReady => {
                app.topbar_ready = true;
                if app.active_tab.is_none() {
                    // Linux can finish the toolbar before the first layout allocation.
                    return;
                }
                app.sync_chrome();
                app.force_active_address();
                if app.session_locked {
                    if let Some(bar) = &app.topbar {
                        let _ = bar.evaluate_script(
                            "document.getElementById('session-warning').hidden=false",
                        );
                    }
                }
                #[cfg(target_os = "linux")]
                let queued = app.startup_keys.borrow_mut().take();
                if app.focus_address_pending {
                    app.focus_address();
                    #[cfg(target_os = "linux")]
                    if let (Some(keys), Some(bar)) = (queued, &app.topbar) {
                        use gtk::prelude::WidgetExt;
                        use wry::WebViewExtUnix;
                        let toolbar = bar.webview();
                        for event in keys {
                            toolbar.event(&event);
                        }
                    }
                }
            }
            UserEvent::SidebarReady => {
                app.sidebar_ready = true;
                app.sync_chrome();
            }
            UserEvent::PanelReady => {
                app.panel_ready = true;
                if let (Some(window), Some(view), Some(_)) =
                    (&app.window, &app.panel_view, app.panel)
                {
                    window.focus_view(view);
                }
                app.sync_chrome();
            }
            UserEvent::FocusAddress => {
                app.focus_address();
                if let Some(bar) = app.topbar.as_ref().filter(|_| app.topbar_ready) {
                    let _ = bar.evaluate_script("addr.select()");
                }
                #[cfg(target_os = "linux")]
                app.handle(UserEvent::PrepareSite);
            }
            #[cfg(target_os = "linux")]
            UserEvent::ViewportChanged => app.viewport_changed(),
            #[cfg(target_os = "linux")]
            UserEvent::WindowStateChanged => app.sync_chrome(),
            #[cfg(target_os = "linux")]
            UserEvent::SystemTheme(dark) => {
                if app.theme_dark != dark {
                    app.theme_dark = dark;
                    apply_gtk_dark_preference(dark);
                    for tab in app.tabs.iter().filter(|t| t.record.url == NEW_TAB_URL) {
                        app.sync_new_tab_theme(tab);
                    }
                    app.sync_chrome();
                }
            }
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
            UserEvent::TabbarResizeDone => app.persist_settings(),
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
            #[cfg(target_os = "linux")]
            UserEvent::CycleTab { backwards } => {
                let Some(index) = app
                    .tabs
                    .iter()
                    .position(|t| Some(t.record.id) == app.active_tab)
                else {
                    return;
                };
                // Wrap once in the same space and order as Ctrl+number, skipping self.
                let (before, rest) = app.tabs.split_at(index);
                let mut others = rest[1..]
                    .iter()
                    .chain(before)
                    .filter(|t| t.record.space_id.0 == app.active_space);
                let next = if backwards {
                    others.next_back()
                } else {
                    others.next()
                };
                if let Some(tab) = next {
                    app.handle(UserEvent::SwitchTab(tab.record.id.0));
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
                    app.handle(UserEvent::SwitchTab(id.0));
                }
            }
            UserEvent::ToggleSplit => {
                if let Err(err) = app.toggle_split() {
                    eprintln!("[ruzt] failed to open split: {err}");
                }
            }
            UserEvent::PeekTab(id) => {
                if let Err(err) = app.toggle_peek(id) {
                    eprintln!("[ruzt] failed to open peek: {err}");
                }
            }
            UserEvent::ToggleMute(id) => app.toggle_mute(id),
            UserEvent::DiscardTab(id) => {
                // Only EmptyNewTab can verify draft and navigation state.
                if app.tabs.iter().any(|t| {
                    t.record.id.0 == id
                        && !matches!(t.record.url.as_str(), WELCOME_SENTINEL | NEW_TAB_URL)
                }) {
                    app.discard_tab(id);
                }
            }
            UserEvent::TaskToggle => app.toggle_panel(Some(Panel::Tasks)),
            UserEvent::ShowMenu => app.toggle_panel(Some(Panel::Menu)),
            UserEvent::ShowAdblock => app.toggle_panel(Some(Panel::Adblock)),
            UserEvent::ShowSettings(section) => {
                app.settings_section = section;
                if app.panel == Some(Panel::Settings) {
                    if let Some(view) = &app.panel_view {
                        let _ = view.evaluate_script(&format!("openCategory({})", js_str(section)));
                    }
                } else {
                    app.toggle_panel(Some(Panel::Settings));
                }
            }
            UserEvent::ShowLibrary(panel) => {
                if panel == Panel::Bookmarks {
                    app.load_bookmarks();
                }
                app.toggle_panel(Some(panel));
            }
            UserEvent::Bookmark => {
                app.edit_bookmark(None);
                if app.panel == Some(Panel::Bookmarks) {
                    app.sync_chrome();
                } else {
                    app.toggle_panel(Some(Panel::Bookmarks));
                }
            }
            UserEvent::RemoveBookmark(url) => {
                app.edit_bookmark(Some(url));
                app.sync_chrome();
            }
            UserEvent::ClearHistory => {
                app.history.clear();
                app.closed.clear();
                app.sync_chrome();
            }
            UserEvent::Reopen => {
                if let Some(index) = app
                    .closed
                    .iter()
                    .rposition(|(space, _)| *space == app.active_space)
                {
                    match app.add_tab(Some(app.closed[index].1.clone())) {
                        Ok(()) => {
                            app.closed.remove(index);
                        }
                        Err(err) => {
                            app.tool_status = format!("Unable to reopen tab: {err}");
                            app.toggle_panel(Some(Panel::Menu));
                        }
                    }
                }
            }
            #[cfg(target_os = "linux")]
            UserEvent::Find(query) => {
                use webkit2gtk::{FindControllerExt, FindOptions, WebViewExt};
                use wry::WebViewExtUnix;
                if app.panel != Some(Panel::Find) || query.contains('\0') {
                    return;
                }
                if let Some(controller) = app
                    .active_view()
                    .and_then(|v| v.webview().find_controller())
                {
                    match query.as_str() {
                        "" => controller.search_finish(),
                        "+" => controller.search_next(),
                        "-" => controller.search_previous(),
                        other => {
                            if let Some(text) = other.strip_prefix('=') {
                                controller.search(
                                    text,
                                    (FindOptions::CASE_INSENSITIVE | FindOptions::WRAP_AROUND)
                                        .bits(),
                                    1000,
                                );
                            }
                        }
                    }
                }
            }
            #[cfg(target_os = "linux")]
            UserEvent::Matches(id, count) => {
                if app.panel == Some(Panel::Find) && app.active_tab == Some(TabId(id)) {
                    if let Some(view) = &app.panel_view {
                        let _ = view.evaluate_script(&format!("showMatches({count})"));
                    }
                }
            }
            UserEvent::ShowDownloads => app.toggle_panel(Some(Panel::Downloads)),
            UserEvent::ShowExtensions => {
                if app.panel != Some(Panel::Extensions) {
                    app.extensions_list =
                        extensions::discover_extensions(&extensions::extensions_dir());
                }
                app.toggle_panel(Some(Panel::Extensions));
            }
            UserEvent::ClosePanel => app.toggle_panel(None),
            UserEvent::Escape => {
                if app.panel.is_some() {
                    app.toggle_panel(None);
                } else if app.peek_view.is_some() {
                    app.close_peek();
                } else {
                    #[cfg(target_os = "linux")]
                    app.handle(UserEvent::Stop);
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
                app.save_session_if_changed();
            }
            UserEvent::SwitchSpace(id) => {
                if let Err(err) = app.switch_space(id) {
                    eprintln!("[ruzt] failed to switch space: {err}");
                }
            }
            UserEvent::DownloadsFolder => {
                open_download_path(&downloads_dir().display().to_string())
            }
            UserEvent::DownloadStarted { tab_id, path } => {
                if let Some(tab) = app.tabs.iter_mut().find(|t| t.record.id.0 == tab_id) {
                    tab.record.has_download_or_upload = true;
                }
                let id = app.next_download_id;
                app.next_download_id += 1;
                let label = std::path::Path::new(&path)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                app.add_download(DownloadItem {
                    id,
                    label,
                    status: "Downloading".into(),
                    detail: path,
                    kind: "http",
                });
            }
            UserEvent::DownloadFinished {
                tab_id,
                path,
                success,
            } => {
                if let Some(tab) = app.tabs.iter_mut().find(|t| t.record.id.0 == tab_id) {
                    tab.record.has_download_or_upload = app
                        .pending_downloads
                        .borrow()
                        .0
                        .iter()
                        .any(|(id, _, _)| *id == tab_id);
                }
                if let Some(item) = app
                    .downloads
                    .iter_mut()
                    .rev()
                    .find(|d| d.kind == "http" && d.detail == path)
                {
                    item.status = if success { "Completed" } else { "Failed" }.into();
                }
                app.sync_chrome();
            }
            UserEvent::PrivateTorrent(data) => {
                app.magnet_error = torrent::private_file(&data)
                    .and_then(|source| app.queue_torrent(source, "Private torrent".into()))
                    .err();
                app.sync_chrome();
            }
            UserEvent::TorrentAdd(magnet) => {
                app.magnet_error = app.add_magnet(magnet).err();
                app.sync_chrome();
                if app.magnet_error.is_none() {
                    if let Some(view) = &app.panel_view {
                        let _ =
                            view.evaluate_script("document.getElementById('magnet').value = ''");
                    }
                }
            }
            UserEvent::TorrentProgress { id, label, status } => {
                if let Some(item) = app.downloads.iter_mut().find(|d| d.id == id) {
                    item.label = label;
                    item.status = status;
                    if app.panel == Some(Panel::Downloads) {
                        app.sync_chrome();
                    }
                }
            }
            UserEvent::TorrentError { id, msg } => {
                if let Some(item) = app.downloads.iter_mut().find(|d| d.id == id) {
                    item.status = format!("Failed: {msg}");
                    app.sync_chrome();
                }
            }
            UserEvent::OpenDownload(id) => {
                if let Some(item) = app.downloads.iter().find(|d| d.id == id) {
                    if !item.detail.is_empty() {
                        open_download_path(&item.detail);
                    }
                }
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn set_history_cache(view: &WebView, enabled: bool) {
    use webkit2gtk::{SettingsExt, WebViewExt};
    use wry::WebViewExtUnix;
    if let Some(settings) = view.webview().settings() {
        settings.set_enable_page_cache(enabled);
    }
}

impl App {
    fn new(proxy: EventLoopProxy<UserEvent>) -> Self {
        #[cfg(not(target_os = "linux"))]
        adblock::init();
        let settings = load_settings();
        #[cfg(target_os = "linux")]
        let memory = linux_memory();
        #[cfg(target_os = "linux")]
        let total = memory.map_or(8192, |(total, _)| total);
        #[cfg(not(target_os = "linux"))]
        let total = 8192;
        Self {
            #[cfg(target_os = "linux")]
            history_cache: !settings.memory_saver
                && memory.is_none_or(|(total, free)| keep_history_cache(total, free, true)),
            proxy: Some(proxy),
            settings,
            #[cfg(target_os = "linux")]
            theme_dark: gtk_prefers_dark(),
            sidebar_width: SIDEBAR_W,
            spaces: default_spaces(),
            active_space: 1,
            next_tab_id: 1,
            next_handle: 1,
            budget: Some(MemoryBudget::for_system(total, PerformanceMode::Balanced)),
            extensions_list: extensions::init_extensions(),
            ..Self::default()
        }
    }

    #[cfg(target_os = "linux")]
    fn refresh_history_cache(&mut self, memory: impl FnOnce() -> Option<(u64, u64)>) {
        let enabled = !self.settings.memory_saver
            && memory()
                .is_none_or(|(total, free)| keep_history_cache(total, free, self.history_cache));
        if self.history_cache != enabled {
            self.history_cache = enabled;
            for view in self.tabs.iter().filter_map(|tab| tab.view.as_ref()) {
                set_history_cache(view, enabled);
            }
        }
    }

    fn check_for_updates(&mut self) {
        if cfg!(test)
            || !self.settings.update_check
            || self
                .last_update_check
                .is_some_and(|t| t.elapsed().as_secs() < UPDATE_INTERVAL)
        {
            return;
        }
        self.last_update_check = Some(Instant::now());
        if let Some(proxy) = self
            .proxy
            .as_ref()
            .filter(|_| update_check_enabled(&self.settings))
        {
            spawn_update_check(proxy.clone());
        }
    }

    fn viewport_changed(&mut self) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        let size = window.content_size();
        if size.width <= 1 || size.height <= 1 {
            return;
        }
        if self.tabs.is_empty() {
            if let Err(err) = self.init_views() {
                fatal_exit(&format!("failed to open browser views: {err}"));
            }
        } else {
            self.layout_all();
        }
    }

    fn build_chrome(&self, template: &str, visible: bool, bounds: Rect) -> wry::Result<WebView> {
        let window = self.window.as_ref().expect("window before views");
        let theme = if self.theme_dark { "dark" } else { "light" };
        let proxy = self.proxy.as_ref().expect("event loop proxy");
        // WebView2 disallows sharing a data folder between environments
        // with different extension settings. Keep trusted UI out of the
        // tab environment entirely.
        #[cfg(target_os = "windows")]
        let mut context = wry::WebContext::new(Some(config_dir_path().join("chrome-webview")));
        let proxy = proxy.clone();
        // Expand the small template without copying the stylesheet into a second buffer.
        let (head, rest) = template.split_once("__CHROME_CSS__").expect("chrome style");
        let (body, end) = rest.split_once("__CHROME_JS__").expect("chrome script");
        let mut html = String::with_capacity(template.len() + CHROME_CSS.len() + CHROME_JS.len());
        html.push_str(&head.replace("__THEME__", theme));
        html.push_str(CHROME_CSS);
        html.push_str(body);
        html.push_str(CHROME_JS);
        html.push_str(end);
        #[cfg(target_os = "windows")]
        let builder = WebViewBuilder::new_with_web_context(&mut context);
        #[cfg(not(target_os = "windows"))]
        let builder = WebViewBuilder::new();
        // Only bundled UI shares the toolbar's ephemeral WebKit process.
        // Tabs and previews must never join this privileged renderer.
        #[cfg(target_os = "linux")]
        let builder = if let Some(bar) = &self.topbar {
            use wry::{WebViewBuilderExtUnix, WebViewExtUnix};
            builder.with_related_view(bar.webview())
        } else {
            builder
        };
        #[cfg(not(target_os = "linux"))]
        let builder = builder.with_html(html);
        let view = window.build_view(
            builder
                .with_visible(visible)
                .with_incognito(true)
                .with_background_color(chrome_background(self.theme_dark))
                .with_focused(false)
                .with_navigation_handler(|url| url == "about:blank")
                .with_ipc_handler(move |req: wry::http::Request<String>| {
                    if let Some(event) = chrome_ipc_event(req.body()) {
                        let _ = proxy.send_event(event);
                    }
                }),
            bounds,
        )?;
        #[cfg(target_os = "linux")]
        {
            use webkit2gtk::{
                CacheModel, HardwareAccelerationPolicy, SettingsExt, WebContextExt, WebViewExt,
            };
            use wry::WebViewExtUnix;
            // Bundled controls have no browsing history, media or 3D content.
            // Configure them before first paint; never apply this to site views.
            let raw = view.webview();
            if template == PANEL_HTML {
                use gtk::prelude::WidgetExt;
                raw.set_widget_name("ruzt-tools");
            }
            if self.topbar.is_none() {
                if let Some(context) = raw.context() {
                    context.set_cache_model(CacheModel::DocumentViewer);
                }
            }
            if let Some(settings) = raw.settings() {
                settings.set_enable_page_cache(false);
                settings.set_enable_webgl(false);
                settings.set_enable_webaudio(false);
                settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Never);
            }
            view.load_html(&html)?;
        }
        #[cfg(target_os = "windows")]
        connect_windows_shortcuts(&view, self.proxy.as_ref().unwrap().clone());
        Ok(view)
    }

    fn init_toolbar(&mut self, header: Rect) -> wry::Result<()> {
        let bar = self.build_chrome(TOPBAR_HTML, true, header)?;
        #[cfg(target_os = "linux")]
        {
            use gtk::prelude::*;
            use wry::WebViewExtUnix;
            bar.webview().set_widget_name("ruzt-toolbar");
            self.window.as_ref().unwrap().capture_drag_press(&bar);
        }
        self.topbar = Some(bar);
        Ok(())
    }

    fn init_views(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        #[cfg(not(target_os = "linux"))]
        self.init_toolbar(self.regions(self.window.as_ref().unwrap().content_size()).0)?;
        let mut args = std::env::args_os().skip(1).peekable();
        let private = args.next_if(|arg| arg == "--private").is_some();
        let start =
            start_url_override().or_else(|| args.next().and_then(|arg| launch_url(arg.to_str()?)));
        self.private_window = private;
        let saved = if private {
            None
        } else {
            self.restore_session_data()
        };
        if private {
            self.open_tab(start.filter(|s| web_url(s).is_some()), PRIVATE)?;
        } else if let Some(start) = start {
            let url = normalize_with(&start, &self.settings.search_engine)
                .ok_or("RUZT_START_URL is not a valid web address")?;
            if let Some(id) = saved.filter(|id| {
                self.tabs
                    .iter()
                    .any(|tab| tab.record.id == *id && tab.record.url == url)
            }) {
                self.switch_tab(id)?;
            } else {
                self.add_tab(Some(url))?;
            }
        } else if !welcome_marker_path().is_file() {
            self.open_setup()?;
        } else if matches!(self.settings.startup.as_str(), "newtab" | "home") {
            let target = if self.settings.startup == "newtab" {
                NEW_TAB_URL.to_string()
            } else {
                start_url_for(&self.settings.search_engine)
            };
            if let Some(id) = self
                .tabs
                .iter()
                .find(|t| t.record.space_id.0 == self.active_space && t.record.url == target)
                .map(|t| t.record.id)
            {
                self.switch_tab(id)?;
            } else {
                self.add_tab(Some(target))?;
            }
        } else if let Some(id) = saved {
            self.switch_tab(id)?;
            startup_log("session restored");
        } else {
            self.add_tab(Some(start_url_for(&self.settings.search_engine)))?;
        }
        self.ensure_sidebar()?;
        self.focus_address_pending = self
            .active_tab
            .and_then(|id| self.tabs.iter().find(|t| t.record.id == id))
            .is_some_and(|t| t.record.url != WELCOME_SENTINEL);
        if self.topbar_ready {
            self.handle(UserEvent::ToolbarReady);
        }
        startup_log("views ready");
        Ok(())
    }

    fn tick(&mut self) {
        self.check_for_updates();
        // Both pressure checks can be due together. Read /proc only on first use.
        #[cfg(target_os = "linux")]
        let memory = std::cell::LazyCell::new(linux_memory);
        #[cfg(target_os = "linux")]
        if self.prepared.as_ref().is_some_and(|p| {
            p.started.elapsed().as_secs() >= 10
                || memory.is_some_and(|(total, free)| !keep_history_cache(total, free, true))
        }) {
            self.prepared = None;
        }
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        if self
            .last_tab_drop
            .is_some_and(|t| t.elapsed().as_secs() >= 10)
        {
            self.last_tab_drop = None;
            trim_heap();
        }
        #[cfg(target_os = "linux")]
        if self
            .last_cache_check
            .is_none_or(|t| t.elapsed().as_secs() >= 10)
        {
            self.last_cache_check = Some(Instant::now());
            self.refresh_history_cache(|| *memory);
        }
        if self.active_tab.is_some() {
            if cfg!(target_os = "linux") && self.tabs.len() == 1 {
                self.save_session_if_changed();
            } else {
                self.memory_pass();
            }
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
        self.check_for_updates();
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
                let command = self.modifiers.super_key() && !self.modifiers.alt_key();
                if let Some(event) = browser_shortcut(key, command, self.modifiers.shift_key()) {
                    self.handle(event);
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        // Unrelated events must not push back a pending session save.
        let deadline = match self.next_maintenance {
            Some(deadline) if deadline > now => deadline,
            _ => {
                self.tick();
                now + std::time::Duration::from_secs(5)
            }
        };
        self.next_maintenance = Some(deadline);
        event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(deadline));
    }
}

#[cfg(target_os = "windows")]
fn set_windows_memory_target(view: &WebView, visible: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use windows::core::Interface;
    use wry::WebViewExtWindows;

    // Older Evergreen runtimes only support the visibility hint. Never suspend
    // the renderer: background media, forms and transfers must remain live.
    let Ok(core) = view.webview().cast::<ICoreWebView2_19>() else {
        return;
    };
    let level = if visible {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
    } else {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
    };
    // SAFETY: the view and its COM interface belong to this UI thread.
    if let Err(err) = unsafe { core.SetMemoryUsageTargetLevel(level) } {
        eprintln!("[ruzt] WebView2 memory hint unavailable: {err}");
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
            key if key
                == u32::from(windows::Win32::UI::Input::KeyboardAndMouse::VK_OEM_COMMA.0) =>
            {
                ","
            }
            key @ (48..=57 | 65..=90) => (key as u8 as char).encode_utf8(&mut buffer),
            _ => return Ok(()),
        };
        let down = |key: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY| unsafe {
            GetKeyState(i32::from(key.0)) < 0
        };
        let Some(event) = browser_shortcut(key, down(VK_CONTROL) && !down(VK_MENU), down(VK_SHIFT))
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
fn linux_shortcut(key: gtk::gdk::keys::Key, state: gtk::gdk::ModifierType) -> Option<UserEvent> {
    use gtk::gdk::{keys::constants, ModifierType};

    // Ignore Caps/Num Lock, but never turn AltGr or desktop shortcuts into commands.
    let state = state - ModifierType::LOCK_MASK - ModifierType::MOD2_MASK;
    if state == ModifierType::MOD1_MASK {
        return match key {
            constants::Left | constants::KP_Left => Some(UserEvent::Back),
            constants::Right | constants::KP_Right => Some(UserEvent::Forward),
            _ => None,
        };
    }
    if state.is_empty() {
        return match key {
            constants::F5 => Some(UserEvent::Reload),
            constants::F11 => Some(UserEvent::WinFull),
            constants::Escape => Some(UserEvent::Escape),
            _ => None,
        };
    }
    if state - ModifierType::SHIFT_MASK != ModifierType::CONTROL_MASK {
        return None;
    }
    let shift = state.contains(ModifierType::SHIFT_MASK);
    match key {
        constants::Tab | constants::KP_Tab | constants::ISO_Left_Tab => Some(UserEvent::CycleTab {
            backwards: shift || key == constants::ISO_Left_Tab,
        }),
        // GDK already resolved Shift for layouts where + or 0 needs it.
        constants::plus | constants::equal | constants::KP_Add | constants::KP_Equal => {
            Some(UserEvent::Zoom(10))
        }
        constants::minus | constants::KP_Subtract => Some(UserEvent::Zoom(-10)),
        constants::_0 | constants::KP_0 => Some(UserEvent::Zoom(0)),
        _ => browser_shortcut(key.to_unicode()?.encode_utf8(&mut [0; 4]), true, shift),
    }
}

#[cfg(target_os = "linux")]
fn connect_linux_shortcuts(
    window: &gtk::ApplicationWindow,
    proxy: EventLoopProxy<UserEvent>,
    startup_keys: StartupKeys,
) {
    use gtk::{glib::Propagation, prelude::*};

    // GTK maps the window before WebKit has loaded the address input. Hold
    // early key events only until ToolbarReady, never replay into a site.
    let queue = move |event: &gtk::gdk::EventKey| {
        if let Some(keys) = startup_keys.borrow_mut().as_mut() {
            if keys.len() < 512 {
                keys.push(event.clone());
            }
            Propagation::Stop
        } else {
            Propagation::Proceed
        }
    };
    let held = std::rc::Rc::new(RefCell::new(std::collections::HashSet::new()));
    let pressed = held.clone();
    let queue_press = queue.clone();
    window.connect_key_press_event(move |window, event| {
        let Some(action) = linux_shortcut(event.keyval(), event.state()) else {
            return queue_press(event);
        };
        // Toolbar shortcuts must not overtake queued WebKit edits.
        if matches!(action, UserEvent::FocusAddress | UserEvent::NewTab(None))
            && window
                .focused_widget()
                .is_some_and(|w| w.widget_name() == "ruzt-toolbar")
        {
            return Propagation::Proceed;
        }
        // Let sites and the address field handle Escape too, but not a tool
        // input whose panel is about to be hidden.
        let pass_escape = matches!(action, UserEvent::Escape)
            && !window
                .focused_widget()
                .is_some_and(|w| w.widget_name() == "ruzt-tools");
        if pressed.borrow_mut().insert(event.hardware_keycode()) {
            let _ = proxy.send_event(action);
        }
        if pass_escape {
            Propagation::Proceed
        } else {
            Propagation::Stop
        }
    });
    let released = held.clone();
    window.connect_key_release_event(move |_, event| {
        released.borrow_mut().remove(&event.hardware_keycode());
        queue(event)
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

#[cfg(target_os = "linux")]
fn portal_scheme(value: gtk::glib::Variant) -> Option<u32> {
    // Support both the legacy Read wrapper and an unboxed integer.
    if value.is::<gtk::glib::Variant>() {
        value.as_variant()?.get()
    } else {
        value.get()
    }
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn portal_scheme_accepts_read_and_change_values() {
    use gtk::prelude::*;
    assert_eq!(portal_scheme(1u32.to_variant().to_variant()), Some(1));
    assert_eq!(portal_scheme(2u32.to_variant()), Some(2));
    assert_eq!(portal_scheme(0u32.to_variant()), Some(0));
    assert_eq!(portal_scheme("dark".to_variant()), None);
}

/// Read once per portal owner; GTK and GSettings remain live fallbacks.
#[cfg(target_os = "linux")]
fn watch_system_theme(app: &App, proxy: EventLoopProxy<UserEvent>) {
    use gtk::{gio, glib, prelude::*};
    const APPEARANCE: &str = "org.freedesktop.appearance";
    const KEY: &str = "color-scheme";

    let scheme = Rc::new(Cell::new(None));
    let refresh = {
        let scheme = scheme.clone();
        let last = Rc::new(Cell::new(app.theme_dark));
        move || {
            let dark = match scheme.get() {
                Some(1) => true,
                Some(2) => false,
                _ => gtk_prefers_dark(),
            };
            if last.replace(dark) != dark {
                let _ = proxy.send_event(UserEvent::SystemTheme(dark));
            }
        }
    };
    DESKTOP_SETTINGS.with(|desktop| {
        if let Some(settings) = desktop {
            let changed = refresh.clone();
            settings.connect_changed(None, move |_, key| {
                if matches!(key, KEY | "gtk-theme") {
                    changed();
                }
            });
            // GSettings signals require a read after connecting.
            refresh();
        }
    });
    if let Some(settings) = gtk::Settings::default() {
        let changed = refresh.clone();
        settings.connect_gtk_theme_name_notify(move |_| changed());
    }
    let portal = app.theme_portal.clone();
    glib::MainContext::default().spawn_local(async move {
        let Ok(bus) = gio::DBusProxy::for_bus_future(
            gio::BusType::Session,
            gio::DBusProxyFlags::DO_NOT_LOAD_PROPERTIES,
            None,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
        )
        .await
        else {
            return;
        };
        let changed = refresh.clone();
        let current = scheme.clone();
        bus.connect_local("g-signal", false, move |args| {
            if args[2].get::<&str>().ok()? == "SettingChanged" {
                let params = args[3].get::<glib::Variant>().ok()?;
                if params.try_child_value(0)?.str()? == APPEARANCE
                    && params.try_child_value(1)?.str()? == KEY
                {
                    current.set(Some(portal_scheme(params.try_child_value(2)?)?));
                    changed();
                }
            }
            None
        });
        let read = move |bus: &gio::DBusProxy| {
            scheme.set(None);
            let Some(owner) = bus.name_owner() else {
                refresh();
                return;
            };
            let scheme = scheme.clone();
            let refresh = refresh.clone();
            let source = bus.clone();
            bus.call(
                "Read",
                Some(&(APPEARANCE, KEY).to_variant()),
                gio::DBusCallFlags::NONE,
                2000,
                None::<&gio::Cancellable>,
                move |reply| {
                    // Never overwrite a newer signal or a replacement portal's state.
                    if scheme.get().is_some() || source.name_owner().as_ref() != Some(&owner) {
                        return;
                    }
                    let value = reply.ok().and_then(|reply| {
                        let (value,) = reply.get::<(glib::Variant,)>()?;
                        portal_scheme(value)
                    });
                    scheme.set(value);
                    refresh();
                },
            );
        };
        read(&bus);
        bus.connect_notify_local(Some("g-name-owner"), move |bus, _| read(bus));
        let _ = portal.set(bus);
    });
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
    // Only the icon gates window creation. Parse cached lists while GTK builds
    // the window and isolated toolbar, before any site view can be created.
    let (icon_tx, icon_rx) = std::sync::mpsc::sync_channel(1);
    let filters = std::thread::spawn(move || {
        let _ = icon_tx.send(window_icon());
        adblock::init()
    });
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
    watch_system_theme(&app, proxy.clone());
    app.last_cache_check = Some(Instant::now());
    let size = gtk::gdk::Display::default()
        .and_then(|display| display.primary_monitor().or_else(|| display.monitor(0)))
        .map(|monitor| {
            let work = monitor.workarea();
            initial_window_size(LogicalSize::new(work.width(), work.height()))
        })
        .unwrap_or(DEFAULT_WINDOW);
    let icon = icon_rx.recv().expect("startup icon loading failed");
    let win = WindowBuilder::new()
        .with_title("Ruzt Browser")
        .with_inner_size(size)
        .with_min_inner_size(MIN_WINDOW)
        .with_visible(false)
        .with_window_icon(icon)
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
    // Let GLib coalesce maintenance with other whole-second wakeups.
    gtk::glib::timeout_add_seconds_local(5, move || {
        let _ = maintenance_proxy.send_event(UserEvent::MaintenanceTick);
        gtk::glib::ControlFlow::Continue
    });
    app.startup_keys.replace(Some(Vec::new()));
    connect_linux_shortcuts(gtk_window, proxy, app.startup_keys.clone());
    let gtk_window = gtk_window.clone();
    app.window = Some(PlatformWindow::new(win, layout));
    // Start the isolated toolbar process while WebKit compiles the filter.
    // Site creation still waits for both the filter and a real GTK allocation.
    app.init_toolbar(app.regions(size).0)
        .unwrap_or_else(|err| fatal_exit(&format!("failed to open toolbar: {err}")));
    let filters = filters.join().expect("startup filter loading failed");
    app.network_filter = adblock::linux::compile(filters)
        .map_err(|err| eprintln!("[ruzt] network filter unavailable: {err}"))
        .ok();
    gtk_window.show_all();
    drop(gtk_window);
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

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_shortcuts_respect_navigation_modifiers_and_reverse_tab_keysyms() {
        use gtk::gdk::{keys::constants as key, ModifierType as Mod};
        let ctrl = Mod::CONTROL_MASK;
        let shift = Mod::SHIFT_MASK;
        let alt = Mod::MOD1_MASK;
        assert!(matches!(
            linux_shortcut(key::Left, alt),
            Some(UserEvent::Back)
        ));
        assert!(matches!(
            linux_shortcut(key::Right, alt),
            Some(UserEvent::Forward)
        ));
        assert!(matches!(
            linux_shortcut(key::Tab, ctrl | Mod::MOD2_MASK),
            Some(UserEvent::CycleTab { backwards: false })
        ));
        for tab in [key::Tab, key::ISO_Left_Tab] {
            assert!(matches!(
                linux_shortcut(tab, ctrl | shift),
                Some(UserEvent::CycleTab { backwards: true })
            ));
        }
        for (key, state) in [
            (key::Left, ctrl),
            (key::Right, alt | shift),
            (key::Tab, shift),
            (key::ISO_Left_Tab, shift),
            (key::t, ctrl | alt),
            (key::w, ctrl | Mod::MOD5_MASK),
            (key::d, ctrl | Mod::SUPER_MASK),
            (key::plus, shift),
            (key::F5, shift),
            (key::Escape, ctrl),
        ] {
            assert!(linux_shortcut(key, state).is_none(), "{key:?} {state:?}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_shortcuts_handle_shifted_plus_and_keypad_zoom() {
        use gtk::gdk::{keys::constants as key, ModifierType as Mod};
        for (key, modifiers, expected) in [
            (key::plus, Mod::SHIFT_MASK, 10),
            (key::equal, Mod::empty(), 10),
            (key::KP_Add, Mod::MOD2_MASK, 10),
            (key::minus, Mod::empty(), -10),
            (key::KP_Subtract, Mod::MOD2_MASK, -10),
            (key::_0, Mod::empty(), 0),
            (key::KP_0, Mod::MOD2_MASK, 0),
        ] {
            assert!(matches!(
                linux_shortcut(key, Mod::CONTROL_MASK | modifiers),
                Some(UserEvent::Zoom(step)) if step == expected
            ));
        }
    }

    fn background_record(id: u64, url: &str, blocked: bool) -> TabRecord {
        let mut tab = TabRecord::new_saved(TabId(id), ProfileId(1), SpaceId(1), url, id);
        tab.attach_renderer(RendererHandle(id), id).unwrap();
        tab.mark_active(id).unwrap();
        tab.transition_to(TabLifecycle::Background).unwrap();
        eviction_record(&tab, blocked)
    }

    #[test]
    fn timed_discard_skips_vetoed_oldest_page_without_freeing_its_slot() {
        let tabs = [
            background_record(1, "https://example.org/editor", true),
            background_record(2, "https://example.org/article", false),
        ];
        let plan = plan_eviction(
            &tabs,
            5000,
            TabId(3),
            &[],
            &MemoryBudget::custom(None, 1, 60, 120),
            false,
        );
        assert_eq!(plan, [EvictionAction::Discard(TabId(2))]);
    }

    #[test]
    fn timed_discard_skips_drafts_and_setup_even_when_other_tabs_are_eligible() {
        let tabs = [
            background_record(1, NEW_TAB_URL, false),
            background_record(2, WELCOME_SENTINEL, false),
            background_record(3, "https://example.org/", false),
        ];
        let plan = plan_eviction(
            &tabs,
            5000,
            TabId(4),
            &[],
            &MemoryBudget::custom(None, 0, 60, 120),
            false,
        );
        assert_eq!(plan, [EvictionAction::Discard(TabId(3))]);
    }

    #[test]
    fn long_titles_keep_whole_characters_without_copying_page_queries_into_tab_lists() {
        let mut app = App::default();
        let mut record = TabRecord::new_saved(
            TabId(1),
            ProfileId(1),
            SpaceId(1),
            "https://example.org/?query=detail",
            0,
        );
        record.title = short_title(&"語".repeat(300)).to_owned();
        app.tabs.push(TabView {
            record,
            view: None,
            icon: None,
            shown: Cell::new(false),
            block_capture: Default::default(),
            #[cfg(target_os = "linux")]
            visibility_epoch: Cell::new(0),
            #[cfg(target_os = "linux")]
            local_start: false,
            #[cfg(target_os = "linux")]
            saved_navigation: None,
            #[cfg(target_os = "linux")]
            idle_checked: Cell::new(false),
            #[cfg(target_os = "linux")]
            load_failed: false,
        });
        for tasks in [false, true] {
            let mut payload = String::new();
            app.write_tab_json(&mut payload, &app.tabs[0], tasks, "null");
            let row: serde_json::Value = serde_json::from_str(&payload).unwrap();
            assert_eq!(row["title"], "語".repeat(256));
            assert!(!payload.contains("query=detail"));
        }
        assert_eq!(
            app.session_data().tabs[0].url,
            "https://example.org/?query=detail"
        );
    }

    #[test]
    fn repeated_icons_reference_visible_rows_not_global_tab_indices() {
        let mut app = App {
            active_space: 1,
            ..Default::default()
        };
        for (id, space) in [(1, 2), (2, 1), (3, 1)] {
            app.tabs.push(TabView {
                record: TabRecord::new_saved(
                    TabId(id),
                    ProfileId(1),
                    SpaceId(space),
                    "https://example.org/",
                    0,
                ),
                icon: Some(Rc::from("data:image/png;base64,AA==")),
                view: None,
                shown: Cell::new(false),
                block_capture: Default::default(),
                #[cfg(target_os = "linux")]
                visibility_epoch: Cell::new(0),
                #[cfg(target_os = "linux")]
                local_start: false,
                #[cfg(target_os = "linux")]
                saved_navigation: None,
                #[cfg(target_os = "linux")]
                idle_checked: Cell::new(false),
                #[cfg(target_os = "linux")]
                load_failed: false,
            });
        }
        let mut list = String::new();
        app.write_visible_tabs(&mut list);
        let rows: serde_json::Value = serde_json::from_str(&format!("[{list}]")).unwrap();
        assert_eq!(rows[0]["icon"], "data:image/png;base64,AA==");
        assert_eq!(rows[1]["icon"], 0);
        app.settings.tab_icons = "letters".into();
        list.clear();
        app.write_visible_tabs(&mut list);
        assert!(!list.contains("data:image"));
    }

    #[test]
    fn library_excludes_internal_and_credentialed_pages() {
        for address in [
            NEW_TAB_URL,
            WELCOME_SENTINEL,
            "file:///tmp/local",
            "https://alice:password@example.org/",
            "javascript:alert(1)",
        ] {
            assert!(!library_url(address));
        }
        assert!(library_url("https://example.org/path?q=rust#intro"));
    }

    #[test]
    fn idle_session_detects_pin_title_and_workspace_edits() {
        let mut app = App {
            spaces: default_spaces(),
            ..App::default()
        };
        app.tabs.push(TabView {
            block_capture: Default::default(),
            record: TabRecord::new_saved(TabId(1), ProfileId(1), SpaceId(1), NEW_TAB_URL, 0),
            view: None,
            icon: None,
            shown: Cell::new(false),
            #[cfg(target_os = "linux")]
            visibility_epoch: Cell::new(0),
            #[cfg(target_os = "linux")]
            local_start: false,
            #[cfg(target_os = "linux")]
            saved_navigation: None,
            #[cfg(target_os = "linux")]
            idle_checked: Cell::new(false),
            #[cfg(target_os = "linux")]
            load_failed: false,
        });
        app.saved_session = Some(app.session_data());
        assert!(!app.session_changed());
        app.tabs[0].record.pinned = true;
        assert!(app.session_changed());
        app.saved_session = Some(app.session_data());
        app.tabs[0].record.title = "Changed".into();
        assert!(app.session_changed());
        app.saved_session = Some(app.session_data());
        app.spaces[0].name = "Renamed".into();
        assert!(app.session_changed());
    }

    #[test]
    fn session_drops_unsafe_addresses_and_their_titles() {
        for address in [
            "javascript:alert(1)",
            "data:text/plain,test",
            "https://a:secret@site.test/",
        ] {
            assert_eq!(session_page(address, address), (NEW_TAB_URL, ""));
        }
        let site = "https://example.com/project#work";
        assert_eq!(session_page(site, "Editor"), (site, "Editor"));
    }

    #[test]
    fn private_urls_never_enter_saved_or_suggested_tabs() {
        let mut app = App {
            active_space: 1,
            active_tab: Some(TabId(2)),
            ..App::default()
        };
        for (id, profile, url) in [
            (1, ProfileId(1), "https://public.example/"),
            (2, PRIVATE, "https://private.example/"),
        ] {
            app.tabs.push(TabView {
                record: TabRecord::new_saved(TabId(id), profile, SpaceId(1), url, 0),
                view: None,
                icon: None,
                shown: Cell::new(false),
                block_capture: Default::default(),
                #[cfg(target_os = "linux")]
                visibility_epoch: Cell::new(0),
                #[cfg(target_os = "linux")]
                local_start: false,
                #[cfg(target_os = "linux")]
                saved_navigation: None,
                #[cfg(target_os = "linux")]
                idle_checked: Cell::new(false),
                #[cfg(target_os = "linux")]
                load_failed: false,
            });
        }
        app.settings
            .blocked_capture
            .insert("https://public.example".into());
        let tab = &app.tabs[0];
        for (address, blocked) in [
            ("https://public.example:443/a", true),
            ("https://public.example:444", false),
            ("https://sub.public.example", false),
            ("http://public.example", false),
        ] {
            tab.update_capture(&app.settings, favicon_origin(address).as_deref());
            assert_eq!(
                tab.block_capture.load(std::sync::atomic::Ordering::Relaxed),
                blocked
            );
        }
        assert!(app.address_suggestions("public.example").is_empty());
        app.remember_page(2, "https://private.example/");
        assert!(app.history.is_empty());
        let saved = app.session_data();
        assert_eq!(saved.active_tab, Some(1));
        assert_eq!(saved.tabs.len(), 1);
        app.saved_session = Some(saved);
        app.active_tab = Some(TabId(1));
        assert!(app.address_suggestions("private.example").is_empty());
        assert!(!app.session_changed());
    }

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
        let (header, sidebar, page, _) = app.regions(LogicalSize::new(480, 320));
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
        let (_, sidebar, page, _) = app.regions(LogicalSize::new(480, 320));
        assert!(sidebar.is_none());
        assert_eq!(coords(page), (0, 224, 480, 96));
        for layout in ["sidebar", "tabstrip"] {
            app.settings.layout = layout.to_string();
            for width in [468, 480, 800, 1100, 1568] {
                let size = LogicalSize::new(width, 320);
                for mode in [SidebarMode::Full, SidebarMode::Icons, SidebarMode::Hidden] {
                    app.sidebar_mode = mode;
                    app.panel = None;
                    let (_, left, content, _) = app.regions(size);
                    for panel in [
                        Panel::Menu,
                        Panel::Translate,
                        Panel::Settings,
                        Panel::Downloads,
                        Panel::Adblock,
                        Panel::Extensions,
                        Panel::Tasks,
                        Panel::Bookmarks,
                        Panel::History,
                        #[cfg(target_os = "linux")]
                        Panel::Find,
                    ] {
                        app.panel = Some(panel);
                        let (_, rail, page, right) = app.regions(size);
                        assert_eq!(rail.map(coords), left.map(coords));
                        let (x, y, w, h) = coords(page);
                        assert_eq!(x, coords(content).0);
                        assert!(w > 0 && h >= 96);
                        assert_eq!(coords(right.unwrap()), (x + w, y, width - x - w, h));
                    }
                }
            }
        }
    }

    #[test]
    fn launcher_opens_web_links_but_does_not_execute_or_search_arguments() {
        assert_eq!(
            launch_url("https://example.org/path?q=a%20b").as_deref(),
            Some("https://example.org/path?q=a%20b")
        );
        assert_eq!(launch_url("javascript:alert(1)"), None);
        assert_eq!(launch_url("--new-window"), None);
    }

    #[test]
    fn downloads_reserve_names_and_match_missing_paths_per_tab() {
        let mut pending = PendingDownloads::default();
        let dir = std::env::temp_dir().join(format!("ruzt-check-{}", std::process::id()));
        let name = std::path::Path::new("report.pdf");
        let url = "https://example.org/get?id=2";
        let first = unique_download_path(&dir, name, &pending);
        pending.0.push((1, url.into(), first.clone()));
        let second = unique_download_path(&dir, name, &pending);
        assert_eq!(second, dir.join("report (1).pdf"));
        pending.0.push((2, url.into(), second.clone()));
        assert_eq!(pending.finish(2, url, None), Some(second));
        assert_eq!(pending.finish(1, url, Some(&first)), Some(first));
        assert!(pending.0.is_empty());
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
    fn update_cache_expires_after_one_day_or_clock_rollback() {
        assert!(update_cache_fresh(100, 86499));
        assert!(!update_cache_fresh(100, 86500));
        assert!(!update_cache_fresh(100, 99));
    }

    #[test]
    fn partial_settings_can_disable_update_checks() {
        let settings: Settings = serde_json::from_str(r#"{"update_check":false}"#).unwrap();
        assert!(!settings.update_check);
        let legacy: Settings = serde_json::from_str(r#"{"search_engine":"duckduckgo"}"#).unwrap();
        assert_eq!(legacy.search_engine, "duckduckgo");
        assert!(legacy.update_check);
    }

    #[test]
    fn workspaces_restore_legacy_defaults_and_reject_duplicate_names() {
        let data: session::SessionData =
            serde_json::from_str(r#"{"version":1,"active_space":1,"active_tab":null,"tabs":[]}"#)
                .unwrap();
        assert_eq!(data.spaces.len(), 3);
        let mut app = App {
            spaces: data.spaces,
            ..App::default()
        };
        assert!(app.edit_space(0, "work".into()).is_err());
        assert!(app.edit_space(0, String::new()).is_err());
        assert!(app.edit_space(2, "Study".into()).is_err());
        assert!(app.edit_space(0, "x".repeat(41)).is_err());
        assert_eq!(app.spaces[1].name, "Work");
    }

    #[test]
    fn default_engine_opens_google_and_old_profiles_keep_their_choice() {
        let settings = Settings::default();
        assert_eq!(
            start_url_for(&settings.search_engine),
            "https://www.google.com/"
        );
        assert_eq!(
            normalize_with("ruzt browser", &settings.search_engine).as_deref(),
            Some("https://www.google.com/search?q=ruzt%20browser")
        );
        let existing: Settings = serde_json::from_str(r#"{"search_engine":"duckduckgo"}"#).unwrap();
        assert_eq!(
            start_url_for(&existing.search_engine),
            "https://duckduckgo.com/"
        );
    }

    #[test]
    fn address_input_distinguishes_sites_from_queries_and_invalid_urls() {
        for (input, result) in [
            (" YouTube ", Some("https://www.youtube.com/")),
            ("LOCALHOST", Some("https://localhost/")),
            (
                "café + 50%",
                Some("https://www.google.com/search?q=caf%C3%A9%20%2B%2050%25"),
            ),
            ("localhost:8080/path", Some("https://localhost:8080/path")),
            ("[::1]:8080/path", Some("https://[::1]:8080/path")),
            (
                "http://127.0.0.1:8080/path",
                Some("http://127.0.0.1:8080/path"),
            ),
            ("about:blank", Some(NEW_TAB_URL)),
            ("42", Some("https://www.google.com/search?q=42")),
            (
                "notes https://example.com",
                Some("https://www.google.com/search?q=notes%20https%3A%2F%2Fexample.com"),
            ),
            ("https://[bad", None),
            ("ftp://example.com", None),
        ] {
            assert_eq!(
                normalize_with(input, "google").as_deref(),
                result,
                "{input}"
            );
        }
    }

    #[test]
    fn favicon_uses_page_origin_not_credentials_or_page_path() {
        assert_eq!(
            favicon_origin("https://user:password@Example.com:8443/a?private=1").as_deref(),
            Some("https://example.com:8443")
        );
    }

    #[test]
    fn favicon_rejects_invalid_input_and_stale_origins() {
        assert!(document_icon("data:image/svg+xml,<svg/>").is_none());
        assert!(document_icon("data:image/png;base64,YmFk").is_none());
        let mut app = App::default();
        app.cache_icon("https://one.test".into(), "icon".into());
        #[cfg(not(target_os = "linux"))]
        app.handle(UserEvent::Favicon {
            origin: "https://one.test".into(),
            icon: None,
        });
        assert_eq!(&*app.favicon_cache["https://one.test"], "icon");
        #[cfg(not(target_os = "linux"))]
        app.handle(UserEvent::Favicon {
            origin: "https://two.test".into(),
            icon: None,
        });
        assert!(!app.favicon_cache.contains_key("https://two.test"));
    }

    #[test]
    fn popup_requires_a_new_stable_release() {
        for (tag, draft, prerelease, expected) in [
            ("v0.2.0", false, false, true),
            ("v0.2.0", true, false, false),
            ("v0.2.0", false, true, false),
            ("v0.2.0-rc.1", false, false, false),
            ("v0.1.7", false, false, false),
            ("v0.1.6", false, false, false),
            ("v0.3.0+invalid", false, false, false),
        ] {
            let body = serde_json::json!({"tag_name":tag,"draft":draft,"prerelease":prerelease});
            assert_eq!(
                stable_update("0.1.7", &body.to_string()).as_deref(),
                expected.then_some(tag)
            );
        }
        assert_eq!(stable_update("0.1.7", "{}"), None);
    }

    #[test]
    fn translation_encodes_public_urls_and_rejects_private_targets() {
        for address in [
            "ruzt://newtab",
            "file:///tmp/a",
            "http://localhost/",
            "https://x.local/",
            "http://127.0.0.1/",
            "http://[::1]/",
            "https://user:pass@example.org/",
        ] {
            assert!(translation_url(address, "id").is_none());
        }
        let target = translation_url("https://example.org/news?a=1&b=2#private", "id").unwrap();
        assert_eq!(
            url::Url::parse(&target)
                .unwrap()
                .query_pairs()
                .last()
                .unwrap()
                .1,
            "https://example.org/news?a=1&b=2"
        );
        assert!(translation_url("https://example.org", "bad").is_none());
        assert!(chrome_ipc_event("translate:bad").is_none());
        assert!(
            matches!(chrome_ipc_event("translate:ja"), Some(UserEvent::Translate(lang)) if lang == "ja")
        );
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
    fn retry_preserves_scheme_even_after_certificate_failure() {
        for tls in [true, false] {
            let html = error_html_kind("https://example.com/search?q=private", tls);
            assert!(html.contains("href=\"https://example.com/search?q=private\""));
            assert!(!html.contains("href=\"http://"));
        }
        assert!(error_html_kind("http://localhost/", false).contains("href=\"http://localhost/\""));
    }

    #[test]
    fn error_page_host_has_no_scheme() {
        let html = error_html_kind("https://example.com/a/b", true);
        assert!(html.contains("<code>example.com</code>"));
    }
}
