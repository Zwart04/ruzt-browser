<p align="center"><img src="docs/assets/ruzt.png" width="80" height="80" alt=""></p>
<h1 align="center">Ruzt Browser</h1>
<p align="center">A home for your tabs. Built with Rust and the web engine on your device.</p>
<p align="center">
  <a href="https://zwart04.github.io/ruzt-browser/">Website</a> ·
  <a href="https://github.com/Zwart04/ruzt-browser/releases/tag/v0.1.6">Downloads</a> ·
  <a href="https://zwart04.github.io/ruzt-browser/#benchmarks">Benchmarks</a> ·
  <a href="#build">Build</a> ·
  <a href="https://tako.id/Zwart04/gift">Buy me a coffee</a>
</p>

![Ruzt desktop: tabs on the left, search in the center and workspace settings on the right](docs/images/workspaces.png)

<p align="center"><sub>Actual Linux desktop preview · <a href="https://github.com/Zwart04/ruzt-browser/commit/bc535e0882764402f6669ef04b1c1cf59c64761d">bc535e0</a> · 15 December 2026 · Not the published v0.1.6 build</sub></p>

## Download

[Linux .deb](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.6/ruzt-browser_0.1.6_amd64.deb) · [Linux tarball](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.6/ruzt-browser-0.1.6-linux-x86_64.tar.gz) · [Windows](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.6/ruzt-browser-0.1.6-windows-x86_64.zip) · [macOS](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.6/ruzt-browser-0.1.6-macos.dmg) · [Android](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.6/ruzt-browser-android.apk)

**v0.1.6** is the latest public build. Windows and macOS packages are unsigned; Android is debug-signed. Check the [release notes and SHA256SUMS.txt](https://github.com/Zwart04/ruzt-browser/releases/tag/v0.1.6) before installing. No iOS package is available.

## Desktop preview

| [New tab](docs/images/new-tab.png) | [First run](docs/images/welcome.png) |
| --- | --- |
| ![New tab search with site shortcuts](docs/images/new-tab.png) | ![First-run setup with the crab mascot](docs/images/welcome.png) |

The [development branch](https://github.com/Zwart04/ruzt-browser/tree/verify/ui-audit) includes changes not yet in the download. No account is required. Ruzt does not bundle Chromium or Electron.

- **Organize tabs.** In Settings → Workspaces, enter a name and choose **Create**. Pin frequently used tabs, then use Ctrl+B (Command+B on Mac) to cycle the sidebar. Workspaces share cookies and sign-ins.
- **Find a page.** Press Ctrl+L to enter a URL or search. Google is the default on new profiles. Choose Bing or DuckDuckGo in Settings. Local suggestions use open tabs and known sites.
- **Restore a session.** Ruzt saves titles, addresses and pins. Restoring 100 saved tabs does not open 100 live pages. Background pages load when selected.
- **Manage downloads.** Ctrl+J opens files and torrents. Public magnets use peer discovery. For a private tracker, choose **Add private .torrent** and select a trusted private v1 file up to 4 MiB. Only the first tracker is used. BitTorrent shares your IP and can upload data.
- **Check for updates.** A dismissible desktop notice opens GitHub Releases for a newer stable version. Checks run at startup and every 24 hours while open. Disable them in Settings or with `RUZT_UPDATE_CHECK=0`. No automatic installation.

## Platform support

| Platform | Web engine | Extension support |
| --- | --- | --- |
| Windows | WebView2 Evergreen | Unpacked WebView2 extensions |
| macOS | WKWebView | Content scripts and selected `chrome.*` APIs |
| Linux | WebKitGTK 4.1 · X11 and Wayland | Same injected subset as macOS |
| Android | System WebView | None |
| iOS | WKWebView · experimental simulator build | None |

The injected runtime has no background workers or isolated extension worlds. Install only trusted extensions. Windows filters network requests; Linux and macOS apply cosmetic ad filters only.

[Desktop and mobile CI](https://github.com/Zwart04/ruzt-browser/actions/runs/49478143528) exercised the preview on Windows Server 2025, macOS, Ubuntu/Xvfb, Android 15 emulator and iOS simulator on 15 December 2026. These are not physical-device tests.

## Benchmarks

[Ubuntu 24.04, Xvfb, build 16b8ac2](https://github.com/Zwart04/ruzt-browser/actions/runs/49461229523/job/152260828042) · 15 December 2026 · one run with local pages, including WebKit subprocesses.

| Test | Memory (PSS) |
| --- | ---: |
| One tab after 60 minutes idle | 354.7 MiB |
| Four tabs, highest sample | 856.2 MiB |
| One tab after 30 tab and H.264 cycles | 403.6 MiB |
| After five minutes of recovery | 402.0 MiB |

The process count returned to five after each cycle. Memory stayed 47 MiB above startup. [Method and earlier results](https://zwart04.github.io/ruzt-browser/#benchmarks) · [Test source](https://github.com/Zwart04/ruzt-browser/blob/16b8ac2a72a0bc668de6cbda15f9fc9b331ab1d7/tests/desktop_runtime.py)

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
  ios/            Experimental SwiftUI + WKWebView shell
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

Optional environment variables: `RUZT_START_URL` (start page for test runs;
skips first-run setup while set),
`RUZT_EXTENSIONS_DIR` (unpacked extensions directory),
`RUZT_DOWNLOADS_DIR` (download folder), `RUZT_SYNC_DIR` (session folder), and
`RUZT_UPDATE_CHECK=0` (disable release checks for the session).

### Desktop — Windows

With MSVC (or mingw-w64 for the gnu target):

```powershell
cargo build --release -p ruzt-desktop
# output: target\release\ruzt-browser.exe
```

Requires the **WebView2 Evergreen Runtime** on the machine (preinstalled on
Windows 11; install the runtime separately if missing).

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

## Security and releases

No telemetry by default. Optional session sync uses a folder you choose, not a Ruzt account. The folder contains tab metadata, not cookies or passwords. Treat session URLs as sensitive.

See [security boundaries](SECURITY.md) and [release checks](progres.md). Report vulnerabilities privately through [GitHub Security Advisories](https://github.com/Zwart04/ruzt-browser/security/advisories/new).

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

## Support

<a href="https://tako.id/Zwart04/gift"><img src="docs/images/coffee.webp" alt="A cat offering coffee" width="190"></a>

[Traktir kopi lewat Tako](https://tako.id/Zwart04/gift) · Contributions help fund device testing. All features remain free.

## Acknowledgements

Design lessons were taken from a reverse-engineering study of the Search
browser DMG (REA MCP + local Mach-O analysis) — see
[`docs/REFERENCE_ANALYSIS.md`](docs/REFERENCE_ANALYSIS.md). Ruzt is an
independent project; it contains no proprietary code or assets from that
reference. Engine technologies belong to their respective owners
(Microsoft WebView2, Apple WebKit, WebKitGTK, Android System WebView).

## License

GNU GPL-3.0-or-later — see [LICENSE](LICENSE). Release artifacts include `SHA256SUMS.txt`.
