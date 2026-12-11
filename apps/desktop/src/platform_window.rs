//! Thin window abstraction so the rest of the shell is toolkit-agnostic.
//!
//! Linux uses tao (a real GTK window) and parents every WebKit view into a
//! `GtkFixed`. This is the combination wry documents for X11 *and* Wayland:
//! `build_as_child` only supports X11 and creates a detached GTK window on
//! Xwayland, which is what produced a floating white error page over the
//! browser chrome. Windows and macOS keep the winit shell.

use wry::{WebView, WebViewBuilder};

#[cfg(target_os = "linux")]
pub struct PlatformWindow {
    win: tao::window::Window,
    fixed: gtk::Fixed,
}

#[cfg(not(target_os = "linux"))]
pub struct PlatformWindow {
    win: winit::window::Window,
}

impl PlatformWindow {
    #[cfg(target_os = "linux")]
    pub fn new(win: tao::window::Window, fixed: gtk::Fixed) -> Self {
        Self { win, fixed }
    }

    #[cfg(not(target_os = "linux"))]
    pub fn new(win: winit::window::Window) -> Self {
        Self { win }
    }

    pub fn inner_size(&self) -> wry::dpi::PhysicalSize<u32> {
        self.win.inner_size()
    }

    pub fn scale_factor(&self) -> f64 {
        self.win.scale_factor()
    }

    /// Size of the content area (the GtkFixed allocation) in logical px.
    ///
    /// Layout must derive from this, not from the window's outer size:
    /// toplevel allocations include frame/shadow extents, and feeding
    /// them back into child bounds makes the window grow every layout
    /// pass on Wayland (extents counted again and again until GTK tries
    /// to allocate an enormous Cairo surface and dies). The GtkFixed
    /// allocation is exactly the area children live in.
    pub fn content_size(&self) -> Option<(f64, f64)> {
        #[cfg(target_os = "linux")]
        {
            use gtk::prelude::*;
            let a = self.fixed.allocation();
            if a.width() > 1 && a.height() > 1 {
                return Some((a.width() as f64, a.height() as f64));
            }
            None
        }
        #[cfg(not(target_os = "linux"))]
        {
            None
        }
    }

    /// True once GTK has actually allocated the GtkFixed inside the window.
    ///
    /// WebViews must not be created before this: creating them into a
    /// still-unallocated (1x1) GtkFixed leaves the whole container at 1x1
    /// and WebKit lays its page out at the wrong scale.
    pub fn content_ready(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            use gtk::prelude::*;
            let a = self.fixed.allocation();
            a.width() > 1 && a.height() > 1
        }
        #[cfg(not(target_os = "linux"))]
        {
            true
        }
    }

    /// Start a compositor-side window drag (custom title bar).
    pub fn drag_window(&self) {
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
        self.win.set_fullscreen(if on {
            Some(tao::window::Fullscreen::Borderless(None))
        } else {
            None
        });
        #[cfg(not(target_os = "linux"))]
        self.win.set_fullscreen(if on {
            Some(winit::window::Fullscreen::Borderless(None))
        } else {
            None
        });
    }

    pub fn is_fullscreen(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            self.win.fullscreen().is_some()
        }
        #[cfg(not(target_os = "linux"))]
        {
            self.win.fullscreen().is_some()
        }
    }

    /// Update a child view's stored position inside the GtkFixed.
    ///
    /// `WebView::set_bounds` only size-allocates the widget; GtkFixed
    /// reallocates children at their `put()` positions on the next
    /// container pass (triggered e.g. when a new tab view is realized),
    /// silently undoing the move. Moving through the container updates
    /// its stored position too, so layout survives reallocations.
    pub fn move_view(&self, view: &WebView, x: i32, y: i32) {
        #[cfg(target_os = "linux")]
        {
            use gtk::prelude::*;
            use wry::WebViewExtUnix;
            let raw = view.webview();
            if let Some(parent) = raw.parent() {
                if let Some(fixed) = parent.downcast_ref::<gtk::Fixed>() {
                    fixed.move_(&raw, x, y);
                }
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (view, x, y);
        }
    }

    /// Move keyboard focus to a child view. On Linux this also sets the
    /// window's focus widget, which persists (unlike a one-shot grab that
    /// a later-realizing page view can steal back).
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

    /// Set a child view's size request (Linux) to its desired size.
    ///
    /// GtkFixed reallocates children at their requested size on container
    /// passes, so requests must track desired bounds for allocations to
    /// survive reallocations. Desired sizes derive from the extents-free
    /// content allocation, so requests cannot feed frame extents back as
    /// window growth. Unchanged requests are skipped: set_size_request
    /// re-queues a reallocation even for equal values, which would flip
    /// allocations between bounds and requests forever.
    pub fn request_size(&self, view: &WebView, width: i32, height: i32) {
        #[cfg(target_os = "linux")]
        {
            use gtk::prelude::*;
            use wry::WebViewExtUnix;
            let raw = view.webview();
            // set_size_request re-queues a container reallocation even for
            // an unchanged value, which would flip allocations between
            // bounds and minimums forever; only apply real changes.
            if raw.size_request() != (width, height) {
                raw.set_size_request(width, height);
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (view, width, height);
        }
    }

    /// Current GTK allocation (x, y, w, h) of a child view (Linux);
    /// `None` on other platforms (callers then always apply bounds).
    pub fn allocation_of(&self, view: &WebView) -> Option<(i32, i32, i32, i32)> {
        #[cfg(target_os = "linux")]
        {
            use gtk::prelude::*;
            use wry::WebViewExtUnix;
            let a = view.webview().allocation();
            Some((a.x(), a.y(), a.width(), a.height()))
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = view;
            None
        }
    }

    /// Build a WebView as a child of this window.
    ///
    /// Linux: normal GTK widget inside the window's GtkFixed, positioned by
    /// `WebView::set_bounds`. No X11 plug/socket, no child toplevel, works on
    /// Wayland. Windows/macOS: native child view as before.
    pub fn build_view(&self, builder: WebViewBuilder<'_>) -> wry::Result<WebView> {
        #[cfg(target_os = "linux")]
        {
            use wry::WebViewBuilderExtUnix;
            builder.build_gtk(&self.fixed)
        }
        #[cfg(not(target_os = "linux"))]
        {
            builder.build_as_child(&self.win)
        }
    }
}
