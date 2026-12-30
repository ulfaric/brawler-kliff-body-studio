# Brawler Kliff Body Studio: reference

Lookup reference for the shared VeilNet skills. All paths are relative to the repository root.

## Toolchain

| Need | Why | Notes |
|---|---|---|
| Rust stable (MSVC target) | Backend, tests, clippy, fmt, release build | `cargo`, `rustc`, `rustfmt`, `clippy` |
| Node.js + npm | Build-time Tauri CLI (`@tauri-apps/cli@^2`) | Always use `npm.cmd` / `npx.cmd` in PowerShell 5.1 |
| Windows PowerShell 5.1 | Repo check scripts | No `&&` or `||`; use `;` and check `$LASTEXITCODE` |
| WebView2 Runtime | Tauri desktop UI & WebGL2 preview | Built into Windows 11 / standard Windows 10+ |

## Areas (layout -> files and tests)

| Area | Files | Affected tests |
|---|---|---|
| archive & crypto | `src-tauri/src/crypto.rs`, `src-tauri/src/pamt.rs` | `cargo test --manifest-path src-tauri/Cargo.toml --lib crypto` and `pamt` |
| steam discovery | `src-tauri/src/steam.rs` | `cargo test --manifest-path src-tauri/Cargo.toml --lib steam` |
| texture decoding | `src-tauri/src/dds.rs` | `cargo test --manifest-path src-tauri/Cargo.toml --lib dds` |
| mesh extraction | `src-tauri/src/pac.rs` | `cargo test --manifest-path src-tauri/Cargo.toml --test parity` |
| skeleton & `.pabc` | `src-tauri/src/pabc.rs` | `cargo test --manifest-path src-tauri/Cargo.toml --lib pabc` |
| extraction pipeline | `src-tauri/src/extractor.rs`, `src-tauri/src/settings.rs` | `cargo test --manifest-path src-tauri/Cargo.toml --test parity` |
| animation & finishers | `src-tauri/src/pab.rs`, `src-tauri/src/paa.rs`, `src-tauri/src/metabin.rs`, `src-tauri/src/paac.rs`, `src-tauri/src/finishers.rs`, `scripts/blender/generate_finishers.py`, `src-tauri/assets/finishers/*.json` | `cargo test --manifest-path src-tauri/Cargo.toml --test parity` |
| mod generator | `src-tauri/src/mod_gen.rs` | `cargo test --manifest-path src-tauri/Cargo.toml --test parity` |
| presets | `src-tauri/src/presets.rs` | `cargo test --manifest-path src-tauri/Cargo.toml --lib presets` |
| tauri bridge & app | `src-tauri/src/lib.rs`, `src-tauri/src/main.rs`, `src-tauri/build.rs`, `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json` | `cargo test --manifest-path src-tauri/Cargo.toml` |
| desktop UI & WebGL2 | `frontend/index.html`, `src-tauri/icons/icon.ico` | Chromium/Playwright visual + console check (`.agents/project/ui/README.md`) |
| parity integration | `src-tauri/tests/parity.rs` | `cargo test --manifest-path src-tauri/Cargo.toml --test parity -- --nocapture` |
| skills & pack | `AGENTS.md`, `CLAUDE.md`, `.agents/project/context.md`, `.agents/project/reference.md`, `.agents/project/hazards.md`, `.agents/project/release.md`, `.agents/project/ui/README.md`, `scripts/check-pack.ps1`, `scripts/check-frontend.mjs`, `scripts/check.ps1` | `powershell -ExecutionPolicy Bypass -File scripts/check-pack.ps1` |

## Commands

### check

Every local utility check run before a push:

```powershell
powershell -ExecutionPolicy Bypass -File scripts/check.ps1
```

Runs all 6 steps: `scripts/check-pack.ps1` (1/6), zero-asset and zero-hardcoded-path source scans (2/6), `scripts/check-frontend.mjs` (`--self-test`, `node --check`, tokenizing IPC-parity against `generate_handler!`, global/inline dialog & Muskan bans) (3/6), `cargo fmt --manifest-path src-tauri/Cargo.toml --check` (4/6), `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` (5/6), and `cargo test --manifest-path src-tauri/Cargo.toml` (6/6).

### vulncheck

```powershell
cargo audit --file src-tauri/Cargo.lock
```

If `cargo-audit` is not installed locally, record that explicitly in the summary.

### area tests

Run the command listed in the Areas table above.

### full suite

```powershell
cargo test --manifest-path src-tauri/Cargo.toml -- --nocapture
```

### end-to-end

1. Release build (only when building/releasing or verifying packaging):
   `npx.cmd tauri build`
2. Binary zero-asset & portability scan (no embedded game extensions, DDS/PAB/PABC/XML payloads, or hardcoded `E:\` paths).
3. Live WebGL2 UI check in Chromium/Playwright verifying zero console/WebGL errors, head switching, preset loading (`v1.json`), and viewport rendering.

### red

Write a unit or integration test under `src-tauri/src/` or `src-tauri/tests/` that asserts the contracted behaviour, run `cargo test --manifest-path src-tauri/Cargo.toml <test_name>` on the unchanged tree, and verify it fails specifically for the reported symptom (not a compile error, missing fixture, or timeout).

### docs

```powershell
powershell -ExecutionPolicy Bypass -File scripts/check-pack.ps1
```

### actionlint

None: there are no GitHub Actions workflows.

### baseline

- Extraction & mod parity: `cargo test --manifest-path src-tauri/Cargo.toml --test parity -- --nocapture`.
- Face-to-head bind-pose seam max distance (mm) across all cached `head_*` meshes (`head_myurdin`, `head_kliff`) vs `body` submesh 0, and rejection of unsupported `muskan` variant (`test_all_supported_heads_have_seamless_face_cutout_and_reject_muskan`).
- Release binary sizes (`.exe` and NSIS `-setup.exe`).

## Dependencies

- **Rust (`src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`):** `tauri`, `tauri-plugin-dialog`, `serde`, `serde_json`, `zip`, `winreg`, `regex`, `chrono`, and build-dependency `tauri-build`.
- **Node build-time CLI (`package.json`, `package-lock.json`):** `@tauri-apps/cli@^2` only (never shipped at runtime).

## CI/CD map

- **Workflows:** none (all checks and release builds run locally on Windows).
- **Required non-Actions status checks:** none.
