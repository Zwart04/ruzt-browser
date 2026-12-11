<img src="assets/logo-square.png" alt="Ruzt Browser logo" width="72" align="left">

# Ruzt Browser

**Ruzt is a small, fast, quiet browser for every platform.**

Built on the web engines already in Windows, macOS, Linux and Android, so it stays light and rests quietly. A shared Rust core drives system WebView2 / WKWebView / WebKitGTK / Android WebView — no Electron, no bundled Chromium, no telemetry. Free and open source under GPL-3.0-or-later.

[Download v0.1.6](https://github.com/Zwart04/ruzt-browser/releases/tag/v0.1.6) · [Website](https://zwart04.github.io/ruzt-browser/) · [Build from source](#build) · [Platform support](#platform-support)

<sub>Version 0.1.6 · GPL-3.0-or-later · Windows · macOS · Linux · Android</sub>

[![CI](https://github.com/Zwart04/ruzt-browser/actions/workflows/ci.yml/badge.svg)](https://github.com/Zwart04/ruzt-browser/actions/workflows/ci.yml) [![License: GPLv3](https://img.shields.io/badge/license-GPLv3-blue.svg)](LICENSE)

> **Development status (2026-12-11):** `v0.1.6` is the latest published
> release. It adds an internal New Tab page (new tabs no longer open the
> start-page search homepage), a working Extensions panel/page with
> Chrome Web Store browsing, install-by-ID CRX installs and unpacked
> Chrome-extension content scripts (see [progres.md](progres.md) §3.8–§3.9
> for the honest capability limits), fullscreen window controls in both
> custom button styles (plus F11), and a draggable, persisted tab-bar
> height in tabstrip layout. Address-bar search suggestions, focus
> hardening, and the flicker/stale-address fixes from the v0.1.6 test
> builds are included. Verified headless (Xvfb X11 + nested Weston:
> typing, suggestions, extension injection, fullscreen enter/exit,
> resize fuzz) and syntax-level on Windows/macOS via CI builds; the
> GNOME Wayland fixes that landed in `v0.1.5` were confirmed normal on
> the reporter's real machine (2026-12-11) — a fresh GNOME retest of
> `v0.1.6` remains the last verification gate. See §3.5–§3.9 in
> [progres.md](progres.md) for evidence.

<br clear="all">

<img src="docs/images/desktop.png" alt="Ruzt Browser on the desktop: spaces, pins, tab rows in a tinted sidebar, and a page beside them" width="100%">

<sub>Ruzt on the desktop — spaces in colour, pins, tabs down the side, and the page beside them.</sub>

---

Ruzt is built the way the **Search** reference browser achieves its famously small footprint (see [docs/REFERENCE_ANALYSIS.md](docs/REFERENCE_ANALYSIS.md) for the reverse-engineering study): a small native shell around the **operating system's own web engine**, with tab/memory policy in one shared, tested Rust core.

## Highlights

- **System engines only** — WebView2 (Windows), WKWebView (macOS/iOS),
  WebKitGTK (Linux), system WebView (Android). Nothing heavy is bundled:
  Windows download ≈ 5.5 MB, Android APK ≈ 1.5 MB, Linux .deb ≈ 5 MB.
- **Rust core** (`crates/browser-core`) — tab lifecycle state machine,
  profiles/spaces model, and the adaptive memory manager (lazy renderers,
  LRU eviction with hysteresis, protected tabs, RAM-tier budgets).
- **Lazy tabs** — a saved tab is metadata, not a live WebView. Restoring
  100 tabs creates renderers only for visible ones; idle background tabs
  are discarded first-in-last-out under memory pressure.
- **First-run welcome** — a multi-step setup wizard (walking-crab
  animation, sidebar vs tab-strip, letter vs site icons, window-control
  style, start page, shortcuts) shown only on first launch.
- **Built-in adblock** — EasyList/EasyPrivacy rule engine with a blocked
  counter. Windows filters at the network layer through WebView2; Linux
  currently injects cosmetic rules only because WebKitGTK 4.1 lacks the
  network content-filter symbols; macOS network filtering is not
  implemented and is not claimed.
- **Downloads & torrents** — HTTP downloads are tracked in the sidebar
  (saved to `Downloads/Ruzt`); paste a `magnet:` link to torrent via the
  embedded librqbit engine.
- **Desktop extensions** — Windows loads native WebView2 extensions from
  the Ruzt extensions folder; macOS/Linux run the Ruzt Extension Runtime
  (injected content scripts + `chrome.storage`/`chrome.tabs` subset).
  Android and iOS have no extension runtime by platform design — Ruzt
  does not pretend otherwise.
- **Privacy-first** — no telemetry, no mandatory account, no cloud
  service. Session sync is explicit folder sync (`RUZT_SYNC_DIR`,
  last-write-wins), so the user chooses the transport (Syncthing,
  Dropbox, iCloud Drive, a USB folder). Unsupported capabilities return
  explicit errors instead of fake success.

## Platform support

| Platform | Engine | Extensions | Status |
|---|---|---|---|
| Windows | WebView2 Evergreen (system runtime) | Native WebView2 (unpacked folders) | ✅ Build + link green in CI (`.exe` shipped); GUI runtime not exercised by CI |
| macOS | WKWebView (system) | Ruzt Extension Runtime (injected subset) | ✅ Build + link green in CI (`.dmg` shipped); GUI runtime not exercised by CI |
| Linux | WebKitGTK 4.1 (system) | Ruzt Extension Runtime (injected subset) | ✅ X11 verified (full Xvfb regression, 2026-12-11). ✅ Wayland: GTK-native shell verified under nested Weston and on a real GNOME Wayland machine (normal after the `v0.1.5` fix; `v0.1.4` had regressed there — window grew, then crashed). (`v0.1.3` was X11/Xwayland-only.) |
| Android | System WebView | — (none, by platform design) | ✅ Runs on Android 15 emulator: navigation, rendering, JS, JNI Rust budget; physical device not tested |
| iOS | WKWebView | — (none, by platform design) | 🚧 Skeleton source (`apps/ios/`), needs Xcode to build |

Extension details: background/service-worker execution is **not** supported
by the injected macOS/Linux runtime and is reported as such. See
`MASTER_PROMPT.md` §14 for the full compatibility matrix and roadmap.

## Architecture

```
crates/
  browser-core/   Tab lifecycle, profiles/spaces, adaptive memory policy (zero deps, unit-tested)
  engine-api/     EngineBackend trait, capability registry, honest Unavailable errors
  core-ffi/       JNI bridge exposing the Rust core to Android (libruzt_core.so)
apps/
  desktop/        winit + wry on Windows/macOS; native GTK3 window (tao) +
                  wry WebKit views on Linux — WebView2 / WKWebView / WebKitGTK
                  src/extensions.rs  Ruzt Extension Runtime (content scripts, chrome.storage/tabs)
  android/        Kotlin shell on system WebView + Gradle wrapper
  ios/            SwiftUI + WKWebView skeleton
  core-demo/      Headless proof: lazy restore (100 tabs → 1 renderer) + eviction
assets/           Logo and icons
packaging/        Linux .desktop entry
docs/             Reference analysis + GitHub Pages site
```

Design rules: one engine per OS, selected at compile time; capabilities are
detected, never assumed; "sleeping" tabs are only reported when the engine
really suspends (WebView2), otherwise tabs are honestly *discarded* and
lazily recreated.

## Build

### Shared core (any OS)

```bash
cargo test -p browser-core -p engine-api
cargo run --release -p core-demo
```

### Desktop — Linux

Dependencies (Debian/Ubuntu names): `libwebkit2gtk-4.1-dev libgtk-3-dev
libsoup-3.0-dev` (other distros: the WebKitGTK 4.1 / GTK 3 equivalents).

```bash
cargo build --release -p ruzt-desktop
./target/release/ruzt-browser
```

- `main` (GTK-native): GTK picks **Wayland or X11** itself; do not force
  `GDK_BACKEND`. Verified on X11 (Xvfb), under nested Weston, and on a real
  GNOME Wayland machine (normal on `v0.1.5`). If anything looks off on
  other setups, `GDK_BACKEND=x11 ./ruzt-browser` falls back to Xwayland.
- See [progres.md](progres.md) for what has actually been tested.

> Rust ≥ 1.100 note (Linux dev hosts): if linking fails with
> “unable to find dynamic system library”, add
> `RUSTFLAGS="-L native=/usr/lib/x86_64-linux-gnu -C link-arg=-Wl,--allow-shlib-undefined"`.

Optional environment variables: `RUZT_START_URL` (start page),
`RUZT_EXTENSIONS_DIR` (unpacked extensions directory).

### Desktop — Windows

With MSVC (or mingw-w64 for the gnu target):

```powershell
cargo build --release -p ruzt-desktop
# output: target\release\ruzt-browser.exe
```

Requires the **WebView2 Evergreen Runtime** on the machine (preinstalled on
Windows 11; the bootstrapper flow is part of packaging).

### Desktop — macOS

```bash
cargo build --release -p ruzt-desktop
```

### Android

Prerequisites: JDK 17 (`JAVA_HOME`), Android SDK 35 + build-tools 35 +
NDK 27, Rust targets `aarch64-linux-android` and `x86_64-linux-android`.

```bash
rustup target add aarch64-linux-android x86_64-linux-android
NDK_BIN="$ANDROID_HOME/ndk/27.0.12077973/toolchains/llvm/prebuilt/linux-x86_64/bin"
CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$NDK_BIN/aarch64-linux-android26-clang" \
  cargo build --release -p ruzt-core-ffi --target aarch64-linux-android
CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER="$NDK_BIN/x86_64-linux-android26-clang" \
  cargo build --release -p ruzt-core-ffi --target x86_64-linux-android
cp target/aarch64-linux-android/release/libruzt_core.so apps/android/app/src/main/jniLibs/arm64-v8a/
cp target/x86_64-linux-android/release/libruzt_core.so apps/android/app/src/main/jniLibs/x86_64/
cd apps/android && ./gradlew :app:assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

### iOS

Skeleton only — see [`apps/ios/README.md`](apps/ios/README.md). Needs Xcode
on macOS to build.

## CI & releases

**Downloads (v0.1.6):**
[Linux .deb](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.6/ruzt-browser_0.1.6_amd64.deb) ·
[Linux tarball](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.6/ruzt-browser-0.1.6-linux-x86_64.tar.gz) ·
[Windows .zip](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.6/ruzt-browser-0.1.6-windows-x86_64.zip) ·
[macOS .dmg](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.6/ruzt-browser-0.1.6-macos.dmg) ·
[Android .apk](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.6/ruzt-browser-android.apk) ·
[All releases](https://github.com/Zwart04/ruzt-browser/releases)

Install notes: the macOS DMG is unsigned (right-click → Open on first
launch); the Windows build is unsigned (SmartScreen → More info → Run);
the Android APK is debug-signed for sideloading.

GitHub Actions (`.github/workflows/ci.yml`) tests the Rust core and builds
the desktop app on real **Ubuntu / Windows / macOS** runners and packages the
Android APK on every push. Downloadable artifacts are attached to workflow
runs; signed releases are on the roadmap (see `MASTER_PROMPT.md` §24–25).

## Security & privacy

No telemetry by default, no accounts, TLS validation and engine sandboxing
are never weakened for compatibility, credentials belong in OS keystores,
and web content gets no privileged IPC beyond the documented extension
subset. See `MASTER_PROMPT.md` §19 and `AGENTS.md`.

## Roadmap

MVP is implemented and tested to the degree recorded in
[progres.md](progres.md): native shells, tabs + lazy restore, adaptive
memory policy, session persistence + folder sync, desktop extensions
subset, built-in adblock engine, split/peek/mute/task manager, setup
wizard and system light/dark chrome.

Next, in order:

1. Keep testing the Linux GTK shell across more GNOME/HiDPI setups
   (reporter's GNOME Wayland machine verified normal on `v0.1.5`).
2. macOS/Windows runtime verification on real hardware; network adblock on
   macOS where the engine exposes it.
3. Per-profile data stores, private tabs UI, find-in-page, permissions UI.
4. Signed packages and an opt-in signed update path.
5. iOS build on Xcode (skeleton currently only).

Full tiers in [`MASTER_PROMPT.md` §4.1](MASTER_PROMPT.md).

## Documentation

- [progres.md](progres.md) — **live progress, verification evidence and release gates**
- [DESIGN.md](DESIGN.md) — layout specification & design tokens (Search/Arc-derived)
- [SECURITY.md](SECURITY.md) — PQ encryption, extension boundaries, supply chain
- [MASTER_PROMPT.md](MASTER_PROMPT.md) — governing development prompt
- [docs/REFERENCE_ANALYSIS.md](docs/REFERENCE_ANALYSIS.md) — Search.dmg REA study

## Contributing

See [`AGENTS.md`](AGENTS.md) for working rules (status honesty, no fake
success, tests first for core policy). The governing development prompt is
[`MASTER_PROMPT.md`](MASTER_PROMPT.md).

## Acknowledgements

Design lessons were taken from a reverse-engineering study of the Search
browser DMG (REA MCP + local Mach-O analysis) — see
[`docs/REFERENCE_ANALYSIS.md`](docs/REFERENCE_ANALYSIS.md). Ruzt is an
independent project; it contains no proprietary code or assets from that
reference. Engine technologies belong to their respective owners
(Microsoft WebView2, Apple WebKit, WebKitGTK, Android System WebView).

## License

GNU GPL-3.0-or-later — see [LICENSE](LICENSE). Release artifacts include `SHA256SUMS.txt`.
