<img src="assets/logo-square.png" alt="Ruzt Browser logo" width="72" align="left">

# Ruzt Browser

**Ruzt is a small, fast, quiet browser for every platform.**

Built on the web engines already in Windows, macOS, Linux and Android, so it stays light and rests quietly. One shared Rust core drives system WebView2 / WKWebView / WebKitGTK / Android WebView — no Electron, no bundled Chromium, no telemetry. Free and open source under GPL-3.0-or-later.

[Download v0.1.6](https://github.com/Zwart04/ruzt-browser/releases/tag/v0.1.6) · [Website](https://zwart04.github.io/ruzt-browser/) · [Build from source](#build) · [Platform support](#platform-support)

<sub>Version 0.1.6 · GPL-3.0-or-later · Windows · macOS · Linux · Android</sub>

[![CI](https://github.com/Zwart04/ruzt-browser/actions/workflows/ci.yml/badge.svg)](https://github.com/Zwart04/ruzt-browser/actions/workflows/ci.yml) [![License: GPLv3](https://img.shields.io/badge/license-GPLv3-blue.svg)](LICENSE)

> **Unreleased changes:** unified window controls, a foldable sidebar or
> resizable top tabs, local address suggestions, an in-app release check with
> an **Update** pill, and fixes for Linux downloads and Android navigation.
> `v0.1.6` remains the latest published download.

<br clear="all">

<img src="docs/images/desktop.png" alt="Ruzt Browser on the desktop: spaces, pins, tab rows in a tinted sidebar, and a page beside them" width="100%">

<sub>Desktop screenshot from an earlier build.</sub>

---

Ruzt is built the way the **Search** reference browser achieves its famously small footprint (see [docs/REFERENCE_ANALYSIS.md](docs/REFERENCE_ANALYSIS.md) for the reverse-engineering study): a small native shell around the **operating system's own web engine**, with tab/memory policy in one shared, tested Rust core.

## Features

- **System engines only** — WebView2 (Windows), WKWebView (macOS/iOS),
  WebKitGTK (Linux), system WebView (Android). Nothing heavy is bundled:
  Windows download ≈ 5.5 MB, Android APK ≈ 1.5 MB, Linux .deb ≈ 5 MB.
- **Rust core** (`crates/browser-core`) — tab lifecycle state machine,
  profiles/spaces model, and the adaptive memory manager (lazy renderers,
  LRU eviction with hysteresis, protected tabs, RAM-tier budgets).
- **Lazy tabs** — a saved tab is metadata, not a live WebView. Restoring
  100 tabs creates renderers only for visible ones; idle background tabs
  are discarded least-recently-used first under memory pressure.
- **First-run welcome** — a multi-step setup wizard (walking-crab
  animation, sidebar vs tab-strip, letter vs site icons, window-control
  style, start page, shortcuts) shown only on first launch.
- **Built-in adblock** — Windows blocks requests to domains from unconditional
  filter rules through WebView2. Linux and macOS apply cosmetic filters;
  Ruzt does not provide network ad blocking on those platforms.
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
- **Update check** — once per desktop launch Ruzt asks GitHub Releases for
  the latest published version. When it is newer than the running build,
  the **Update** button opens the release page. No account identifier,
  no cookie, no browsing data, no background updater. Turn it off with
  `"update_check": false` in `settings.json` or `RUZT_UPDATE_CHECK=0`
  (details in [SECURITY.md](SECURITY.md)). The published `v0.1.6` predates it.

## Platform support

| Platform | Engine | Extensions | Status |
|---|---|---|---|
| Windows | WebView2 Evergreen | Native WebView2 (unpacked folders) | Build + smoke checks defined in CI; native device testing pending. The unreleased change passes `cargo xwin check` for x86_64 MSVC on Debian 13 (2026-12-12); the Windows GUI has not been run. |
| macOS | WKWebView | Injected subset | Build + smoke checks defined in CI; native device testing pending. A DMG is published, and the revised shell still needs an Apple SDK build and native GUI verification. |
| Linux | WebKitGTK 4.1 | Injected subset | Tested on Debian 13 x86_64 (2026-12-12): navigation, repeat downloads and session restore under X11 (Xvfb/Openbox) and a native Wayland client on nested Weston 14. Physical GNOME retest pending. |
| Android | System WebView | None | Tested on an Android 15 (API 35) x86_64 emulator (2026-12-12): redirect, Back/Forward and tab switching. The APK is unreleased; physical devices are not tested. |
| iOS | WKWebView | None | Source skeleton only; no native build verified. |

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

- GTK selects Wayland or X11. On systems with Xwayland, `GDK_BACKEND=x11`
  can still be specified explicitly for troubleshooting.
- See [progres.md](progres.md) for what has actually been tested.

> Rust ≥ 1.100 note (Linux dev hosts): if linking fails with
> “unable to find dynamic system library”, add
> `RUSTFLAGS="-L native=/usr/lib/x86_64-linux-gnu -C link-arg=-Wl,--allow-shlib-undefined"`.

Optional environment variables: `RUZT_START_URL` (start page),
`RUZT_EXTENSIONS_DIR` (unpacked extensions directory),
`RUZT_DOWNLOADS_DIR` (download folder), `RUZT_SYNC_DIR` (session folder), and
`RUZT_UPDATE_CHECK=0` (skip the once-per-launch release check).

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

**Downloads (v0.1.6):** the published release, with `SHA256SUMS.txt`
beside every artifact.

- **Linux — .deb**: [ruzt-browser_0.1.6_amd64.deb](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.6/ruzt-browser_0.1.6_amd64.deb)
  · `sudo apt install ./ruzt-browser_0.1.6_amd64.deb`
- **Linux — tarball**: [ruzt-browser-0.1.6-linux-x86_64.tar.gz](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.6/ruzt-browser-0.1.6-linux-x86_64.tar.gz)
  · extract and run `./target/release/ruzt-browser` (WebKitGTK 4.1, glibc 2.39+)
- **Windows — .zip**: [ruzt-browser-0.1.6-windows-x86_64.zip](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.6/ruzt-browser-0.1.6-windows-x86_64.zip)
  · unzip and run `ruzt-browser.exe`; unsigned (SmartScreen → More info → Run)
- **macOS — .dmg**: [ruzt-browser-0.1.6-macos.dmg](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.6/ruzt-browser-0.1.6-macos.dmg)
  · unsigned: right-click the app → Open on first launch
- **Android — .apk**: [ruzt-browser-android.apk](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.6/ruzt-browser-android.apk)
  · debug-signed for sideloading
- [All releases](https://github.com/Zwart04/ruzt-browser/releases) ·
  [Release page for v0.1.6](https://github.com/Zwart04/ruzt-browser/releases/tag/v0.1.6)

CI is configured to build each shell and run smoke checks: WebKitGTK under
Xvfb, WebView2 and WKWebView on their own OS runners, and the APK on an
Android 15 emulator. Build + smoke checks are defined in CI; native device
testing is still pending on Windows and macOS. These checks do not replace
the native device and installation tests in
[`progres.md`](progres.md#6-gerbang-verifikasi-sebelum-rilis-berikutnya).

The Release workflow runs manually on an existing version tag and only
creates a draft. Publish it only after the release checklist passes.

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
