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
//!   extensions dir (see `extensions` module); macOS/Linux report honestly
//!   that loading is not available in this build. Adblocking not wired yet.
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

mod extensions;

const CHROME_H: f64 = 78.0; // tab strip (30) + address row (48)
const HOME_URL: &str = "https://duckduckgo.com/";

/// Start page: `RUZT_START_URL` override (testing/packaging), else HOME_URL.
fn home_url() -> String {
    match std::env::var("RUZT_START_URL") {
        Ok(v) if !v.trim().is_empty() => v,
        _ => HOME_URL.to_string(),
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
    ExtMessage { tab_id: u64, body: String }, // extension-runtime IPC (macOS/Linux)
}

struct TabView {
    record: TabRecord,
    view: Option<WebView>, // None == discarded/unloaded (metadata only)
}

#[derive(Default)]
struct App {
    window: Option<Window>,
    chrome: Option<WebView>,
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

const CHROME_HTML: &str = r##"<!doctype html><html><head><meta charset="utf-8">
<style>
 html,body{margin:0;padding:0;height:100%;background:#1e1e22;color:#e8e8ea;
  font:13px -apple-system,system-ui,"Segoe UI",sans-serif;overflow:hidden}
 #tabs{display:flex;align-items:center;gap:2px;height:30px;padding:0 6px;background:#17171a}
 .tab{display:flex;align-items:center;gap:6px;max-width:190px;padding:3px 8px;border-radius:6px;
  background:transparent;cursor:pointer;white-space:nowrap;overflow:hidden}
 .tab.on{background:#2c2c32}
 .tab .t{overflow:hidden;text-overflow:ellipsis}
 .tab .x{opacity:.55;padding:0 2px}
 .tab .x:hover{opacity:1}
 #newtab{cursor:pointer;padding:2px 8px;border-radius:6px;background:#2c2c32}
 #newtab:hover{background:#3a3a42}
 #row{display:flex;align-items:center;gap:6px;height:48px;padding:0 10px}
 button{background:#2c2c32;color:#e8e8ea;border:0;border-radius:8px;width:34px;height:32px;
  font-size:16px;cursor:pointer}
 button:hover{background:#3a3a42}
 #addr{flex:1;height:32px;border:0;border-radius:8px;background:#2c2c32;color:#fff;
  padding:0 12px;font-size:14px;outline:none}
 #addr:focus{background:#34343c}
 ::placeholder{color:#8a8a92}
</style></head><body>
<div id="tabs"></div>
<div id="row">
 <button id="back" title="Back">&#8592;</button>
 <button id="fwd" title="Forward">&#8594;</button>
 <button id="reload" title="Reload">&#10227;</button>
 <input id="addr" placeholder="Search or enter address" spellcheck="false">
 <button id="new" title="New tab">&#65291;</button>
 <span id="ext" title="Extensions (see log for per-platform status)" style="font-size:12px;color:#9a9aa2;padding:0 4px"></span>
</div>
<script>
 const addr=document.getElementById('addr'), tabsEl=document.getElementById('tabs');
 function post(m){ window.ipc.postMessage(m); }
 document.getElementById('back').onclick=()=>post('back');
 document.getElementById('fwd').onclick=()=>post('forward');
 document.getElementById('reload').onclick=()=>post('reload');
 document.getElementById('new').onclick=()=>post('newtab');
 addr.addEventListener('keydown',e=>{ if(e.key==='Enter'){ post('nav:'+addr.value); }});
 function renderTabs(list){
   tabsEl.innerHTML='';
   const nt=document.createElement('span'); nt.id='newtab'; nt.textContent='+';
   nt.onclick=()=>post('newtab'); tabsEl.appendChild(nt);
   for(const t of list){
     const d=document.createElement('div'); d.className='tab'+(t.on?' on':'');
     const s=document.createElement('span'); s.className='t'; s.textContent=t.title||t.url;
     s.onclick=()=>post('tab:'+t.id);
     const x=document.createElement('span'); x.className='x'; x.textContent='\u00d7';
     x.onclick=e=>{ e.stopPropagation(); post('close:'+t.id); };
     d.appendChild(s); d.appendChild(x); tabsEl.appendChild(d);
   }
 }
 function setAddress(u){ if(document.activeElement!==addr) addr.value=u; }
 function setExt(n){ const e=document.getElementById('ext'); e.textContent = n>0 ? ('\u{1F9E9}'+n) : ''; }
 function focusAddress(){ addr.focus(); addr.select(); }
</script></body></html>"##;

impl App {
    fn chrome_bounds(&self, w: f64, _h: f64) -> Rect {
        Rect {
            position: LogicalPosition::new(0.0, 0.0).into(),
            size: LogicalSize::new(w, CHROME_H).into(),
        }
    }
    fn main_bounds(&self, w: f64, h: f64) -> Rect {
        Rect {
            position: LogicalPosition::new(0.0, CHROME_H).into(),
            size: LogicalSize::new(w, (h - CHROME_H).max(1.0)).into(),
        }
    }

    fn layout_all(&self) {
        let Some(window) = &self.window else { return };
        let size = window.inner_size().to_logical::<f64>(window.scale_factor());
        if let Some(chrome) = &self.chrome {
            let _ = chrome.set_bounds(self.chrome_bounds(size.width, size.height));
        }
        let mb = self.main_bounds(size.width, size.height);
        for t in &self.tabs {
            if let Some(v) = &t.view {
                let _ = v.set_bounds(mb);
            }
        }
    }

    fn sync_chrome(&self) {
        let Some(chrome) = &self.chrome else { return };
        let list: Vec<String> = self
            .tabs
            .iter()
            .map(|t| {
                let on = Some(t.record.id) == self.active_tab;
                format!(
                    "{{\"id\":{},\"url\":{},\"title\":{},\"on\":{}}}",
                    t.record.id.0,
                    js_str(&t.record.url),
                    js_str(&t.record.title),
                    on
                )
            })
            .collect();
        let _ = chrome.evaluate_script(&format!("renderTabs([{}])", list.join(",")));
        let _ = chrome.evaluate_script(&format!("setExt({})", self.extensions_list.len()));
        if let Some(active) = self
            .active_tab
            .and_then(|id| self.tabs.iter().find(|t| t.record.id == id))
        {
            let _ = chrome.evaluate_script(&format!("setAddress({})", js_str(&active.record.url)));
        }
    }

    fn create_tab_view(&mut self, idx: usize, url: &str) -> Result<(), Box<dyn std::error::Error>> {
        let window = self.window.as_ref().expect("window before views").clone();
        let size = window.inner_size().to_logical::<f64>(window.scale_factor());
        let proxy = self
            .proxy
            .clone()
            .expect("event loop proxy set in resumed()");
        let tab_id = self.tabs[idx].record.id.0;
        let mut builder = WebViewBuilder::new()
            .with_bounds(self.main_bounds(size.width, size.height))
            .with_url(url)
            .with_navigation_handler({
                let proxy = proxy.clone();
                move |u: String| {
                    let _ = proxy.send_event(UserEvent::NavigateMain(u));
                    true
                }
            })
            .with_new_window_req_handler({
                let proxy = proxy.clone();
                move |u, _features| {
                    let _ = proxy.send_event(UserEvent::NewTab(Some(u)));
                    wry::NewWindowResponse::Deny
                }
            });
        // Ruzt Extension Runtime (injected): macOS/Linux only. Windows uses
        // native WebView2 extensions instead (apply_extension_config), so
        // injecting a chrome.* shim there would shadow the real APIs.
        #[cfg(not(target_os = "windows"))]
        {
            let ipc_proxy = proxy.clone();
            builder = builder.with_ipc_handler(move |req: wry::http::Request<String>| {
                let body = req.body().clone();
                if let Some(rest) = body.strip_prefix("ext:") {
                    eprintln!("[ruzt] ext ipc received tab={tab_id} len={}", rest.len());
                    let _ = ipc_proxy.send_event(UserEvent::ExtMessage {
                        tab_id,
                        body: rest.to_string(),
                    });
                }
            });
            builder = builder.with_initialization_script(format!("window.__ruzt_tabid={tab_id};"));
            builder = builder.with_initialization_script(
                include_str!("../assets/extension_shim.js").to_string(),
            );
            for (ext_name, src) in extensions::content_scripts_for(url, &self.extensions_list) {
                let wrapped = format!(
                    "/* ruzt-ext: {ext_name} */\n(function(){{try{{\n{src}\n}}catch(e){{console.error('[ruzt-ext {ext_name}]',e)}}}})();"
                );
                builder = builder.with_initialization_script(wrapped);
            }
        }
        let view = extensions::apply_extension_config(builder).build_as_child(&window)?;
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
            record: TabRecord::new_saved(id, ProfileId(1), SpaceId(1), start.clone(), now_s()),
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
        Ok(())
    }

    fn switch_tab(&mut self, id: TabId) -> Result<(), Box<dyn std::error::Error>> {
        if Some(id) == self.active_tab {
            return Ok(());
        }
        if let Some(cur) = self.active_tab {
            if let Some(t) = self.tabs.iter_mut().find(|t| t.record.id == cur) {
                let _ = t.record.transition_to(TabLifecycle::Background);
                if let Some(v) = &t.view {
                    hide_view_offscreen(v);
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
        if let Some(pos) = self.tabs.iter().position(|t| t.record.id == id) {
            self.tabs.remove(pos); // drops the WebView -> renderer freed
        }
        if self.active_tab == Some(id) {
            self.active_tab = self.tabs.last().map(|t| t.record.id);
            if let Some(new_active) = self.active_tab {
                let _ = self.switch_tab(new_active);
                return;
            }
        }
        self.sync_chrome();
    }

    fn active_view(&self) -> Option<&WebView> {
        let id = self.active_tab?;
        self.tabs
            .iter()
            .find(|t| t.record.id == id)
            .and_then(|t| t.view.as_ref())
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
                    &extid,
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
                if let (Some(id), Some(t)) = (
                    app.active_tab,
                    app.tabs
                        .iter_mut()
                        .find(|t| Some(t.record.id) == app.active_tab),
                ) {
                    let _ = id;
                    t.record.url = url.clone();
                    if t.record.title.is_empty() || t.record.title.starts_with("http") {
                        t.record.title = url;
                    }
                }
                app.sync_chrome();
            }
            UserEvent::ExtMessage { tab_id, body } => {
                app.handle_ext_message(tab_id, &body);
            }
        }
    }
}

impl ApplicationHandler<UserEvent> for AppWithProxy {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        // Proxy was created before run_app() in main() (winit's
        // ActiveEventLoop has no create_proxy in 0.30).
        let proxy = self.proxy.clone().expect("proxy created in main()");
        self.app.proxy = Some(proxy.clone());

        let mut attrs = WindowAttributes::default();
        attrs.title = "Ruzt Browser".to_string();
        attrs.inner_size = Some(LogicalSize::new(1280.0, 800.0).into());
        attrs.window_icon = window_icon();
        let window = match event_loop.create_window(attrs) {
            Ok(w) => w,
            Err(e) => {
                eprintln!("failed to create window: {e}");
                event_loop.exit();
                return;
            }
        };
        let size = window.inner_size().to_logical::<f64>(window.scale_factor());
        #[cfg(target_os = "linux")]
        {
            use raw_window_handle::HasWindowHandle;
            match window.window_handle() {
                Ok(h) => eprintln!("[ruzt] native window handle: {:?}", h.as_raw()),
                Err(e) => eprintln!("[ruzt] window_handle() error: {e:?}"),
            }
        }

        // Chrome bar (HTML UI, IPC back to Rust).
        let chrome_proxy = proxy.clone();
        let chrome = WebViewBuilder::new()
            .with_bounds(Rect {
                position: LogicalPosition::new(0, 0).into(),
                size: LogicalSize::new(size.width, CHROME_H).into(),
            })
            .with_html(CHROME_HTML)
            .with_ipc_handler(move |req: wry::http::Request<String>| {
                let body = req.body().clone();
                let ev = if body == "back" {
                    Some(UserEvent::Back)
                } else if body == "forward" {
                    Some(UserEvent::Forward)
                } else if body == "reload" {
                    Some(UserEvent::Reload)
                } else if body == "newtab" {
                    Some(UserEvent::NewTab(None))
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
                } else {
                    None
                };
                if let Some(ev) = ev {
                    let _ = chrome_proxy.send_event(ev);
                }
            })
            .build_as_child(&window);
        match chrome {
            Ok(c) => self.app.chrome = Some(c),
            Err(e) => eprintln!("failed to create chrome view: {e}"),
        }

        self.app.window = Some(window);
        self.app.budget = Some(MemoryBudget::for_system(
            total_ram_mib(),
            PerformanceMode::Balanced,
        ));
        self.app.next_tab_id = 1;
        self.app.next_handle = 1;
        if let Err(e) = self.app.add_tab(None) {
            eprintln!("failed to create first tab: {e}");
        }
        self.app.layout_all();
        self.app.sync_chrome();
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        self.handle(event);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(_) => self.app.layout_all(),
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
                let ctrl_or_cmd =
                    self.app.modifiers.control_key() || self.app.modifiers.super_key();
                if ctrl_or_cmd {
                    match code {
                        KeyCode::KeyL => {
                            if let Some(c) = &self.app.chrome {
                                let _ = c.evaluate_script("focusAddress()");
                            }
                        }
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

fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "linux")]
    {
        use gtk::prelude::DisplayExtManual;
        gtk::init()?;
        let backend = gtk::gdk::Display::default().map(|d| format!("{:?}", d.backend()));
        eprintln!("[ruzt] GTK backend: {backend:?}");
        if backend
            .as_deref()
            .map(|b| b.contains("Wayland"))
            .unwrap_or(false)
        {
            eprintln!("[ruzt] WARNING: Wayland + WebKitGTK-4.1 build; prefer GDK_BACKEND=x11 WINIT_UNIX_BACKEND=x11");
        }
        winit::platform::x11::register_xlib_error_hook(Box::new(|_display, error| {
            let error = error as *mut x11_dl::xlib::XErrorEvent;
            (unsafe { (*error).error_code }) == 170 // BadWindow on view teardown: ignore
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
                eprintln!(
                    "[ruzt] X11 event loop unavailable ({e:?}); falling back to default backend"
                );
                winit::event_loop::EventLoop::<UserEvent>::with_user_event().build()?
            }
        }
    };
    #[cfg(not(target_os = "linux"))]
    let event_loop = winit::event_loop::EventLoop::<UserEvent>::with_user_event().build()?;
    let proxy = event_loop.create_proxy();
    let extensions_list = extensions::init_extensions();
    let mut handler = AppWithProxy {
        app: App {
            proxy: Some(proxy.clone()),
            extensions_list,
            ..App::default()
        },
        proxy: Some(proxy),
    };
    event_loop.run_app(&mut handler)?;
    Ok(())
}
