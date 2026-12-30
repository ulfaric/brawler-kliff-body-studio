# Brawler Kliff Body Studio

A shareable Windows desktop body-shaping studio and Kliff-only mod generator for **Crimson Desert**, built with **Tauri v2** (Rust backend + WebGL2 frontend).

> **Zero Copyrighted Assets Bundled**
> This repository, executable, and installer contain **zero** Crimson Desert meshes, textures, skeletons, prefabs, or XML files. On first launch, the app extracts and caches the required assets locally from your own installed copy of Crimson Desert (`0009/0.pamt` + `*.paz`).

## Key Features

- **Cross-Host Steam Auto-Detection & Folder Picker**: Automatically locates Crimson Desert (Steam App ID `3321460`) via Steam registry keys, `libraryfolders.vdf`, `appmanifest_3321460.acf`, and common drive layouts—or lets you pick any custom install path. Includes a **Re-extract Game Assets** button in **Settings** for future game patches.
- **No Node.js Runtime or Local Server**: Asset extraction (Jenkins `hashlittle`, OpenSSL-compatible ChaCha20, LZ4 block decompression, `0.pamt`/`*.paz`, `.pac`, `.pab`, `.pabc`, `DXT1`/`DXT5`/`BC5U` `.dds` decoding), preset management, and mod generation all run in native Rust via Tauri IPC.
- **Real-Time WebGL2 3D Preview**: Displays the round-ear human body (`phm_00_nude_00_0001.pac`), underwear, teeth, eyes with centered irises/pupils, alpha-blended eyebrows, and your choice of head (**Myurdin**, **Kliff**, or **Muskan**) using decoded in-game diffuse and BC5U normal maps.
- **Strict Symmetric Muscle-Volume Controls**:
  - 14 pure muscle-volume groups (chest, lats, mid-torso, waist, traps, neck, side/front/rear delts, biceps, triceps, forearms, hips, thighs, calves) plus global `CharacterScale` and `HeadScale`.
  - Strict **87-bone** symmetric allowlist with automatic `L -> R` mirror enforcement and Segment Scale Compensate (SSC) 3x3 basis scaling + `invParentScale` propagation.
  - All structural skeleton, joint, limb, hand, finger, foot, head, ear, IK, and bone-length axes remain 100% vanilla.
- **Single-Head Export & Verified Mod Fixes**:
  - Single head variant selector (**Myurdin** / **Kliff** / **Muskan**), two-way synced with the 3D viewport—always exports **one** Kliff-only mod to prevent DMM conflicts.
  - Uses dedicated unused slot `phm_00_nude_01_0003_macduff` (zero NPC impact).
  - Native `1_phm` single-table `phm_00_nude_01_0003.pabc` (`82,344` B, `ver = 0x01000134`, `420` bones) with human `[1, 1, 1]` `Bip01 Head`, normal round human ears, and variant-matched facial bones (eliminates the face-to-head seam gap).
  - Binary `.prefab` written to `character/bin__/prefab/1_pc/01_phm/nude/phm_00_nude_01_0003_macduff.prefab`; `.prefabdata_xml` omits `<BaseCharacterScale>` so height never double-stacks.
  - Patched `character/descriptors/customizationmeta/meshparam_example_kliff.xml` empties only `Index="0"` (Body) and `Index="1"` (Head), keeping **all 192 Barber Shop options** (`DecorationParam` + `MeshParam Index="2..6"`) intact.
  - Optional direct install into your configured DMM `mods` folder (never hardcoded) and/or standalone `.zip` export (with optional **Save As** dialog).
- **JSON Presets**: Save, load, delete, import, and export presets (fully compatible with `v1.json`).

## Local App Data Layout

All extracted cache files, settings, saved presets, and default `.zip` exports are stored under:

```text
%LOCALAPPDATA%\com.brawlerkliff.bodystudio\
  settings.json
  cache\
  presets\
  exports\
```

## Development & Building (Windows)

Requirements:
- Rust stable (`x86_64-pc-windows-msvc`) + MSVC Build Tools / Windows SDK
- Node.js + npm (build-time only for `@tauri-apps/cli`)
- WebView2 runtime (built into Windows 10/11)

```powershell
# Install build-time Tauri CLI
npm.cmd install

# Run unit tests (and byte-exact parity test when Crimson Desert is detected)
Set-Location src-tauri
cargo test -- --nocapture

# Build release standalone .exe and NSIS installer
Set-Location ..
npx.cmd tauri build
```

Release outputs:
- Standalone executable: `src-tauri/target/release/brawler-kliff-body-studio.exe`
- NSIS installer: `src-tauri/target/release/bundle/nsis/Brawler Kliff Body Studio_1.0.0_x64-setup.exe`

### Optional Parity Test Env Vars

The integration test in `src-tauri/tests/parity.rs` auto-detects Crimson Desert on the host (skipping game-dependent assertions if not installed). To additionally compare extracted cache files and generated mods byte-for-byte against golden reference directories, set:
- `BKS_GOLDEN_STUDIO_DIR` — path to a reference `Brawler_Kliff_Studio` folder (containing `data/` and `presets/v1.json`)
- `BKS_GOLDEN_DMM_DIR` — path to a reference DMM `mods/` folder containing `Brawler Kliff Custom - {Myurdin,Kliff,Muskan} Head`

## License

MIT License — see [LICENSE](LICENSE).
