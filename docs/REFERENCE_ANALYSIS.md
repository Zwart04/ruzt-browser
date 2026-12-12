# Reference Analysis — Search.dmg (via REA MCP + local extraction)

Date of analysis: 2026-12-11 (host: Linux x86_64). Analyst tools: REA MCP
(`open_binary`, `inspect_artifact`), then `7z` extraction + `llvm-objdump`/
`llvm-nm`/`strings` + Python plist/CodeSignature parsing because the REA
macOS-native tools require a macOS host (see Limitations).

## Artifact identity

| Field | Value |
|---|---|
| File | `/home/zwart/Unduhan/Search.dmg` |
| Size | 9,529,462 B (9.09 MiB); unpacked 22,394,880 B |
| SHA-256 (REA) | `ab779910c3c6e82509da56d29829fcd12c82269c8d22b6d93d66916c14736ecc` |
| REA Evidence | `ev_2040b1b2134d788f051943c55ec35c9bbef5cca46cd82eccbd7de130c5af4e4e` (inspect_artifact summary; parent `ev_e5e26dc5…`) |
| App | `Search.app` — bundle `com.officecommun.search`, version 1.0.26 (build 202612061208), © Office Commun |
| Executable | `Contents/MacOS/Search`, Mach-O 64-bit **arm64 only**, 17,478,336 B, SHA-256 `8b66631be549d1452064a018be4c98952a2f337eac52f1672b13b376b8484d6c`, PIE (`NOUNDEFS|DYLDLINK|TWOLEVEL|PIE`) |
| Build | `LC_BUILD_VERSION` macOS, SDK 27.2, minos 14.0; Xcode 27.2 / Swift 6.2 toolchain rpath present |
| Signing | Hardened Runtime (CodeDirectory flags `0x10000`), Team `7BYKA895MC`, identifier `com.officecommun.search` |

App contents (17.57 MiB total): the 16.67 MiB executable, `Assets.car`
(764,824 B), `AppIcon.icns` (151,794 B), `Info.plist` (6,606 B),
`Search.sdef` (4,711 B), `_CodeSignature/CodeResources`, embedded
provisioning profile. **No `Frameworks/` directory.**

## Engine & linkage (observed)

Every `LC_LOAD_DYLIB`/`LC_LOAD_WEAK_DYLIB` resolves to a system path
(`/System/Library/Frameworks/…` or `/usr/lib/…`); verified zero non-system
libraries. Key links:

- `WebKit.framework` (current version 625.2.8) + `libswiftWebKit` —
  **the browser engine is the system WebKit**.
- UI: `SwiftUI` 8.1.13, `AppKit`, `Combine`, `Symbols`.
- Services: `Foundation`, `CryptoKit`, `Network`, `Security`,
  `AuthenticationServices`, `CloudKit`, `LocalAuthentication`,
  `NaturalLanguage`, `Translation` (weak), `FoundationModels` (weak),
  `libsqlite3`, `libcompression`.
- ObjC class references confirm the surface in use: `WKWebView`,
  `WKWebViewConfiguration`, `WKProcessPool`, `WKWebsiteDataStore`
  (+`nonPersistentDataStore`), `WKUserContentController`, `WKUserScript`,
  `WKContentRuleList(Store)`, `WKDownload`, `WKPDFConfiguration`,
  `WKFindConfiguration`, `WKWebExtension*` family.
- Source filenames in the binary: 103 `Search/*.swift` paths
  (e.g. `Browser.swift`, `TabMemory.swift`, `AtRest.swift`,
  `ExtensionShims.swift`, `ICloudSync.swift`) — a single compiled Swift
  codebase; JS exists as string literals (`__cstring` 1.04 MiB) for
  extension-API shims/user scripts, not as a bundled JS app.
- No Electron/Chromium/CEF linkage. "Chromium/Chrome" occurrences in
  strings are compatibility/import features (bring tabs over from Chrome/
  Firefox/Arc/Zen/Helium/Opera…, `chrome.*` API shims on top of
  `WKWebExtension`, occasional UA presentation), **not** a bundled engine.

