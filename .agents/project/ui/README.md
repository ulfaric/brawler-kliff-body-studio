# Brawler Kliff Body Studio: desktop UI/UX pack

Adapts `veilnet:ui-ux-design` to this repository's real desktop stack. Where this file differs from
the shared Next.js/shadcn/Tailwind/phone-first web-console rules, **this file holds**.

## Stack & target viewports

- **Real stack:** Tauri v2 WebView2 + single-file HTML/CSS/JS + WebGL2 (`frontend/index.html`).
- **Not used here:** Next.js, shadcn/ui, Base UI, Tailwind 4, `lucide-react`, `motion`, or
  `react-bits`. Keep zero runtime JS dependencies and zero build step for `frontend/index.html`.
- **Target viewports:** Windows desktop **`1440x900`** (primary) and **`1280x800`** (compact
  laptop; viewport HUD must stay single-row without wrapping), minimum usable **`1080x720`**.
  Phone layouts (`390x844`) are out of scope for this Windows desktop 3D studio.
- **Theme:** Obsidian/slate dark studio theme with amber primary accent (CSS custom properties in
  `frontend/index.html` `:root`: `--bg`, `--panel`, `--panel-2`, `--border`, `--text`, `--muted`,
  `--accent`, `--accent-hover`, `--accent-dim`, `--ok`, `--err`, `--radius`, `--font`, `--mono`).

## Tauri IPC capability map (`src-tauri/src/lib.rs`)

Every interactive control must map to one of these existing commands:

| Command | Purpose |
|---|---|
| `get_app_state` | Load settings, detected Steam path, cache status/meta, app-data dirs |
| `detect_game_path_cmd` | Auto-detect Crimson Desert install folder |
| `save_settings` | Validate & persist `gamePath` and `dmmModsPath` |
| `extract_game_assets` | Run extraction into local app-data cache (emits `extraction-progress`) |
| `get_asset_json` | Read `skeleton.json`, `meshes_meta.json`, or `textures_meta.json` |
| `get_asset_binary` | Read `meshes.bin` or `textures.bin` as IPC binary `Response` |
| `list_presets_cmd` | List saved sanitized JSON presets |
| `save_preset_cmd` | Save current scales & bone overrides to library |
| `delete_preset_cmd` | Delete a preset JSON file by ID |
| `import_preset_file_cmd` | Import a `.json` preset file (optionally saving to library) |
| `export_preset_file_cmd` | Export a `.json` preset file via Save As path |
| `generate_mod_cmd` | Emit one Kliff-only mod to DMM folder and/or `.zip` |
| `open_folder_cmd` | Open configured folder in Windows Explorer |

Dialog plugin (`tauri-plugin-dialog`) handles native folder/file open and save pickers.

## Desktop UI/UX rules

1. **Calm single-row viewport HUD.** Top and bottom overlays over the WebGL2 canvas must stay on
   one row at `1280x800` and `1440x900`. Avoid stacking extra hint banners over the 3D model.
2. **Short help + accessible info tips.** At most one short subtitle line per section; technical
   details (vanilla-locked bone allowlist, slot/prefab/Barber notes, camera shortcuts) live behind
   hover/click/focus `?` info tips rather than boxed walls of text.
3. **One primary action per region.** Reserve solid amber CTA styling for the single main action in
   a view (`Generate Mod` on Export, `Extract Game Assets & Launch Studio` on first-run setup).
   Secondary actions (`Re-extract Game Assets`, `Auto-Detect`, `Browse...`, `Save`, `Import...`,
   `Export...`) use muted/outline styling.
4. **No blocking `alert()`.** Surface validation errors, confirmations, and success messages
   inline or via a non-blocking dismissible toast.
5. **Inline destructive confirmation.** Deleting a saved preset requires an inline `Confirm` /
   `Cancel` step instead of immediate irreversible deletion.
6. **Group with space, not heavy borders.** Prefer whitespace and hairline dividers for repeating
   muscle-group rows inside the scrollable inspector.
7. **Monospace tabular numbers.** Scale values, height, tweak counts, and IDs use `font-mono` with
   `font-variant-numeric: tabular-nums`.
8. **Keyboard & reduced motion.** Provide accessible `role`/`aria-selected`/`aria-label`, clear
   `:focus-visible` outlines, and `@media (prefers-reduced-motion: reduce)` handling.
9. **3D accuracy stays untouched.** Do not alter WebGL2 skinning math, shaders, or verified native
   `1_phm` head rendering (`Myurdin`, `Kliff`) as part of UI polish.

## Preview workflow (Step 3 of `veilnet:ui-ux-design`)

Before editing `frontend/index.html` for a redesign, copy it to a scratch directory outside the
repository, serve it with a mock `window.__TAURI__` bridge reading local extracted cache files on
port `0`, capture `1440x900` PNG screenshots (checking zero HUD wrapping at `1280x800` and zero
console/WebGL errors), tear down the scratch server by recorded PID, and present the PNGs for
owner approval.

## Verification

- Confirm zero console errors and zero WebGL errors.
- Confirm single-row HUD at `1280x800` and `1440x900`.
- Inspect `Sculpt`, `Export`, `Settings`, and first-run setup modal states visually.
- Verify keyboard tab/focus navigation and inline preset save/delete/toast feedback.
