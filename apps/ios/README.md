# Ruzt Browser — iOS

**Experimental SwiftUI shell.** Uses system WKWebView with inline video.
Built and installed on iOS 18.5 Simulator on macOS 15.8.3 Intel with
Xcode 16.4 (2026-12-14). `simctl launch` timed out; navigation and playback
remain unverified. No signed iOS package is published.

Run `python3 -Bu tests/ios_runtime.py` from the repository root on a Mac
with Xcode and its matching iOS simulator runtime. Add `--youtube` to
check presented frames on the live watch page in addition to local H.264.

Planned integration:

- Shell: SwiftUI (this skeleton) hosting `WKWebView` (`WKWebsiteDataStore`
  per profile, non-persistent store for Private tabs — mirrors macOS).
- Shared Rust core (`browser-core`) via a future XCFramework/FFI bridge
  (tab lifecycle + memory policy), following the Android JNI pattern.
- Extensions: none embeddable on iOS — documented as out of scope
  (MASTER_PROMPT §5.5), same as Android by platform design.
- Shipping requires: Xcode ≥ 15, Apple Developer signing, App Store
  review (WebKit-only rule: third-party browsers must use WKWebView).

Files:

- `RuztBrowserApp.swift` — app entry, browser chrome, tab WebViews.
- `Info.plist` — minimal bundle metadata (icons/entitlements TBD on Mac).
