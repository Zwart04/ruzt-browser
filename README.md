<p align="center"><img src="docs/assets/ruzt.png" width="80" height="80" alt=""></p>
<h1 align="center">Ruzt Browser</h1>
<p align="center">A Rust browser with vertical tabs, workspaces and on-demand session restore.<br>Uses your operating system’s web engine. No bundled Chromium, Electron or required account.</p>
<p align="center">
  <a href="https://zwart04.github.io/ruzt-browser/">Website</a> ·
  <a href="https://github.com/Zwart04/ruzt-browser/releases/tag/v0.1.9">Downloads</a> ·
  <a href="https://zwart04.github.io/ruzt-browser/#benchmarks">Benchmarks</a> ·
  <a href="#build">Build</a> ·
  <a href="https://tako.id/Zwart04/gift">Buy me a coffee</a>
</p>

[![Ruzt on Linux: vertical tabs beside the new tab search field](docs/images/new-tab.png)](https://zwart04.github.io/ruzt-browser/#preview)

<p align="center"><sub>Ruzt Browser Beta 10 · Linux desktop</sub></p>

## Download

**Beta 10 · v0.1.9** is for testing, not a stable release. Use a separate OS account and back up your profile. [Release notes and SHA-256 checksums](https://github.com/Zwart04/ruzt-browser/releases/tag/v0.1.9). Checksums verify integrity, not publisher identity. Do not disable OS security protections.

| Platform | Installer | Requirements |
| --- | --- | --- |
| Linux x86_64 | [Debian / Ubuntu (.deb)](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.9/ruzt-browser_0.1.9_amd64.deb) | WebKitGTK 4.1 and glibc 2.39+ · replaces an existing Ruzt package |
| Windows x86_64 | [Setup.exe](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.9/ruzt-browser-0.1.9-windows-x86_64-Setup.exe) | WebView2 Evergreen · unsigned |
| macOS Apple Silicon | [DMG](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.9/ruzt-browser-0.1.9-macos-arm64.dmg) | Drag to Applications · not notarized |
| Android | [APK](https://github.com/Zwart04/ruzt-browser/releases/download/v0.1.9/ruzt-browser-0.1.9-android-debug.apk) | Debug signing only · signing keys may differ between builds |

The iOS shell is experimental and available for simulator testing only.

## Desktop preview

| [First run](docs/images/welcome.png) | [Workspace settings](docs/images/workspaces.png) |
| --- | --- |
| ![First-run setup with the crab mascot](docs/images/welcome.png) | ![Switch, create or rename a workspace](docs/images/workspaces.png) |

Workspaces organize tabs within one profile, not separate identities.

- **Organize tabs.** In Settings → Workspaces, enter a name and choose **Create**. Pin frequently used tabs, then use Ctrl+B (Command+B on Mac) to cycle the sidebar. Workspaces share cookies and sign-ins.
- **Find a page.** Press Ctrl+L to enter a URL or search. Google is the default on new profiles. Choose Bing or DuckDuckGo in Settings. Local suggestions use open tabs and known sites.
- **Restore a session.** Ruzt saves titles, addresses and pins. Restoring 100 saved tabs does not open 100 live pages. Background pages load when selected.
- **Settings.** Open the browser menu and search for startup, search engine, workspaces, appearance, languages, privacy, downloads or updates. New Tab has a search field without preloaded site shortcuts.
- **Translate a public page.** Choose **Translate page → Open Google Translate**. The page URL (including query parameters) is sent to Google after confirmation. Choose the target language in Settings → Languages. Avoid sensitive links.
- **Full-page PNG (Linux).** Use **Ctrl+M** or the browser menu. Images go to Ruzt’s downloads folder. Pages over 16 million scaled pixels or 32,767 pixels per side are rejected before capture. Print is available separately.
- **Manage downloads.** Ctrl+J opens files and torrents. Public magnets use peer discovery. For a private tracker, choose **Add private .torrent** and select a trusted private v1 file up to 4 MiB. Only the first tracker is used. BitTorrent shares your IP and can upload data.
- **Check for updates.** Ruzt caches successful GitHub checks for 24 hours, even across restarts. A dismissible notice opens the newer release. No automatic installation. Disable in Settings or with `RUZT_UPDATE_CHECK=0`.

### New in Beta 10

- **Desktop:** shorter setup, a monochrome mascot and a search field that fits narrow windows. The greeting animation stops automatically.
- **Tab memory:** title updates reuse existing tab controls. Scheduled memory cleanup protects unfinished setup and New Tab drafts. Android updates individual tab labels instead of rebuilding the entire strip.

### Browsing and privacy

- **Private tabs:** choose New private tab or press Ctrl+Shift+N (Command+Shift+N on Mac). Launch with `ruzt-browser --private` to start on a private tab. Look for **Private** beside the address. Ctrl+T still opens a regular tab. Private tabs skip session sync, history, bookmarks and extensions. Downloads and screenshots remain on disk. On iOS, use the lock button. No private mode on Android.
- **Site permissions:** in a regular desktop tab, open Settings → Privacy and security. Block links opening new tabs or new camera and microphone requests for the current origin. Reset each exception there. This does not revoke an existing device grant or stop a running stream.
- **Linux and macOS extensions:** Beta 9 supports CSS files, `exclude_matches` and `run_at` for injected scripts. Idle scripts run on a later task after DOM readiness. Page security policy may block injected styles.

- **Desktop:** Ctrl+D saves a bookmark locally. Ctrl+Shift+T reopens the last closed web address in this workspace, not its form state. Ctrl+, opens Settings. Use Command on Mac. Linux also has Ctrl+F for in-page search. The sidebar settings icon opens Workspaces directly.
- **History:** the menu shows up to 100 recent pages from this session across workspaces. Clear it there or turn it off in Settings → Privacy and security. This does not erase open tabs, cookies or bookmarks.
- **Mobile:** the menu includes Home, Share page, Find in page and the default search engine, plus text size on Android and page zoom on iOS.

## Platform support

**Pre-release memory test · 15 December 2026.** With four graphics-heavy tabs open, [the Linux candidate](https://github.com/Zwart04/ruzt-browser/actions/runs/49556322709/job/152583750118) used 1,291.6 MiB versus 1,323.3 MiB for Beta 8. One tab was essentially unchanged. These are median process-tree PSS measurements from three runs per build on Ubuntu 24.04/Xvfb, not device benchmarks. This comparison predates Beta 9.

[Original 0.1.7 preview CI](https://github.com/Zwart04/ruzt-browser/actions/runs/49511522123) · 15 December 2026. Linux follows the system palette; Android 15 emulator tests checked both toolbar palettes and navigation across a live theme switch. Sites choose their own appearance. Linux **Settings → Performance → Always use Memory Saver** limits the live history cache. Back and Forward may reload pages. On the Ubuntu/Xvfb graphics fixture, memory after four linked pages was 556.6 MiB in automatic mode versus 556.4 MiB with the option on. No significant savings demonstrated for that workload. This is a testing build, not a stable upgrade.

| Platform | Web engine | Extension support |
| --- | --- | --- |
| Windows | WebView2 Evergreen | Unpacked WebView2 extensions |
| macOS | WKWebView | Content scripts and selected `chrome.*` APIs |
| Linux | WebKitGTK 4.1 · X11 and Wayland | Same injected subset as macOS |
| Android | System WebView | None |
| iOS | WKWebView · experimental simulator build | None |

The injected runtime has no background workers or isolated extension worlds. Install only trusted extensions. Ruzt uses [Brave’s adblock-rust 0.13.7](https://crates.io/crates/adblock/0.13.7) (MPL-2.0) for Windows domain matching, WebKitGTK rule conversion and site-specific cosmetic selectors. Linux blocks selected third-party requests, macOS uses cosmetic filtering only. This is not full Brave Shields; sites can detect filtering.

[Beta 10 application and installer tests](https://github.com/Zwart04/ruzt-browser/actions/runs/49974564185) · 17 December 2026. Desktop runners, Android emulator and iOS simulator only. Continuous 24-hour testing remains incomplete. [Source for the download](https://github.com/Zwart04/ruzt-browser/tree/v0.1.9) differs from the default branch.

## Benchmarks

**Beta 10 · 17 December 2026.** [Paired benchmark](https://github.com/Zwart04/ruzt-browser/actions/runs/49974564185/attempts/1) on Ubuntu 24.04/Xvfb: restoring 100 tabs with long URLs in one workspace used 364.8 MiB versus 383.1 MiB in Beta 9 (median process-tree PSS, three runs each). Only one page was loaded. This does not predict memory for 100 live sites.

**Empty tabs on Linux.** In the [1e6f4fc preview](https://github.com/Zwart04/ruzt-browser/actions/runs/49500925802), a hidden New Tab can release its renderer without closing the tab. Tabs with a search draft, browsing history or a visible split pane stay loaded. With one local site and three empty tabs still open, switching back to the site used 358.4 MiB instead of 748.7 MiB. [Paired benchmark](https://github.com/Zwart04/ruzt-browser/actions/runs/49502515617) · Ubuntu 24.04/Xvfb, 15 December 2026, median process-tree PSS of three runs per build. This does not measure four loaded sites or long-term idle usage.

### Earlier endurance test

[Ubuntu 24.04 / Xvfb · 2724391](https://github.com/Zwart04/ruzt-browser/actions/runs/49473886885/job/152303100554) · 15 December 2026. One CI run with local pages, not a measurement of the public download. Each cycle opened three additional tabs, played H.264, closed the tabs and reloaded the first page.

| Sample | Process-tree PSS |
| --- | ---: |
| One tab at startup | 353.5 MiB |
| One tab after 60 minutes idle | 353.2 MiB |
| Four tabs, highest sample before video | 854.4 MiB |
| One tab after 30 cycles | 399.2 MiB |
| After five minutes of recovery | 383.4 MiB |

The browser returned to five processes after each cycle. Memory remained 29.9 MiB above startup. PSS apportions shared memory across processes, including WebKit. SwapPSS was zero. [Measurement method](https://zwart04.github.io/ruzt-browser/#benchmarks) · [Test source](https://github.com/Zwart04/ruzt-browser/blob/27243918fe1255f4fbf53e09d530fe42f8926edf/tests/desktop_runtime.py)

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

The desktop shell discards eligible idle renderers when over budget. Returning to a discarded tab reloads its URL; unsaved page state may be lost. A restored tab title does not imply a running renderer.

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
