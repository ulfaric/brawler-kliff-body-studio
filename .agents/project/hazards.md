# Brawler Kliff Body Studio: hazards

Repository- and Windows-specific traps. See the shared VeilNet `hazards.md` for general rules.

## Windows PowerShell 5.1 & toolchain

- **No `&&` or `||` chaining.** Use `;` and check `$LASTEXITCODE` (or `$?`).
- **Use `npm.cmd` and `npx.cmd`**, not bare `npm` / `npx`, to avoid PowerShell script execution policy issues.
- **Avoid huge inline scripts** on the command line (Windows hits `The filename or extension is too long`). Write scratch scripts to disk and execute them instead.
- **Tauri `generate_context!()`** validates `frontendDist` (`../frontend`) at compile time; ensure `frontend/index.html` exists before running `cargo test` or `cargo clippy`.

## Binary format & math parity

- **Compute `.pac` dequantization and weight normalization in `f64` before casting to `f32`.**
  Computing in `f32` causes 1-ULP drift against the reference `meshes.bin` output.
- **Crimson Desert `.pac` uncompressed multi-LOD header layout:** after byte `84` (`lodCount`),
  the header stores `lodCount` pairs of `(u32, u32)` where offsets/sizes for raw multi-LOD meshes
  like `cd_m0001_00_muscan_head_0001.pac` (`234,189` B, 4 LODs) must be interpreted accurately before
  patching any vertex buffer.
- **Trailing whitespace in patched `pac_xml`:** trim trailing blank whitespace lines before closing
  `</Vector>` tags to keep byte-exact XML output.

## Character mesh compatibility

- **`2_mon` Muskan head excluded from supported heads:** `cd_m0001_00_muscan_head_0001.pac` was authored
  for Muskan's own `cd_m0001_00_muscan_nude_0001.pac`, leaving a `3.38 mm` bind-pose / `3.39 mm`
  in-game gap across `42/70` border vertices (`1.83–1.93 mm` at the temples/forehead) when mated to
  `phm_00_nude_00_0001.pac`. By contrast, `Myurdin` (`0.037 mm`) and `Kliff` (`0.030 mm`) are native
  `1_phm` heads and match seamlessly, so Muskan is excluded and rejected by `generate_single_mod`.

## Cache versioning & licensing

- **Bump `CACHE_VERSION` (`src-tauri/src/settings.rs`)** whenever the extracted cache layout,
  binary format, or patched template outputs change so existing installs know to re-extract.
- **Never read, disassemble, or inspect `DMM.exe` or `dmm_parser/*`.**
