//! Thin window abstraction so the rest of the shell is toolkit-agnostic.
//!
//! Linux parents WebKit widgets in a native GTK window on both X11 and
//! Wayland. Windows and macOS use winit and native child views.

use wry::{dpi::LogicalSize, Rect, WebView, WebViewBuilder};

#[cfg(target_os = "linux")]
pub struct PlatformWindow {
    win: tao::window::Window,
    layout: gtk::Layout,
    drag_press: std::rc::Rc<std::cell::Cell<Option<(i32, i32, u32)>>>,
}

#[cfg(not(target_os = "linux"))]
pub struct PlatformWindow {
    win: winit::window::Window,
}

impl PlatformWindow {
    #[cfg(target_os = "linux")]
    pub fn new(win: tao::window::Window, layout: gtk::Layout) -> Self {
        Self {
            win,
            layout,
            drag_press: Default::default(),
        }
    }

    #[cfg(not(target_os = "linux"))]
    pub fn new(win: winit::window::Window) -> Self {
        Self { win }
    }

    pub fn content_size(&self) -> LogicalSize<i32> {
        #[cfg(target_os = "linux")]
        {
            use gtk::prelude::*;
            LogicalSize::new(
                self.layout.allocated_width(),
                self.layout.allocated_height(),
            )
        }
        #[cfg(not(target_os = "linux"))]
        {
            let size = self
                .win
                .inner_size()
                .to_logical::<i32>(self.win.scale_factor());
            #[cfg(target_os = "windows")]
            let size = {
                let edge = self.resize_edge() * 2;
                LogicalSize::new(size.width - edge, size.height - edge)
            };
            size
        }
    }

    #[cfg(target_os = "windows")]
    fn resize_edge(&self) -> i32 {
        if self.is_maximized() || self.is_fullscreen() {
            0
        } else {
            6
        }
    }

    #[cfg(target_os = "windows")]
    pub fn resize_direction(
        &self,
        pos: winit::dpi::PhysicalPosition<f64>,
    ) -> Option<winit::window::ResizeDirection> {
        use winit::window::{CursorIcon, ResizeDirection as D};

        let scale = self.win.scale_factor();
        let pos = pos.to_logical::<i32>(scale);
        let size = self.win.inner_size().to_logical::<i32>(scale);
        let edge = self.resize_edge();
        if edge == 0 {
            return None;
        }
        let x = i8::from(pos.x >= size.width - edge) - i8::from(pos.x < edge);
        let y = i8::from(pos.y >= size.height - edge) - i8::from(pos.y < edge);
        let hit = match (x, y) {
            (-1, -1) => (D::NorthWest, CursorIcon::NwResize),
            (0, -1) => (D::North, CursorIcon::NResize),
            (1, -1) => (D::NorthEast, CursorIcon::NeResize),
            (-1, 0) => (D::West, CursorIcon::WResize),
            (1, 0) => (D::East, CursorIcon::EResize),
            (-1, 1) => (D::SouthWest, CursorIcon::SwResize),
            (0, 1) => (D::South, CursorIcon::SResize),
            (1, 1) => (D::SouthEast, CursorIcon::SeResize),
            _ => {
                self.win.set_cursor(CursorIcon::Default);
                return None;
            }
        };
        self.win.set_cursor(hit.1);
        Some(hit.0)
    }

    #[cfg(target_os = "windows")]
    pub fn begin_resize(&self, direction: winit::window::ResizeDirection) {
        if self.resize_edge() != 0 {
            let _ = self.win.drag_resize_window(direction);
        }
    }

    #[cfg(target_os = "windows")]
    fn child_bounds(&self, mut bounds: Rect) -> Rect {
        use wry::dpi::LogicalPosition;
        let edge = self.resize_edge();
        let pos = bounds.position.to_logical::<i32>(self.win.scale_factor());
        bounds.position = LogicalPosition::new(pos.x + edge, pos.y + edge).into();
        bounds
    }

