# Ruzt Browser — Security Model

## Principles

1. **The engine is the OS's.** Page rendering, TLS, site isolation and
   process sandboxing are provided by WebView2 / WKWebView / WebKitGTK /
   Android System WebView. Ruzt never weakens them: no `--ignore-certificate-errors`,
   no disabled sandboxing, no MITM proxies, no custom root CAs.
2. **No secret leaves this list by accident.** No telemetry, no accounts,
   no cloud sync by default. Browser metadata stays on the device.
3. **Unsupported means unsupported.** Capabilities the platform cannot
   provide return explicit errors; UI labels them honestly.

## Post-quantum encryption at rest (implemented)

Extension storage (`chrome.storage` data from the injected desktop
runtime) is encrypted at rest with a **hybrid post-quantum scheme**:

- **ML-KEM-768** (FIPS 203, RustCrypto `ml-kem` crate) encapsulates a
  fresh shared secret to this device's key pair.
- **AES-256-GCM** encrypts the payload under that secret (AEAD, with the
  algorithm identifier as associated data).
- Wire format: `{"v":1,"alg":"ML-KEM-768+A256GCM","ct":…,"nonce":…,"data":…}`
  (base64 fields), written to the storage file instead of plaintext.
- The 64-byte ML-KEM seed is generated on first use and stored at
  `<config>/security/device-seed.key` with owner-only permissions
  (0600 on Unix). `<config>` is `~/.config/ruzt` on Linux,
  `%APPDATA%\Ruzt` on Windows and
  `~/Library/Application Support/Ruzt` on macOS. Legacy plaintext storage
  files are migrated transparently on next save.
- Verified by unit tests: round-trip, tamper detection, wrong-key failure.

Honest limitations:

- The seed file protects against casual/quantum-harvest access to stored
  files; malware running as the same user can read it. OS-keychain
  protection of the seed is the next hardening step (tracked, not faked).
- `ml-kem` (RustCrypto) is a new crate without independent audit as of
  writing; the wrapper format (`v:1`, named alg) leaves room to rotate
  algorithms without data loss.

## Transport security (engine-provided)

Page TLS is terminated by the system engine, never by Ruzt code. Current
WebKit/WebView2/WebKitGTK builds negotiate **hybrid post-quantum TLS 1.3
key exchange (e.g. X25519MLKEM768)** with supporting servers where the OS
stack provides it, and Ruzt does not downgrade below engine defaults.
Android WebView inherits the platform TLS stack. Certificates are always
validated; HTTPS-first UX warnings are a P1 roadmap item, and cleartext
HTTP remains available (intranet) with the Android caveat documented in
MASTER_PROMPT §19.1.

## Extension security boundaries

- **Windows**: native WebView2 extension model (permissions enforced by
  the runtime). Only unpacked folders under the Ruzt extensions dir load.
  Built-in toolbar and sidebar use a separate environment without extensions.
- **macOS/Linux (injected runtime)**: content scripts run as ordinary page
  scripts (no privilege escalation); the `chrome.*` bridge exposes only
  `storage`, `tabs.query/get/create` and runtime messaging to Rust.
  No filesystem, shell, or native-code access is reachable from page or
  extension JS. Background/service-worker execution is **unsupported**
  and reported as such.
- **Android/iOS**: no extension runtime exists; nothing is faked.

Archive validation and staged replacement do not verify CRX publisher
signatures. The injected runtime does not provide a separate extension
execution world; its bridge must not be treated as an extension security
boundary. These are release-review gates, not equivalent to Chrome's model.

## Data protection checklist

- Private tabs use non-persistent data stores where the engine supports
  them (WKWebsiteDataStore non-persistent / WebView2 ephemeral contexts /
  WebKitGTK ephemeral network session) — implementation tracked in
  MASTER_PROMPT §16/P1; current desktop build: default profile store.
- Extension storage: PQ-encrypted at rest (above).
- Downloads: saved under `~/Downloads/Ruzt` (user-visible, user-owned).
- Beta 8 desktop refreshes public filter lists. Translation sends the current page URL, including query parameters, to Google Translate only after confirmation. Do not translate sensitive links.
- **Update check**: desktop checks `api.github.com/repos/Zwart04/ruzt-browser/releases/latest` at startup and daily while open. Successful results are cached across launches for 24 hours in `release-check.json` (timestamp and optional newer version). No browsing history is attached. A newer numeric tag shows a dismissible notice, not an automatic install. Disable in Settings or set `RUZT_UPDATE_CHECK=0`. Android does not check.

## Supply chain

- `cargo audit` runs in CI (`.github/workflows/ci.yml`) and **fails on
  vulnerabilities**. One documented exception: `RUSTSEC-2026-0293`
  (`ringbuf` 0.4 double-free when an element's `Drop` panics during
  skip/clear), pulled in by `librqbit-utp` which pins ringbuf 0.4 — the
  ignore must be removed once librqbit moves to ringbuf ≥ 0.5.
  Remaining advisories are *warnings* (unmaintained `chrono`,
  `proc-macro-error`, `ttf-parser`; unsound `glib::VariantStrIter` in the
  GTK 0.18 stack, whose iterator Ruzt does not use) and are tracked, not
  hidden. Dependency updates are committed with `Cargo.lock`.
- Release artifacts carry `SHA256SUMS.txt` (generated by the release
  workflow) for integrity verification.
- **Roadmap:** signed updates (Ed25519/minisign-class signatures with a
  PQ-hybrid option), signed Windows/macOS packages, reproducible-build
  verification. Until then: macOS DMG and Windows ZIP are unsigned
  (documented at download), Android APK is debug-signed for sideloading.

## Reporting

Report vulnerabilities privately via GitHub Security Advisories on
[github.com/Zwart04/ruzt-browser](https://github.com/Zwart04/ruzt-browser/security/advisories)
(prefer a private report over a public issue for exploitable flaws).
