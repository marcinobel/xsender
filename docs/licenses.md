# Licenses and reuse

Checked on 2026-12-07.

| Project | License found | How xsender uses it |
|---|---|---|
| gSender (Sienci-Labs/gsender @ 19b19e3) | GPL-3.0 (`LICENSE` file). `package.json` says MIT, but the `LICENSE` file governs. | Feature reference and test oracle only. No gSender code or assets are copied into xsender. `scripts/gsender-oracle/` runs gSender's own reader from `.refs/gsender` (not committed) to produce `crates/xsender-gcode/tests/data/gsender-oracle.json`: line counts and bounding boxes, which are facts about the example files. The example G-code files stay in `.refs` and are not committed. |
| SolidCraft (tangency-labs/solidcraft) | MIT / Apache-2.0 for code, plus `LICENSE-BRAND`: its name, logo, icons and SVG icon masters are not licensed for reuse. | Design inspiration only (layout, density, floating panels). xsender uses its own name, palette, icons and no SolidCraft assets. |
| grblHAL core and Simulator | GPL-3.0 (core), see each repo. | Built locally from pinned sources in `.refs` for tests only. xsender ships a small patch (`sim/patches/`) to the simulator, not the simulator itself. The patch changes GPL-3.0 code, so the files in `sim/patches/` are GPL-3.0, not MIT/Apache. |
| IBM Plex Sans and Plex Mono (IBM, `apps/xsender-ui/assets/fonts/`) | SIL Open Font License 1.1 (`OFL.txt` next to the fonts); Reserved Font Name "Plex". | Bundled in the window unchanged: Plex Sans, Plex Mono Regular and, from 2026-12-16, Plex Mono SemiBold (v2.005, from github.com/IBM/plex) for the position digits. The OFL lets the fonts ship inside software under any licence as long as they keep the OFL; a changed font may not use the name "Plex". |