## Sections (observed sizes)

`__text` 12,072,096 B (11.51 MiB) code; Swift sections include
`__swift5_typeref` 1,671,544 B, `__cstring` 1,091,231 B,
`__swift5_fieldmd`, `__swift5_capture`, `__unwind_info` 135,552 B;
`LC_DYLD_CHAINED_FIXUPS` 188,544 B (modern loader fast path).

## Entitlements & plist (observed)

Entitlements (CodeSignature blob, type 5): camera, audio-input,
personal-information.location, personal-information.addressbook,
`com.apple.developer.web-browser.public-key-credential`, iCloud container
`iCloud.com.officecommun.search` (CloudKit, Production), `aps-environment`
production, application/team identifiers. **No `app-sandbox` entitlement**
for the main process — do not describe this app as sandboxed; WebKit's
WebContent process isolation is a system property, separate from the app
entitlement.

Info.plist highlights: `CFBundleURLTypes` http/https/mailto;
`CFBundleDocumentTypes` html/xhtml/pdf/images/webp/… (default viewer);
`NSUserActivityTypeBrowsingWeb`; `NSAppleScriptEnabled=true` with
`Search.sdef` (read-only Safari-worded scripting: tabs/windows/spaces/
profiles, private tabs excluded); purpose strings for camera/mic/location/
contacts/downloads/local-network (per-site permission UX);
`NSAllowsArbitraryLoads=true` (ATS loosened, typical for browsers);
`NSHighResolutionCapable=true`; category productivity.

## Behavioural strings (shipped copy — NOT measured by this analysis)

Present verbatim in the binary (author claims; **unverified runtime** —
the binary is arm64 macOS and was not executed here):

- "At rest Search runs as one process in about 42 MB, where 1.0.21 took
  66 MB in 3, and many tabs take less memory."
- "Hundreds of tabs stay light, and Search rests in about 42 MB."
- "Tabs you haven't looked at for half an hour sleep and give their memory
  back." / "Pins in spaces you aren't in sleep and give their memory back."
- `Search/TabMemory.swift`, `Search/AtRest.swift` source names support a
  deliberate idle-memory design.

## Patterns adopted into Ruzt

1. **System engine only** — zero bundled rendering code (§5 of prompt).
2. **Native compiled shell** (Swift there; Rust+wry/Kotlin here), no JS/UI
   runtime bundle; JS only as injected shims where required.
3. **One UI process;** engine content processes owned by the OS.
4. **Metadata-first tabs + idle discard/sleep**, per-profile data stores,
   non-persistent private store, native content-rule blocking.
5. Single-architecture binary + raised minimum OS to cut legacy weight.

## Anti-patterns / cautions noted

- No app-sandbox entitlement; ATS arbitrary loads — acceptable browser
  trade-offs only with explicit UX/security review.
- Xcode toolchain absolute rpath leaks the build machine layout (harmless
  here because Swift libs also exist in `/usr/lib/swift`, but sloppy).
- Chrome-API emulation surface is large; each shim needs conformance tests
  (strings show many deliberate Chrome-vs-WebKit divergence workarounds).

## Limitations of this analysis

- REA on this Linux host: DMG root identity + `open_binary` on the Mach-O
  succeeded; `inspect_artifact` child inventory, `inspect_plist`,
  `inspect_macho`, `inspect_signature`, `binary_overview`,
  `search_strings` require macOS utilities or a deep provider
  (Ghidra/Hopper/IDA/Kuna — none configured). Local LLVM tools filled the
  gap. No execution, no runtime tracing; all behaviour claims above are
  labelled observed-vs-claimed accordingly.
- The supplied DMG includes a signed Office Commun build. The current
  [Search source](https://github.com/driceroland/Search) publishes under
  MIT; its README reserves the app name and icon for Office Commun. The
  Ruzt layout uses design observations only; no Search or Arc code or
  artwork was copied.
