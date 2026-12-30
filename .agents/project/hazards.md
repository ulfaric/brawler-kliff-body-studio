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

## Character mesh compatibility

- **`2_mon` Muskan head excluded from supported heads:** `cd_m0001_00_muscan_head_0001.pac` was authored
  for Muskan's own `cd_m0001_00_muscan_nude_0001.pac`, leaving a `3.38 mm` bind-pose / `3.39 mm`
  in-game gap across `42/70` border vertices (`1.83–1.93 mm` at the temples/forehead) when mated to
  `phm_00_nude_00_0001.pac`. By contrast, `Myurdin` (`0.037 mm`) and `Kliff` (`0.030 mm`) are native
  `1_phm` heads and match seamlessly, so Muskan is excluded and rejected by `generate_single_mod`.

## Unarmed finishers & `.paac` / `.paa` invariants

- **Compact `*_lod.paa` path is `character/motion/motion_lod__/1_pc/1_phm/<name>_lod.paa`**, NOT
  `character/motion/1_pc/1_phm/`. Exporting `_lod.paa` into the wrong folder silently misses LOD playback.
- **`fist_upper.paac` Section 3 (`867 × 288 B` states) is strictly sorted by ascending `u32 state_hash`
  at `+0x18` (max `0xfffca0da`).** Appending custom states with hashes `> 0xfffca0da` (e.g.
  `0xfffd0001..0xfffd0004`) keeps binary search valid with zero shifted vanilla indices across Sections 1–8.
- **`0.pamt` archive `0010` holds `fist_upper.paac` and combat `.paa_metabin` files** (whereas `0009`
  holds models, textures, `phm_01.pab`, and `.paa` motion clips). Both are read strictly read-only.

## Cache versioning & licensing

- **Bump `CACHE_VERSION` (`src-tauri/src/settings.rs`)** whenever the extracted cache layout,
  binary format, or patched template outputs change so existing installs know to re-extract.
- **Never read, disassemble, or inspect `DMM.exe` or `dmm_parser/*`.**
