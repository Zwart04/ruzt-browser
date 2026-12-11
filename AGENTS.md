# AGENTS.md — working rules for this repo

- Read `MASTER_PROMPT.md` (§0, §4.1 tiers, §26 rules) and
  `docs/REFERENCE_ANALYSIS.md` before architecture changes.
- Verified status lives in `README.md` (§ Status) — update it in the same
  change that alters reality. Never mark something Tested without naming
  the environment (host OS, device/emulator, date).
- Unsupported capability ⇒ explicit `EngineError::Unavailable` / Blocked
  state. Never fake success, never silent TODO in a required path.
- `browser-core` stays dependency-free and clock-free (logical seconds
  passed in). New policy logic goes there with unit tests first.
- Linux desktop build on this dev host needs:
  `RUSTFLAGS="-L native=/usr/lib/x86_64-linux-gnu -C link-arg=-Wl,--allow-shlib-undefined"`
  (rustc 1.100 lld system-library lookup). CI ubuntu job sets the same.
- Linux desktop shell currently requires X11 (wry parents into Xlib;
  Wayland fails explicitly). Do not claim Wayland support until the
  WebKitGTK 6.0 adapter lands and is tested.
- Android: `JAVA_HOME` must point at a JDK 17 (any location; dev-host copy
  was removed during cleanup — reinstall via Adoptium Temurin 17 tarball),
  SDK at `~/Android/Sdk` on the dev host (kept). Rebuild `.so` files before
  packaging APK changes that touch `crates/core-ffi` (commands in README).
  Never commit keystores/keys. Final binaries for quick local use live in
  `dist/` (gitignored); `target/` is disposable build cache.
- Benchmarks: targets ≠ results. Emulator/Xwayland numbers must be
  labelled; physical-device/CI numbers preferred.
