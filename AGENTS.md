# Brawler Kliff Body Studio: branches and releases

These rules hold for every change and are followed by the shared VeilNet skills.

**Skills.** The shared VeilNet workflows live in the `veilnet` plugin (`veil-net/skills`): `veilnet:maintenance`, `veilnet:feature`, `veilnet:issues`, `veilnet:release`, and `veilnet:ui-ux-design`. What is specific to this repository lives in `.agents/project/`:

- `.agents/project/context.md`: authoritative design intent, standing constraints, settled decisions, threat model, performance priorities, invariants, and design references;
- `.agents/project/reference.md`: toolchain, layout, commands, areas and their tests, baseline, dependencies, and CI/CD map;
- `.agents/project/hazards.md`: repository- and Windows-specific traps;
- `.agents/project/release.md`: Windows desktop build and distribution rules;
- `.agents/project/ui/README.md`: desktop UI/UX design rules, tokens, Tauri IPC capability map, preview workflow, and verification checks.

Where `.agents/project/` says more than a shared skill, or says otherwise, the pack holds.

- **`main` is the base branch.** Work branches are cut from an up-to-date `main` (`issues/<YYYY-MM-DD>`, `ui/<slug>`, `feature/<slug>`, or `maintenance/<YYYY-MM-DD>`).
- **No GitHub Actions.** All Rust checks, pack checks, builds, zero-asset audits, and WebGL2 UI checks run locally on Windows (`scripts/check.ps1`).
- **Merge into `main` only on the owner's word**, once verification passes and audit rounds converge. A merge publishes nothing.
- **Release only when asked** (`.agents/project/release.md`).
- **Strict zero-asset & license boundary:** zero copyrighted Crimson Desert files may ever be committed or bundled, and `DMM.exe` / `dmm_parser/*` must never be read, disassembled, or inspected.
