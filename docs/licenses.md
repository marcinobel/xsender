# Licenses and reuse

Checked on 2026-12-07.

| Project | License found | How xsender uses it |
|---|---|---|
| gSender (Sienci-Labs/gsender @ 19b19e3) | GPL-3.0 (`LICENSE` file). `package.json` says MIT, but the `LICENSE` file governs. | Feature reference and test oracle only. No gSender code or assets are copied into xsender. `scripts/gsender-oracle/` runs gSender's own reader from `.refs/gsender` (not committed) to produce `crates/xsender-gcode/tests/data/gsender-oracle.json`: line counts and bounding boxes, which are facts about the example files. The example G-code files stay in `.refs` and are not committed. |
| SolidCraft (tangency-labs/solidcraft) | MIT / Apache-2.0 for code, plus `LICENSE-BRAND`: its name, logo, icons and SVG icon masters are not licensed for reuse. | Design inspiration only (layout, density, floating panels). xsender uses its own name, palette, icons and no SolidCraft assets. |
| grblHAL core and Simulator | GPL-3.0 (core), see each repo. | Built locally from pinned sources in `.refs` for tests only. xsender ships a small patch (`sim/patches/`) to the simulator, not the simulator itself. The patch changes GPL-3.0 code, so the files in `sim/patches/` are GPL-3.0, not MIT/Apache. |
