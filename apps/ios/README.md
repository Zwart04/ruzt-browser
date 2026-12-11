# Ruzt Browser — iOS (skeleton, untested)

Status: **Planned / skeleton source only.** This directory contains a
minimal SwiftUI + WKWebView shell written against the same architecture
as the macOS build (system WebKit engine, simple address-row chrome,
per-tab `WKWebView`, metadata-first tab records). It has **not** been
compiled or run — there is no Xcode/macOS host in the dev environment
where the desktop/Android builds were verified. Treat it as a starting
point for the iOS track, not a shipped build.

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
