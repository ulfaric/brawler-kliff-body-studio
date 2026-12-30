# Brawler Kliff Body Studio: builds and releases

What `veilnet:release` runs here.

| | dev build | release |
|---|---|---|
| Of | none | Windows x64 standalone `.exe` + NSIS installer |
| Asked for by | — | the owner alone |

There is no automated CI release pipeline; merges into `main` publish nothing.

## Local release build (owner-requested only)

1. Confirm `powershell -ExecutionPolicy Bypass -File scripts/check.ps1` passes on a clean tree.
2. Run `npx.cmd tauri build` from the repository root.
3. Outputs:
   - `src-tauri/target/release/brawler-kliff-body-studio.exe`
   - `src-tauri/target/release/bundle/nsis/Brawler Kliff Body Studio_<version>_x64-setup.exe`
4. Mandatory distribution audit before sharing:
   - Confirm zero game files (`.pac`, `.pab`, `.pabc`, `.dds`, `.paz`, `.pamt`, `.prefab`,
     `.app_xml`, `.pac_xml`, `.prefabdata_xml`) are tracked or bundled.
   - Confirm zero hardcoded host paths (`E:\`, user home paths) appear in tracked files or release
     binaries.
