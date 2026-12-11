<p align="center">
  <img src="assets/logo.png" alt="Ruzt Browser logo" width="220">
</p>

<h1 align="center">Ruzt Browser</h1>

<p align="center">
  <strong>Ultra-lightweight, privacy-first browser for Windows, macOS, Linux and Android.</strong><br>
  A shared Rust core drives the operating system's own web engine — no Electron, no bundled Chromium, no telemetry.
</p>

<p align="center">
  <a href="https://github.com/Zwart04/ruzt-browser/actions/workflows/ci.yml"><img src="https://github.com/Zwart04/ruzt-browser/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPLv3-blue.svg" alt="License: GPLv3"></a>
  <img src="https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux%20%7C%20Android-lightgrey" alt="Platforms">
  <img src="https://img.shields.io/badge/engine-system%20WebView%20%2F%20WebKit%20%2F%20WebView2-success" alt="System engines">
</p>

<p align="center">
  <a href="https://zwart04.github.io/ruzt-browser/"><strong>Website</strong></a> ·
  <a href="#build">Build from source</a> ·
  <a href="#platform-support">Platform support</a> ·
  <a href="MASTER_PROMPT.md">Development prompt</a>
</p>

---

Ruzt is built the way the **Search** reference browser achieves its famously
small footprint (see [docs/REFERENCE_ANALYSIS.md](docs/REFERENCE_ANALYSIS.md)
for the reverse-engineering study): a small native shell around the
**operating system's own web engine**, with tab/memory policy in one shared,
tested Rust core. The interface is deliberately simple — one compact address
row (back / forward / reload / address), a tab strip, and the content taking
the rest of the window.

<p align="center">
  <img src="docs/images/desktop.png" alt="Ruzt Browser desktop interface" width="100%"><br>
  <sub>Ruzt Browser on the desktop — Arc-style sidebar (Spaces rail, Favorites, Pinned/Today tabs), pill address bar, Downloads with magnet support.</sub>
</p>

## Highlights

- **System engines only** — WebView2 (Windows), WKWebView (macOS/iOS),
  WebKitGTK (Linux), system WebView (Android). Nothing heavy is bundled:
  Windows build ≈ 1.7 MB, Android APK ≈ 1.5 MB, Linux release ≈ 4 MB.
- **Rust core** (`crates/browser-core`) — tab lifecycle state machine,
  profiles/spaces model, and the adaptive memory manager (lazy renderers,
  LRU eviction with hysteresis, protected tabs, RAM-tier budgets).
- **Lazy tabs** — a saved tab is metadata, not a live WebView. Restoring
  100 tabs creates renderers only for visible ones; idle background tabs
  are discarded first-in-last-out under memory pressure.
- **First-run welcome** — a clean setup page (walking-crab animation from
  the Ruzt logo mark, start-page choice) shown only on first launch.
- **Downloads & torrents** — HTTP downloads are tracked in the sidebar
  (saved to `Downloads/Ruzt`); paste a `magnet:` link to torrent via the
  embedded librqbit engine.
- **Desktop extensions** — Windows loads native WebView2 extensions from
  the Ruzt extensions folder; macOS/Linux run the Ruzt Extension Runtime
  (injected content scripts + `chrome.storage`/`chrome.tabs` subset).
  Android and iOS have no extension runtime by platform design — Ruzt
  does not pretend otherwise.
- **Privacy-first** — no telemetry, no mandatory account, no cloud sync.
  Unsupported capabilities return explicit errors instead of fake success.

## Platform support

| Platform | Engine | Extensions | Status |
|---|---|---|---|
| Windows | WebView2 Evergreen (system runtime) | Native WebView2 (unpacked folders) | ✅ Built & cross-linked (GUI `.exe`, ~1.7 MB); runtime verified via CI |
| macOS | WKWebView (system) | Ruzt Extension Runtime (injected subset) | ✅ Compiles for arm64; linking/runtime via CI on macOS runners |
| Linux | WebKitGTK 4.1 (system) | Ruzt Extension Runtime (injected subset) | ✅ Runs on X11; content-script + storage IPC round-trip tested. Wayland: tracked (wry parents into X11) |
| Android | System WebView | — (none, by platform design) | ✅ Runs on Android 15 emulator: navigation, rendering, JS, JNI Rust budget |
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
  desktop/        winit + wry shell — WebView2 / WKWebView / WebKitGTK, simple Chrome UI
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
GDK_BACKEND=x11 ./target/release/ruzt-browser   # X11 for now (see Platform support)
```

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

**Downloads (v0.1.0):**
[Linux .deb](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.0/ruzt-browser_0.1.0_amd64.deb) ·
[Linux tarball](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.0/ruzt-browser-0.1.0-linux-x86_64.tar.gz) ·
[Windows .zip](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.0/ruzt-browser-0.1.0-windows-x86_64.zip) ·
[macOS .dmg](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.0/ruzt-browser-0.1.0-macos.dmg) ·
[Android .apk](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.0/ruzt-browser-android.apk) ·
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

MVP (done/in progress): native shells, tabs + lazy restore, adaptive memory
policy, desktop extensions subset. Next: SQLite session persistence,
per-profile data stores, private tabs UI, downloads/permissions, native
Wayland (WebKitGTK 6.0) adapter, signed packages and updates. Full tiers in
[`MASTER_PROMPT.md` §4.1](MASTER_PROMPT.md).

## Documentation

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
