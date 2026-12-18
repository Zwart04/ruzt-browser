<img src="assets/logo-square.png" alt="Ruzt Browser logo" width="72" align="left">

# Ruzt Browser

**A small, quiet browser for desktop and Android.**

Built on the web engines already in Windows, macOS, Linux and Android, so it stays light and rests quietly. One shared Rust core drives system WebView2 / WKWebView / WebKitGTK / Android WebView — no Electron, no bundled Chromium, no telemetry. Free and open source under GPL-3.0-or-later.

[Download Beta 11 (v0.1.10)](https://github.com/Zwart04/ruzt-browser/releases/tag/v0.1.10) · [Website](https://zwart04.github.io/ruzt-browser/) · [Build from source](#build) · [Platform support](#platform-support)

<sub>Beta · GPL-3.0-or-later · Windows · macOS · Linux · Android</sub>

[![CI](https://github.com/Zwart04/ruzt-browser/actions/workflows/ci.yml/badge.svg)](https://github.com/Zwart04/ruzt-browser/actions/workflows/ci.yml) [![License: GPLv3](https://img.shields.io/badge/license-GPLv3-blue.svg)](LICENSE)

> **Test with a separate profile.** Beta 11 is not a stable release.
> See [test evidence](progres.md)
> before relying on it for daily work.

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
- **Built-in adblock** — WebView2 blocks matching domains on Windows.
  Linux uses WebKitGTK network filters for selected third-party resources
  and ad frames. Linux and macOS also apply cosmetic filters. No network
  blocking on macOS or guarantee against video ads.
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
  (details in [SECURITY.md](SECURITY.md)).

## Platform support

**Linux desktop, local build, 2026-12-18** — Debian 13.8 x86_64/Xvfb,
WebKitGTK 2.54.3. Use Alt+Left/Right for history, F5 to reload, Esc or the
Stop button to cancel loading, Ctrl+Tab / Ctrl+Shift+Tab to cycle through
the current workspace, Ctrl+Shift+O for bookmarks, and Ctrl+plus/minus/0
for zoom. Middle-click a tab to close it. New Tab follows the system theme.

In three paired Xvfb runs on the latest local build, median time from Enter
until the local page reported visibility was 90.55 ms vs 99.35 ms for Brave
Origin 1.101.63. Ruzt used less cumulative CPU through page three, but more
memory with three loaded pages (358.5 vs 349.0 MiB tree PSS). Brave restarted
and returned to the previous tab faster and recorded less idle CPU.
See [ranges, prior runs and release limits](progres.md).

Earlier comparison on 2026-12-18, local changes on `988ce65`, Debian 13.8 x86_64/Xvfb: three
fully loaded local canvas tabs used a median 385.4 MiB tree PSS in Ruzt
(WebKitGTK 2.54.3) vs 380.5 MiB in Brave Origin 1.101.63. Restart was
slower in Ruzt. This is not a general browsing or battery-life result.
See [method and limitations](progres.md) and [`tests/compare_linux.py`](tests/compare_linux.py).

[Unreleased candidate `9050c8f`](https://github.com/Zwart04/ruzt-browser/actions/runs/50067155349),
2026-12-17: Ubuntu 24.04.5/Xvfb and Debian 13.8/Xvfb passed immediate
address input, three downloads, private storage isolation, renderer recovery
and a 100-tab workspace restart. Weston headless passed workspace restore.
On Ubuntu, median Enter to first local page color was 57.5 ms vs 144.4 ms
on `e549583` (five samples each, typed URL). Immediate paste followed by
Enter did not improve on Debian. No overall memory saving demonstrated.
See [measurements and limits](progres.md) before trying the
[Linux CI artifact](https://github.com/Zwart04/ruzt-browser/actions/runs/50067155349/artifacts/17124626960).

| Platform | Engine | Extensions | Status |
|---|---|---|---|
| Windows | WebView2 Evergreen | Native WebView2 (unpacked folders) | Redirect, private launch, 100-tab restore and local H.264 passed on Windows Server 2025 x64 CI (2026-12-17). |
| macOS | WKWebView | Injected subset | Redirect, private launch, 100-tab restore and local H.264 passed on macOS 26.7.3 arm64 CI (2026-12-17). |
| Linux | WebKitGTK 4.1 | Injected subset | Debian 13.8 x86_64/Xvfb, WebKitGTK 2.54.3, 2026-12-18: live 1080p YouTube frames and an unsaved vscode.dev edit confirmed. GitHub files, WhatsApp login screen and ChatGPT input visible. EME unavailable in Shaka Player demo. No physical GNOME or account test. |
| Android | System WebView | None | Navigation, Activity recreation and local H.264 passed in Android 15 x86_64 emulator on GitHub Actions (2026-12-17). No physical device result. |
| iOS | WKWebView | None | Render, private storage and H.264 passed on retry after a startup timeout on iPhone 17 Pro Simulator (iOS 26.5, macOS 26.7.3 arm64 CI, 2026-12-17). No physical device result. |

On the verification branch, `--private` starts without restoring the regular
session. New tabs in that window stay private. In a normal window, use
Ctrl+Shift+N for a private tab; Ctrl+T opens a regular one. Downloads and
screenshots remain on disk. Workspaces share cookies. The session file is
plain JSON (including URL queries and titles); use a trusted folder only.
If **Session not saved** appears, back up the unreadable file before recovery.
Unsubmitted address drafts stay in memory per open tab, not across restarts.
On Debian/Xvfb, pasting into a rich text editor worked with GTK and
`text/plain`, but not when X11 offered only `UTF8_STRING`. Authenticated
AI sessions, DRM playback and full Chrome extension compatibility are not
verified. Do not rely on folder sync for simultaneous edits or backups.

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

Experimental SwiftUI shell; see [`apps/ios/README.md`](apps/ios/README.md)
for the Xcode simulator check. No device package is published.

## CI & releases

[Beta 11 (v0.1.10)](https://github.com/Zwart04/ruzt-browser/releases/tag/v0.1.10)
includes the Linux amd64 DEB, Windows x64 Setup, Apple Silicon DMG,
Android debug APK and `SHA256SUMS.txt`. Production signing, Apple
notarization, physical-device checks and a 24-hour soak remain open.

[Candidate media CI](https://github.com/Zwart04/ruzt-browser/actions/runs/49237994319)
checks presented H.264 frames separately from live YouTube playback. Passing
local media does not count as passing YouTube. Linux playback passed locally
with WebKitGTK's default renderer; `WEBKIT_DISABLE_DMABUF_RENDERER=1` in the
old Xvfb test reproduced a web-process crash in standalone WebKitGTK. Use a
normal Linux launch without that test override. See the evidence and remaining
release gates in [`progres.md`](progres.md#6-gerbang-verifikasi-sebelum-rilis-berikutnya).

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
3. Separate workspace data stores and expand find-in-page beyond Linux.
4. Signed packages and an opt-in signed update path.
5. Test the iOS shell on physical devices.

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