    #[cfg(target_os = "linux")]
    pub fn capture_drag_press(&self, view: &WebView) {
        use gtk::prelude::*;
        use wry::WebViewExtUnix;

        let press = self.drag_press.clone();
        view.webview().connect_button_press_event(move |_, event| {
            if event.button() == 1 {
                let (x, y) = event.root();
                press.set(Some((x as i32, y as i32, event.time())));
            }
            gtk::glib::Propagation::Proceed
        });
    }

    pub fn drag_window(&self) {
        #[cfg(target_os = "linux")]
        if let Some((x, y, time)) = self.drag_press.take() {
            use gtk::prelude::*;
            use tao::platform::unix::WindowExtUnix;
            self.win.gtk_window().begin_move_drag(1, x, y, time);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = self.win.drag_window();
    }

    pub fn set_minimized(&self, minimized: bool) {
        self.win.set_minimized(minimized);
    }

    pub fn set_maximized(&self, maximized: bool) {
        self.win.set_maximized(maximized);
    }

    pub fn set_fullscreen(&self, on: bool) {
        #[cfg(target_os = "linux")]
        {
            use gtk::prelude::*;
            use tao::platform::unix::WindowExtUnix;
            let window = self.win.gtk_window();
            if on {
                window.fullscreen();
            } else {
                window.unfullscreen();
            }
        }
        #[cfg(not(target_os = "linux"))]
        self.win
            .set_fullscreen(on.then_some(winit::window::Fullscreen::Borderless(None)));
    }

    pub fn is_fullscreen(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            use gtk::prelude::*;
            use tao::platform::unix::WindowExtUnix;
            self.win
                .gtk_window()
                .window()
                .is_some_and(|w| w.state().contains(gtk::gdk::WindowState::FULLSCREEN))
        }
        #[cfg(not(target_os = "linux"))]
        {
            self.win.fullscreen().is_some()
        }
    }

    /// GtkLayout allocates children at their requested size without using
    /// those requests as the window's minimum. GtkFixed cannot shrink here.
    pub fn set_view_bounds(&self, view: &WebView, bounds: Rect) {
        #[cfg(target_os = "linux")]
        {
            use gtk::prelude::*;
            use wry::WebViewExtUnix;
            let raw = view.webview();
            let scale = f64::from(raw.scale_factor());
            let (x, y) = bounds.position.to_logical::<i32>(scale).into();
            let size = bounds.size.to_logical::<i32>(scale).into();
            if raw.size_request() != size {
                raw.set_size_request(size.0, size.1);
            }
            if (self.layout.child_x(&raw), self.layout.child_y(&raw)) != (x, y) {
                self.layout.move_(&raw, x, y);
            }
            let allocation = raw.allocation();
            if (
                allocation.x(),
                allocation.y(),
                allocation.width(),
                allocation.height(),
            ) != (x, y, size.0, size.1)
            {
                raw.size_allocate(&gtk::Allocation::new(x, y, size.0, size.1));
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            #[cfg(target_os = "windows")]
            let bounds = self.child_bounds(bounds);
            let _ = view.set_bounds(bounds);
        }
    }

    /// Give the address bar keyboard focus at the window level.
    pub fn focus_view(&self, view: &WebView) {
        #[cfg(target_os = "linux")]
        {
            use gtk::prelude::*;
            use tao::platform::unix::WindowExtUnix;
            use wry::WebViewExtUnix;
            self.win.gtk_window().set_focus(Some(&view.webview()));
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = view.focus();
        }
    }

    pub fn is_maximized(&self) -> bool {
        self.win.is_maximized()
    }

    pub fn build_view(&self, builder: WebViewBuilder<'_>, bounds: Rect) -> wry::Result<WebView> {
        #[cfg(target_os = "linux")]
        {
            use wry::WebViewBuilderExtUnix;
            let view = builder.build_gtk(&self.layout)?;
            self.set_view_bounds(&view, bounds);
            Ok(view)
        }
        #[cfg(not(target_os = "linux"))]
        {
            #[cfg(target_os = "windows")]
            let bounds = self.child_bounds(bounds);
            builder.with_bounds(bounds).build_as_child(&self.win)
        }
    }
}
