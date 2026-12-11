//! engine-api: the shared abstraction over per-OS native engines.
//!
//! One engine per OS, selected at compile time by the app/shell crate:
//! - Windows: WebView2 Evergreen (system runtime, never bundled)
//! - macOS:   WKWebView (system WebKit)
//! - Linux:   WebKitGTK (6.0 preferred, 4.1 fallback)
//! - Android: android.webkit.WebView (system WebView component)
//! - iOS:     WKWebView (system WebKit)
//!
//! Rules: capabilities are detected, never assumed. An operation the
//! platform cannot perform returns [`EngineError::Unavailable`] — it is
//! never faked as success. See `docs/PLATFORM_SUPPORT.md`.

use std::fmt;

// ---------------------------------------------------------------- capability model

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Platform {
    Windows,
    MacOs,
    Linux,
    Android,
    Ios,
    Unknown,
}

impl fmt::Display for Platform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Platform::Windows => "Windows (WebView2)",
            Platform::MacOs => "macOS (WKWebView)",
            Platform::Linux => "Linux (WebKitGTK)",
            Platform::Android => "Android (system WebView)",
            Platform::Ios => "iOS (WKWebView)",
            Platform::Unknown => "unknown platform",
        };
        f.write_str(s)
    }
}

/// How (if at all) the platform can do network/content filtering.
/// Engines differ fundamentally here; never pretend they are equal:
/// WebView2 = request interception, WKWebView = content rule lists,
/// WebKitGTK = content filters / web-process extension,
/// Android WebView = `shouldInterceptRequest` in the client.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ContentFiltering {
    NativeContentRules,
    RequestInterception,
    WebProcessExtension,
    None,
}

#[derive(Clone, Debug)]
pub struct Capabilities {
    pub platform: Platform,
    /// Human-readable engine identification, e.g. "WebKit 625.2.8 (system)".
    pub engine_description: String,
    /// True only where a native extension runtime exists on this platform
    /// (WebView2 profile extensions / WKWebExtension). Android and basic
    /// WebKitGTK builds: false — extensions are then Blocked, not faked.
    pub native_extensions: bool,
    pub content_filtering: ContentFiltering,
    /// True only if the engine offers a real suspend/resume for hidden
    /// views (WebView2 `TrySuspendAsync`). WKWebView/WebKitGTK/Android
    /// WebView: false — those platforms discard renderers instead.
    pub can_suspend: bool,
    /// Renderer destruction + lazy recreation is supported (all targets).
    pub can_discard: bool,
    /// Per-profile isolated data stores (cookies/storage separation).
    pub per_profile_datastore: bool,
    /// Non-persistent (private/ephemeral) data stores.
    pub non_persistent_datastore: bool,
    pub devtools: bool,
    pub downloads: bool,
    pub printing: bool,
    pub picture_in_picture: bool,
    /// Engine-reported process/resource metrics are available.
    pub resource_metrics: bool,
}

impl Capabilities {
    /// Conservative all-false profile. Platform crates start from here and
    /// flip only what they have verified on a real device/runtime.
    pub fn none(platform: Platform, engine_description: impl Into<String>) -> Self {
        Capabilities {
            platform,
            engine_description: engine_description.into(),
            native_extensions: false,
            content_filtering: ContentFiltering::None,
            can_suspend: false,
            can_discard: false,
            per_profile_datastore: false,
            non_persistent_datastore: false,
            devtools: false,
            downloads: false,
            printing: false,
            picture_in_picture: false,
            resource_metrics: false,
        }
    }
}

// ---------------------------------------------------------------- errors & handles

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineError {
    /// The platform/engine cannot do this. `capability` names what failed.
    Unavailable {
        capability: &'static str,
        platform: Platform,
    },
    /// The handle does not belong to a live view in this session.
    InvalidHandle(u64),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EngineError::Unavailable {
                capability,
                platform,
            } => {
                write!(f, "{capability} is unavailable on {platform}")
            }
            EngineError::InvalidHandle(h) => write!(f, "invalid view handle {h}"),
        }
    }
}
impl std::error::Error for EngineError {}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ViewHandle(pub u64);

// ---------------------------------------------------------------- backend trait

/// Minimal surface the shared core needs. Platform crates implement this
/// over their native engine; a capability that the engine lacks must
/// return `Err(Unavailable)`, never a stubbed success.
pub trait EngineBackend {
    fn capabilities(&self) -> &Capabilities;

    /// Create a native view for `profile_key` (opaque per-profile key, e.g.
    /// a WebView2 user-data folder, a WKWebsiteDataStore id, or a
    /// WebKitGTK network-session id decided by the platform crate).
    fn create_view(&mut self, profile_key: &str) -> Result<ViewHandle, EngineError>;

    /// Destroy the native view and release its renderer. Idempotent.
    fn destroy_view(&mut self, handle: ViewHandle) -> Result<(), EngineError>;

    fn navigate(&mut self, handle: ViewHandle, url: &str) -> Result<(), EngineError>;
    fn stop_loading(&mut self, handle: ViewHandle) -> Result<(), EngineError>;
    fn reload(&mut self, handle: ViewHandle) -> Result<(), EngineError>;

    /// Real suspension. Default: unavailable — discard instead.
    fn suspend_view(&mut self, _handle: ViewHandle) -> Result<(), EngineError> {
        Err(EngineError::Unavailable {
            capability: "renderer suspension",
            platform: self.capabilities().platform,
        })
    }
}

/// Honest placeholder used until a platform crate is linked: it reports
/// its (empty) capabilities truthfully and refuses every operation.
pub struct UnavailableEngine {
    caps: Capabilities,
}

impl UnavailableEngine {
    pub fn new(platform: Platform, engine_description: impl Into<String>) -> Self {
        UnavailableEngine {
            caps: Capabilities::none(platform, engine_description),
        }
    }
}

impl EngineBackend for UnavailableEngine {
    fn capabilities(&self) -> &Capabilities {
        &self.caps
    }
    fn create_view(&mut self, _profile_key: &str) -> Result<ViewHandle, EngineError> {
        Err(EngineError::Unavailable {
            capability: "view creation (no engine linked in this build)",
            platform: self.caps.platform,
        })
    }
    fn destroy_view(&mut self, _handle: ViewHandle) -> Result<(), EngineError> {
        Err(EngineError::Unavailable {
            capability: "view destruction (no engine linked in this build)",
            platform: self.caps.platform,
        })
    }
    fn navigate(&mut self, _handle: ViewHandle, _url: &str) -> Result<(), EngineError> {
        Err(EngineError::Unavailable {
            capability: "navigation (no engine linked in this build)",
            platform: self.caps.platform,
        })
    }
    fn stop_loading(&mut self, _handle: ViewHandle) -> Result<(), EngineError> {
        Err(EngineError::Unavailable {
            capability: "stop loading (no engine linked in this build)",
            platform: self.caps.platform,
        })
    }
    fn reload(&mut self, _handle: ViewHandle) -> Result<(), EngineError> {
        Err(EngineError::Unavailable {
            capability: "reload (no engine linked in this build)",
            platform: self.caps.platform,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_engine_never_fakes_success() {
        let mut e = UnavailableEngine::new(Platform::Android, "test stub");
        assert!(matches!(
            e.create_view("profile-1"),
            Err(EngineError::Unavailable {
                platform: Platform::Android,
                ..
            })
        ));
        assert!(!e.capabilities().native_extensions);
        assert!(!e.capabilities().can_suspend);
    }
}
