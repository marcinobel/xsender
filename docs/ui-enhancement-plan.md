# xsender UI enhancement plan

Status: applied and merged to `main` with PR #1 (2026-12-09). Superseded in part by `docs/ui-plan-2026-12-16.md`: sizes, colours and names that its E1, E2, E4, E7, E9 (Idle grey), D1, D5 and D6 changed follow that plan (DRO without leading zeros, gloved shop-floor sizes, choices in the text colour, shop-floor edges in the desk colours, no Tools › Tool page, the Rotary page switch only in Settings › Machine, the tab named Machine). Covers all 159 findings from the UX flows, visual craft, accessibility and shop-floor reviews (ids are quoted as written in the review JSON).

| Package | Findings | Status | Open points (open core work: [`docs/core-followups.md`](core-followups.md)) |
|---|---|---|---|
| P1 – Theme tokens and visual foundation | 21 | applied | none (`Config` fields added in PR #1) |
| P2 – Component kit, layout rects, permission helpers | 18 | applied | pixel snapshots need the `egui_kittest` `snapshot`/`wgpu` features (new crates) |
| P3 – Window shell, safety cluster, state rail, alerts | 44 | applied | none (`Config` field added in PR #1) |
| P4 – Safety gating and keyboard safety | 28 | applied | daemon-side guards and default-key changes are declined (section 3) |
| P5 – Control and program card redesign | 41 | applied | overrides sit below the fold at 1600×1000 |
| P6 – Tools, settings, info pages, visual regression | 7 | applied | structural snapshots only, see P2 |
| Declined parts | 18 | declined with reason | section 3 |

Coverage check (2026-12-09): all 159 review finding IDs (ux-flows 48, shop-floor 34, visual-craft 42, accessibility 35) appear on a package `Findings:` line; 18 of them also have a part declined, each with its reason in section 3. No finding is unassigned.

Scope rules for every package:

- Changes stay inside `apps/xsender-ui` (plus `scripts/ui-screenshots.sh` and `docs/`).
- No change to machine behaviour in `crates/xsender-core`. Where a finding asked for a daemon guard, the UI guard is built and the daemon part is listed under "Deferred".
- No change to default keyboard shortcuts (the parity plan owns them). The UI may refuse, consume or re-route a key event, but the bindings in `config.rs` stay as they are.
- Every existing feature stays reachable (moved features get a link from their old place).
- Hold/Resume and a Stop are visible in every state and every layout.
- No SolidCraft name, logo, icons or assets anywhere, including source comments.

---

## 1. Design direction

### 1.1 Options considered

| Option | Idea | Strength | Why not chosen |
|---|---|---|---|
| A. Quiet slate + state rail (chosen) | Keep the slate palette and IBM Plex, make everything quiet, and give the machine state one loud, consistent signal: a coloured rail under the top bar, echoed on the DRO and the live G-code line. Safety controls live in a fixed column on the right. | Reads from 3 m; calm when nothing is wrong; builds on what works today. | – |
| B. Hi-viz workshop | Black and signal-yellow industrial look, chunky borders everywhere. | Very legible. | Loud all the time, so the alarm state has nowhere to go; yellow collides with the warn (Hold) meaning. |
| C. Instrument panel | Amber LCD-style DRO and gauges on near-black. | Distinctive. | Amber clashes with the warn semantic, and skeuomorphic gauges cost width in a 344 px panel. |

Option A takes one idea from C: the DRO is a precision instrument – tabular Plex Mono at 28 pt with leading zeros dimmed.

### 1.2 Personality

- Tone: serious (radii 4–10, no bounce, no gradients on controls).
- Density: dense but tiered – "Comfortable" for the desk, "Shop floor" for gloves and distance.
- Temperature: cool slate neutrals; warmth only comes from state colours.
- Signature move: the **state rail** – a 4 px full-width band under the top bar, painted in the derived state colour (accent running, warn hold or paused, err alarm, ok idle with no job). The same colour shows as a 3 px left edge on the DRO block and on the current G-code line. One colour, three places, readable from across the room. Everything else stays neutral, so the rail is the only thing that changes colour by state.

### 1.3 Layout and grid

4 px base grid. All values become constants in `theme::layout` and one `LayoutRects` struct, computed once per frame and used by every card, the viewport, the view toolbar, toasts and banners (no card computes another card's position any more).

| Token | Comfortable | Shop floor | Use |
|---|---|---|---|
| `layout::BAR_H` | 52 | 64 | Top bar height (grows from 46 to fit the safety cluster) |
| `layout::RAIL_H` | 4 | 6 | State rail under the top bar |
| `layout::STATUS_H` | 28 | 32 | Status bar |
| `layout::GUTTER` | 12 | 12 | Gap between cards and the window edge |
| `layout::LEFT_W` | 320 | 340 | Program card width (fixed min and max) |
| `layout::RIGHT_W` | 344 | 372 | Machine card width (fixed min and max) |
| `layout::RAIL_W` | 40 | 48 | Collapsed machine panel rail (tab icons) |
| `layout::ACTION_BAR_H` | 64 | 72 | Narrow layout only: pinned bottom safety bar |

Wide layout (above the existing `display::narrow` breakpoint):

```
┌ top bar: brand · connection pill · [rotary chip] ········ state pill · progress chip · │ Hold/Resume │ Stop job │ ·16· │ Stop now │ bell ┐
├ state rail (4 px, state colour) ─────────────────────────────────────────────────────────────────────────────────────────────────────┤
│ Program card 320  │            view toolbar (centred in view rect)          │ Machine card 344                                      │
│  header (pinned)  │   toasts: top-right of view rect, under the toolbar     │  tabs (pinned)                                        │
│  run row (pinned) │   alert banner: centre-top of view rect                 │  scroll body                                          │
│  scroll body      │   console card: bottom of view rect                     │                                                       │
└ status bar ──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

Narrow layout (tablet, portrait, 800×900): program card on top with run row pinned and the rest scrolling; machine card below with its own scroll and a "Console" tab; a pinned **bottom action bar** (`ACTION_BAR_H`) holding Hold/Resume, Stop job and Stop now at 56 px height. Cards are clipped to their rects (`set_clip_rect`) and can never overlap.

Fixed widths: every card calls `ui.set_min_width(w); ui.set_max_width(w);` and uses `horizontal_wrapped` for rows that may be long.

### 1.4 Type scale

Base 13 pt, ratio 1.125 (major second) for UI text, with an intentional jump for the DRO and distance mode. All sizes are egui points, so they scale with the UI size setting and Cmd +/– zoom (the egui equivalent of rem). Registered as named `TextStyle`s; `.size(<literal>)` is banned outside `theme.rs`.

| Token | Size | Family / weight | Line height | Use |
|---|---|---|---|---|
| `ty::CAPTION` | 11.5 | Plex Sans semibold, +0.6 letter spacing, uppercase | 16 | Section titles (POSITION, JOG) |
| `ty::SMALL` | 12 | Plex Sans 420 | 16 | Help text, captions, status bar, form labels |
| `ty::BODY` | 13 | Plex Sans 420 | 20 | Default text and buttons |
| `ty::BUTTON_LG` | 15 | Plex Sans semibold | 20 | Safety cluster, run row, primary actions |
| `ty::TITLE` | 15 | Plex Sans semibold | 20 | Card titles, file name, dialog titles |
| `ty::HEADING` | 17 | Plex Sans semibold | 24 | State pill text in Shop floor, modal titles |
| `ty::MONO` | 12 | Plex Mono | 16 | G-code list, console, gutter (same size so baselines match) |
| `ty::DRO` | 28 | Plex Mono | 32 | Work position (Comfortable) |
| `ty::DRO_LG` | 44 | Plex Mono | 48 | Work position, "Big DRO" |
| `ty::DRO_SM` | 21 | Plex Mono | 28 | Work position when the value is too long for its column (one size down, never clipped) |
| `ty::DISPLAY` | 64 | Plex Mono | 72 | Distance-mode progress percent |

Minimum text size anywhere is 11.5 (was 10.5). UI size choices become 85, 100, 115, 130, 150, 175, 200 %, and keyboard zoom is saved.

### 1.5 Colour tokens

Three tiers: global palette values (below) → alias tokens in `Tokens` (role names, theme-agnostic) → component use through helpers (`Tone`, `segmented`, `inset`). Themes swap the alias set only. Contrast ratios were computed with the WCAG 2.x formula for every pair in the tables.

Surfaces and text (unchanged unless marked):

| Token | Dark | Light | Notes |
|---|---|---|---|
| `bar` | #171B21 | #E6E9EE | Top and status bar |
| `field` | #1A1F26 | #FFFFFF | Inputs, DRO block, insets |
| `panel` | #22272F | #F4F6F8 | Cards |
| `header` | #2A303A | #E9ECF0 | Neutral button fill |
| `hover` | #333B47 | #DDE3EA | Hover fill |
| `pressed` (new) | #262C35 | #D3DAE3 | Pressed fill (no longer looks like "selected") |
| `border` | #38404C | #C9D0D9 | Card edges (decorative only) |
| `control_border` (changed) | #7E8794 | #707B8B | Input and button edges – 4.13:1 / 3.96:1 on panel |
| `text` | #E1E5EA | #1C222B | 11.86:1 / 14.76:1 on panel |
| `dim` | #8F98A6 | #5B6573 | 5.15:1 / 5.45:1 on panel, 4.86:1 on light bar |
| `accent` (light changed) | #22A6C8 | #0B6A83 | Text, focus and selected strokes – 5.26:1 / 5.70:1 on panel |
| `accent_soft` | #174655 | #C9E8F0 | Selected fill (always paired with an accent stroke) |
| `ok` (light changed) | #46C08A | #17704A | Text use – 6.55:1 dark panel, 5.00:1 light bar |
| `warn` (light changed) | #E8A93C | #8A5600 | Text use – 7.27:1 dark panel, 5.06:1 light bar |
| `err` (light changed) | #EE5E5A | #C02B27 | Text use – 4.56:1 dark panel, 4.77:1 light bar (Stop now sits on the bar), 5.36:1 light panel |

Action fills and their text colours (new; `Tone` maps to these pairs):

| Tone | Dark fill / text | Ratio | Light fill / text | Ratio |
|---|---|---|---|---|
| `Neutral` | #2A303A / #E1E5EA | 10.49 | #E9ECF0 / #1C222B | 13.50 |
| `Primary` (accent) | #22A6C8 / #0E1116 | 6.62 | #0B6A83 / #FFFFFF | 6.17 |
| `Ok` (Run, Resume, Allow) | #46C08A / #0E1116 | 8.26 | #17704A / #FFFFFF | 6.08 |
| `Warn` (Hold, Pause, Unlock) | #E8A93C / #0E1116 | 9.16 | #E8A93C / #1C222B | 7.75 |
| `Danger` (Stop job, Stop now in alarm) | #C4363A / #FFFFFF | 5.34 | #C62F2B / #FFFFFF | 5.46 |
| `DangerOutline` (Stop now at rest, Stop jog) | transparent, 1.5 px #EE5E5A / #EE5E5A | 5.25 on bar | transparent, 1.5 px #C02B27 / #C02B27 | 4.77 on bar |

Deliberate choice: in dark mode every fill carries near-black text, except Danger, which is a deeper red with white text. Stop is therefore the only white-on-colour button in the dark UI, so it stands out by shape, colour and text treatment at once.

Axis colours (DRO letters, jog key edges, Go-to labels):

| Axis | Dark | Ratio on field | Light | Ratio on field |
|---|---|---|---|---|
| X | #F06A63 | 5.48 | #C62F2B | 5.46 |
| Y | #57C46B | 7.50 | #176F45 | 6.18 (5.71 on panel) |
| Z | #6AA1F8 | 6.36 (5.10 on header) | #1F5FD0 | 5.82 |

3D view (move the hard-coded light palette out of `viewport.rs`; "done" means dim neutral in both themes):

| Token | Dark | Ratio | Light | Ratio | Stroke |
|---|---|---|---|---|---|
| `view_cut` (to cut) | #3FC1E0 | 6.19 on view_top | #0B6A83 | ≈4.6 on view_bottom | 1.6 px solid |
| `view_done` | #7D8796 | 3.60 on view_top | #6E7682 | 3.49 on view_bottom | 1.0 px dashed 4/3 |
| `view_rapid` | #C9A24A | 5.46 on view_top | #8A6A1C | 3.84 on view_bottom | 1.0 px dashed 2/3 |
| `view_live` | `accent` | – | `accent` | – | 2.5 px, current segment |
| `view_text`, `tool[6]`, `laser` | moved from `viewport.rs` into Tokens | | | | |

The "Light view colours" option is replaced by "3D background: follow window / dark / light" (default follow).

Shop floor (high-visibility) overrides: `control_border` = `text` at 1.5 px, focus ring 3 px, state rail 6 px, section captions in `text` instead of `dim`. This is the high-contrast mode; it is a token override, not a separate palette.

### 1.6 Spacing, radius, elevation, motion

- Spacing: `space::XXS 2, XS 4, S 8, M 12, L 16, XL 24, XXL 32`. `item_spacing = (8, 4)`; groups inside a card use S, sections use L above the caption. Inner spacing is always smaller than card padding (12).
- Radius: `R_SM 4` (buttons, inputs), `R_MD 6` (insets, segmented track), `R_LG 10` (cards, toolbar, dialogs, toasts), `R_PILL 255` (state pill, chips, badges).
- Elevation (chosen by theme): `e1` cards {0,2, blur 8, alpha 60 dark / 18 light}; `e2` toasts, menus {0,6,18, 80/24}; `e3` modals and approval {0,12,32, 110/32} plus a scrim of black alpha 110 (dark) / 60 (light). Dark cards keep their 1 px border for edge definition.
- Motion: `motion::FAST 0.08 s` (hover, exit), `BASE 0.14 s` (toast and banner enter, segmented change), `SLOW 0.22 s` (modal enter, view transition). Enter eases out (`emath::easing::cubic_out`), exit eases in and uses FAST. No bounce. `theme::reduce_motion()` returns 0 durations: opacity cross-fades only, the probe preview becomes static numbered dots, the view jumps instead of animating, and the state rail never pulses. On first run, if the user has not set "Reduce motion", seed it from macOS `com.apple.universalaccess reduceMotion`.

### 1.7 Component states

| State | Neutral button | Tone button (Ok/Warn/Primary/Danger) | Segmented / choice | Input |
|---|---|---|---|---|
| Default | `header` fill, 1 px `control_border`, `text` | tone fill, tone text | track `field`; item transparent, `dim` | `field`, 1 px `control_border` |
| Hover | `hover` fill, border unchanged (no accent on hover) | fill lightened 8 % (dark) / darkened 8 % (light) | `hover` fill | border `text` |
| Focus (keyboard) | global 2 px `accent` ring, 2 px outside, `R_SM+2` – shown only after Tab/arrow input ("focus-visible") | same ring, sits on the panel, not on the fill | same | ring plus 1.5 px accent border while editing |
| Pressed | `pressed` fill, label offset 1 px down | fill darkened 12 % | `pressed` | – |
| Selected | – | – | `accent_soft` fill + 1.5 px `accent` stroke + semibold + leading check glyph (jog steps: a small accent check badge in the top-right corner instead, so each step ladder fits one row; VD M-3. The badge sits one radius inside the corner, so it stays inside the step, and its radius is the density metric `step_mark_r`: 5 px at the desk, 7 px in Shop floor; VD N-L1, N-L2); AccessKit `selected`/`toggled` | – |
| Disabled | transparent fill, a dashed edge (so it differs from an enabled button by its edge, not only its text): 1 px in every density, 2/3 px dashes, halfway between `border` and `dim`, following the `radius::SM` corners – quieter than an enabled control's solid edge (VD M-1, L-1), text `dim` (at least 3:1; egui's own widgets fade to `DISABLED_ALPHA` 0.6, also at least 3:1); reason via `on_disabled_hover_text` (and on focus), plus one visible reason line per disabled group for touch (`ui_kit::off_line`; Run shows its first reason) | same as neutral disabled (never a grey filled box that looks available) | items `dim` 70 % | `field`, 1 px `border`, `dim` |
| Error | – | – | – | 1.5 px `err` stroke + message line below in `err` with "!" glyph, AccessKit live assertive |
| Loading | – | label replaced by spinner + verb ("Probing…") | – | – |
| Success | inline check icon + `ok` text (`ui_kit::done_line`, the one look for every "done" line; VD N-L3), or toast | | | |

Sizes (Comfortable / Shop floor): control height 28 / 40, small control 24 / 32 (floor for any action that moves the machine or changes zero: 32 / 44), jog key 52×44 / 64×56, safety cluster 112×40 / 128×52, override step 40×28 / 48×36. Gap between adjacent destructive and non-destructive controls is at least `space::M`.

### 1.8 Iconography

No icon font and no new dependency. A small painter-drawn set in `ui_kit/icons.rs`: 16 px grid, 1.5 px round-cap stroke, drawn in the current text colour, so it themes for free and keeps a consistent weight (replacing the mixed `» × →0 ↖ − +` glyphs). Set: caret-down/right, close, more (⋯), sidebar, zoom-in/out, fit, home, crosshair (set zero), target (go to), stop (square), pause, play, bell, shield, pencil, undo, warning, check, info, plug, bookmark, eight jog arrows, spindle CW/CCW, rotary. Safety and zero actions always pair the icon with a text label; icon-only buttons get an AccessKit name and a tooltip.

### 1.9 Safety affordances (the rules)

1. One safety cluster, always at the right of the top bar (wide) or in the bottom action bar (narrow), same order in every state: `[Hold ⇄ Resume] [Stop job – only while a job is active] ·16 px· [Stop now]`. Hold at rest is a neutral filled button (`header` fill, `control_border` edge) and turns amber (warn) while something moves; it is never drawn as an outline, because in the component kit an outline with a dashed edge means disabled (1.7). Stop now (soft reset) is a danger outline, filled only in Alarm or Door. Key hints shown under each label in Shop floor.
2. One vocabulary: Hold, Resume, Stop job, Stop now (soft reset), Stop jog. The bare word "Stop" is never used alone.
3. One derived display state (`display_state(m)`) feeds the state pill, the rail, the window title and the progress chip – so a paused job never shows green "Idle".
4. One permission helper (`gate.rs`): `machine_free`, `can_set_zero`, `can_jog`, `job_active`, `tc_ready`, `run_blocked`. Every button and every shortcut uses the same helper, and every disabled control says why.
5. Coordinate actions (Set 0, offsets) and motion actions (Go to 0, Park, Home) are visually different: Set 0 is an accent outline with a crosshair icon; Go actions are neutral with a target icon and live in the motion row.
6. Every zero or position change is undoable for 8 s (toast with Undo, using the existing `set_position` op) and flashes the changed DRO row.
7. Errors that matter (alarm, lost connection during a job, errors in "toasts off" mode) become a persistent alert banner, not a timed toast.

---

## 2. Implementation packages

Order is foundation-first. Each package ends with `cargo test -p xsender-ui` green and `scripts/ui-screenshots.sh` re-run. Tests whose labels change are updated in the same package.

### P1 – Theme tokens and visual foundation

Status: applied. Open points: `ui_density`, `vis_background` and an unset `reduce_motion` needed matching fields in `crates/xsender-core` `Config` (resolved: the fields were added in the PR #1 review fixes, so the daemon keeps them); the outline disabled style for every button lands with `tone_btn` in P2 (egui applies disabled as an opacity fade).

Files: `apps/xsender-ui/src/theme.rs`, `apps/xsender-ui/src/viewport.rs`, `apps/xsender-ui/src/app/display.rs`, new `apps/xsender-ui/tests/ui_theme.rs`.

Changes:

- Replace the doc comment at `theme.rs:2` with a neutral one (no product names).
- Extend `Tokens` with `pressed`, the fill/on-fill pairs (`ok_fill/on_ok`, `warn_fill/on_warn`, `accent_fill/on_accent`, `danger_fill/on_danger`), `view_cut/view_done/view_rapid/view_text/tool[6]/laser`; apply the dark and light values from section 1.5 (control_border, light ok/warn/accent, axis colours, view colours).
- Add `pub enum Tone { Neutral, Primary, Ok, Warn, Danger, DangerOutline }` and `fn solid(tone) -> (fill, fg, stroke)`.
- Add `ty`, `space`, `radius`, `elevation` (e1/e2/e3 per theme), `motion` and `layout` modules; register named text styles; `item_spacing (8,4)`, `interact_size.y` from density.
- Add `Density { Comfortable, ShopFloor }` read from config key `ui_density` (UI-only key), with the size table from 1.7 and Shop floor overrides (thicker borders, 3 px focus).
- Visuals: hover keeps `control_border` (no accent), pressed uses `pressed`, selection stroke 1.5 px accent, focus stroke 2 px accent, disabled styling per 1.7, radii from tokens.
- `theme::reduce_motion()` getter and macOS seed on first run (only when the user never set it).
- `viewport.rs`: `pal()` reads only `T`; done and rapid drawn dashed; current segment 2.5 px accent.
- `display.rs`: UI size options 85–200 %, persist keyboard zoom, "Light view colours" becomes "3D background: follow / dark / light" (default follow), add the Density picker next to Size.

Acceptance:

- `tests/ui_theme.rs`: a relative-luminance function asserts every pair in section 1.5 tables at ≥ 4.5:1 (text), ≥ 3:1 (control borders, toolpath strokes, focus ring) for both `DARK` and `LIGHT`.
- `grep -rn '\.size(' apps/xsender-ui/src --include=*.rs | grep -v theme.rs` returns nothing (enforced by a test that scans `src/`).
- `grep -rn 'from_gray\|from_rgb' apps/xsender-ui/src | grep -v theme.rs` returns nothing.
- `ui_display.rs` updated: density and 3D background options round-trip to config.
- Screenshot 08 (light) shows every button label legible.

Findings: visual-craft-VD-002, visual-craft-VD-008, visual-craft-VD-009, visual-craft-VD-013, visual-craft-VD-014, visual-craft-VD-015, visual-craft-VD-024, visual-craft-VD-025, visual-craft-VD-029, visual-craft-VD-030, visual-craft-VD-038, visual-craft-VD-039, accessibility-A11Y-14, accessibility-A11Y-15 (tokens here; the state pill redraw – text in a filled tone, not tint – lands in P3), accessibility-A11Y-16, accessibility-A11Y-17, accessibility-A11Y-25, accessibility-A11Y-26, ux-flows-UX-011, ux-flows-UX-046, shop-floor-UX-007.

### P2 – Component kit, layout rects and permission helpers

Status: applied. Open points: the `egui_kittest` `snapshot` and `wgpu` features are proposed, not enabled (they pull in new crates; needs approval before P6); `program_pinned` is not in `LayoutRects` yet (its height depends on the P5 run row); the narrow-layout `action_bar` rect is reserved but empty until P3 fills it; egui still draws its own focus stroke on focused widgets (`theme.rs` `widgets.active.bg_stroke`), so keyboard focus shows both that stroke and the new global ring until the theme drops it; gates exist in `gate.rs` but buttons and shortcuts adopt them in P4. Fixed card widths clip, so rows that were wider than the card now use `horizontal_wrapped` (shortcut list rows were rebuilt to truncate the label), guarded by the clipped-control scans in `tests/ui_layout.rs` and `tests/ui_settings.rs`.

Files: new `apps/xsender-ui/src/ui_kit/mod.rs`, `ui_kit/icons.rs`, `ui_kit/a11y.rs`, new `apps/xsender-ui/src/app/gate.rs`, new `apps/xsender-ui/src/app/layout.rs`, `apps/xsender-ui/src/lib.rs`, `apps/xsender-ui/src/app.rs` (`btn`, `big_btn`, `chip` replaced), `apps/xsender-ui/tests/common/mod.rs`, new `apps/xsender-ui/tests/ui_kit.rs`, new `apps/xsender-ui/tests/ui_layout.rs`, `apps/xsender-ui/Cargo.toml` (dev-dependency features only, proposed in the PR).

Changes:

- `ui_kit`: `tone_btn(ui, text, Tone, enabled) -> Response` (replaces `big_btn`, picks text colour from the pair, so Home in light is `text` on `header`); `btn` with density floor (replaces every `.small()`/`small_button` on actions); `segmented<T>(ui, &mut T, &[(T, &str)])` using `Button::selectable` so AccessKit gets the selected state; `choice()` (check glyph + accent stroke); `tabs()` with 2 px underline and `Role::Tab`/`TabList`; `inset(ui, Tone, |ui|)` full-width with 3 px left tone bar; `form_row(ui, label, add)` with 120 px label column and `labelled_by`; `state_pill`; `badge`; `confirm_modal()` built on `egui::Modal` with the safe button focused; `undo_toast` support; `tip()` that shows tooltips on keyboard focus too.
- `ui_kit/icons.rs`: the painter icon set from 1.8.
- `ui_kit/a11y.rs`: helpers `heading(r, level)`, `group(ui, label)`, `live(r, assertive)`, `name(r, role, text)`; global focus ring painted last on a Tooltip layer, shown only when `kbd_nav` (set on Tab/arrow, cleared on pointer press).
- `gate.rs`: `job_active`, `machine_free`, `can_set_zero` (idle and no active job, or a tool-change pause), `can_jog`, `tc_ready`, `run_blocked(dry)`, `display_state(m) -> (label, Tone)`; each returns a reason string for disabled tooltips.
- `layout.rs`: `LayoutRects { top_bar, rail, status_bar, view, toolbar, program, program_pinned, machine, console, action_bar, toast_anchor, banner_anchor }` from `fn layout(full, narrow, console_open, panel_hidden, density)`; card helper that fixes width (min and max), clips and wraps the body in a vertical `ScrollArea`.
- Test helpers: `harness_sized(tab, status, w, h)`, `rect_of(h, label)`, `assert_no_overlap`.
- Propose enabling `egui_kittest` `snapshot` and `wgpu` features for P6 snapshots.

Acceptance:

- `tests/ui_kit.rs`: `tone_btn` text colour equals the token pair for every Tone in both themes; `segmented` reports `selected` through AccessKit (`get_by_label(..).is_selected()` or the node's toggled state); focus ring is drawn after a Tab key event and not after a click.
- `tests/ui_layout.rs`: for 1600×1000 and 800×900, `LayoutRects` rects do not intersect (except view, which the others float over), and `machine.min.x` is identical for every `Tab` and every Settings page.
- `gate.rs` unit tests: a table of (machine state, job state, pause reason) → expected `can_set_zero`, `machine_free`, `display_state` label.

Findings: visual-craft-VD-001, visual-craft-VD-004, visual-craft-VD-006, visual-craft-VD-011, visual-craft-VD-012, visual-craft-VD-023, visual-craft-VD-028, accessibility-A11Y-01, accessibility-A11Y-02, accessibility-A11Y-06, accessibility-A11Y-07, accessibility-A11Y-18, accessibility-A11Y-22, accessibility-A11Y-30, ux-flows-UX-010, ux-flows-UX-033, shop-floor-UX-014, shop-floor-UX-027.

### P3 – Window shell: top bar, safety cluster, state rail, alerts, layout

Status: applied. Open points: the top-bar Resume calls `job_resume` for every paused job – the tool-change branch (`toolchange_continue` when `tc_ready`) lands with P4; Shop floor key hints under the safety labels are drawn since the final visual review (VD-FIDELITY-03: `ui_kit::tone_btn_hint`, chord from `App::key_hint`, also the node's AccessKit keyboard shortcut); toasts fade in but leave at once (no exit fade); the connect card's Recent chips use the saved `last_target` plus this session's targets (the daemon keeps only one target); "Big progress" is saved as the `big_progress` key (a `Config` field since the PR #1 review fixes); the run row is pinned only in the stacked layout (the wide card is reworked in P5), via a minimal split of `run_controls` in `job.rs`; `ui_kit::state_pill` became a single AccessKit node and `ui_kit` gained `tone_btn_sized`, `a11y::heading_named`; the program card's pause panel and tool-change helper still have their own "Stop job" next to the top bar's until P5 (tests pick the card's one with `get_within`); Space on a focused approval button can also fire the `job_pause` shortcut until P4's focused-widget rule.

Files: `apps/xsender-ui/src/app.rs` (`ui`, `top_bar`, `status_bar`, `machine_card` shell, `view_buttons`, `approvals`, `toasts`, `daemon_banner`), `apps/xsender-ui/src/app/notices.rs`, `apps/xsender-ui/src/app/display.rs` (narrow split, tips), `apps/xsender-ui/src/app/console.rs` (narrow Console tab, pop-out), `apps/xsender-ui/src/viewport.rs` (file name note, viewport AccessKit name, ghost target), `apps/xsender-ui/src/main.rs` (title only if needed), new `apps/xsender-ui/tests/ui_shell.rs`, updates in `tests/ui_connection.rs`, `tests/ui_view.rs`.

Changes:

- Draw order = reading order: top bar, alert banner, approvals, program card, view toolbar, machine card, console, toasts, status bar; viewport first but named ("3D toolpath view…") and not a Tab stop.
- Top bar left: brand, connection pill (status dot + `target · firmware`, dropdown holding Disconnect; Disconnect during an active job opens `confirm_modal` "A job is running. Disconnecting stops sending G-code…" with Keep connected focused), rotary chip "Rotary on · Y port / A axis" in warn when enabled, "Agents may move" warn chip when motion approval is off (opens Settings › Safety), Home with `space::L` before the state group.
- Top bar right: state pill from `display_state` ("Running 62 %", "Paused · tool change T2", "Alarm 1 · Hard limit", "Idle"), filled tone, 15 pt; progress chip "62 % · 03:10 left" while running; safety cluster per 1.9 built left-to-right after a measured spacer so Tab order matches visual order; bell button with unread badge (red for unread errors, accent otherwise; `last_seen` tracked).
- Top bar Resume routes through `job_resume` when a job is paused (and the tool-change check from P4), `cycle_start` only for a bare controller hold.
- State rail under the top bar in the state colour; pulse only when reduce motion is off and state is Alarm.
- Status bar: captions in `dim`, values in `text`, agent policy as neutral text with shield icon (warn only for "move without asking"), modal string truncated with ellipsis.
- Alert banner (centre-top of view rect, `e3`, 2 px err stroke, AccessKit assertive): shows for Alarm (plain help, one correct primary action – Home for 11, "Unlock and jog away" for 1/2 which also selects the Precise jog preset, Unlock otherwise – plus Details), for connection lost while a job was active (Reconnect), and for the first relevant `tips()` line as a dismissible hint. Stays until resolved.
- Toasts: anchored to `toast_anchor` (top-right of view rect under the toolbar; bottom-centre above the action bar in narrow), stacked, 3 px left tone bar, "Error:/Done:/Info:" prefix plus glyph, live region (assertive for errors), close button named "Dismiss notification", fade in BASE / out FAST. Error toasts are never dropped in "off" mode – they go to the banner or Notifications.
- Error copy: `op_label(op)` and `humanize(err)` in `backend.rs` call sites used by toasts; raw text kept behind "Details" in Notifications.
- Notifications window anchored under the bell, constrained to screen.
- Approvals as `egui::Modal` with scrim: title "Agent wants to move the machine" (or the op's plain name), key-value block with target X/Y/Z in axis colours, from-position and distance, raw args in a collapsed "Details"; Deny (neutral outline, focused, left) and Allow (Ok, the safety-cluster size 112×40 / 128×52, right) `space::L` apart; Allow armed after 0.8 s and only while `machine_free`; "Deny all" (neutral: denying is the safe choice) when more than one; Enter = Deny, Shift+Enter = Allow inside the modal; AlertDialog role; ghost target and dashed path in the viewport through a new `Scene.preview` field.
- Narrow layout: program card run row pinned, rest scrolls; machine card scrolls; "Console" tab in the machine card (calls `console_body`) and a Console button in the view toolbar opening the pop-out; bottom action bar with the safety cluster.
- Collapsed machine panel becomes a 40 px icon rail with one-click tabs; hide control is a sidebar icon at the panel's top-right.
- Disconnected state: "Connect a machine" card in the machine panel (segmented Network/USB, host or port, Connect 36 px, last three targets as chips, Reconnect on start, simulator hint). Daemon missing: spinner, plain explanation, Copy command and Retry, same short message in the machine card.
- File drop: handle `dropped_files` (load) with a hover overlay while `hovered_files` is non-empty, refused with a reason while a job is active.
- Window title: `"{file} – {display state} – xsender"`.
- Viewport file-name note moves to the view toolbar's first item (truncated, dim).
- Distance mode ("Big progress"): view overlay with 64 pt percent, time left and Hold/Stop job at 56 px; toggle as an icon in the progress row, remembered in config.

Acceptance:

- `tests/ui_shell.rs`: at 800×900 with a running job, `rect_of("Stop job")`, `rect_of("Hold")` and `rect_of("Stop now")` exist and intersect no card; at 1600×1000 the same three exist in every `Tab`; in light theme the Home label colour is not white.
- With `job.state = Paused, pause_reason = ToolChange{tool: 2}` the state pill label is "Paused · tool change T2" and the rail colour is warn.
- Disconnect while Running opens the modal; clicking Keep connected records no `disconnect` call (`calls(&h, "disconnect").is_empty()`).
- Approval: Deny has focus on the first frame; clicking Allow before 0.8 s records nothing; Enter records the deny op.
- Alarm status shows the banner with "Home" for code 11; toast mode "off" still shows an error in the banner.
- Toast rect does not intersect the view toolbar rect at 1600×1000 and 1000×800.
- Dropping a file path records `file_load`.
- `ui_connection.rs` updated for the connection pill and the connect card.

Findings: ux-flows-UX-006, ux-flows-UX-008, ux-flows-UX-009, ux-flows-UX-015, ux-flows-UX-017, ux-flows-UX-018, ux-flows-UX-019, ux-flows-UX-020, ux-flows-UX-021, ux-flows-UX-030, ux-flows-UX-040, ux-flows-UX-041, ux-flows-UX-042, ux-flows-UX-043, ux-flows-UX-047, visual-craft-VD-003, visual-craft-VD-005, visual-craft-VD-007, visual-craft-VD-021, visual-craft-VD-026, visual-craft-VD-033, visual-craft-VD-034, visual-craft-VD-036, visual-craft-VD-040, visual-craft-VD-042, accessibility-A11Y-05, accessibility-A11Y-08, accessibility-A11Y-12, accessibility-A11Y-13, accessibility-A11Y-19, accessibility-A11Y-20, accessibility-A11Y-27, accessibility-A11Y-28, accessibility-A11Y-33, accessibility-A11Y-35, shop-floor-UX-005, shop-floor-UX-008, shop-floor-UX-009, shop-floor-UX-013, shop-floor-UX-015, shop-floor-UX-026, shop-floor-UX-030, shop-floor-UX-031, shop-floor-UX-034.

### P4 – Safety gating and keyboard safety

Status: applied. Open points: "Replace star.nc?" when loading over a program is not done (not in this package's task list); `set_position` only takes X, Y and Z, so zeroing or typing A offers no undo; an undo offer is dropped when a job starts rather than re-checked when Undo is clicked (the toast lives in `alerts.rs`); the tool-change Continue is closed until `toolchange_status` has answered ("Checking the tool-change steps…"); while typing, the platform's cut/copy/paste/select-all/undo chords stay with the text box even when a safety action is bound to them (Ctrl+X Stop now on Windows/Linux); Escape-bound actions are skipped while a menu, modal, notices window, editor or keyboard map is open, but not for the console pop-out; Tools › Outline, Calibrate, Info Sleep/Reboot and coolant are not gated yet; `app.rs` (fields, zero dialog call, end-of-frame focus), `shell.rs` (top bar and distance-mode Resume) and `tests/ui_control.rs` changed beyond the file list because the zero dialog, the shared resume branch and Zero all's confirm need them. The run row's bare "Stop" stays until P5.

Files: `apps/xsender-ui/src/app/keys.rs`, `apps/xsender-ui/src/app/control.rs` (gating only), `apps/xsender-ui/src/app/job.rs` (gating only), `apps/xsender-ui/src/app/toolchange.rs`, `apps/xsender-ui/src/app/spindle.rs`, `apps/xsender-ui/src/app/surfacing.rs`, `apps/xsender-ui/src/app/rotary.rs` (load buttons), `apps/xsender-ui/src/app/macros.rs` (Run gating), `apps/xsender-ui/src/app/console.rs` (Send gating), `apps/xsender-ui/src/app/probe.rs` (Probe gating), new `apps/xsender-ui/tests/ui_safety.rs`, updates in `tests/ui_keys.rs`, `tests/ui_job.rs`, `tests/ui_toolchange.rs`, `tests/ui_position.rs`.

Changes:

- Use `gate::can_set_zero` for Zero X/Y/Z, Zero all, DRO click-to-edit, `set_position`, and at the top of `zero_request()` (keyboard path). Use `machine_free` for Home (top bar and per-axis), Corners, Park, Go to, Probe…, macro Run, test fire, CW/CCW/Laser on, Spindle/Laser switch, work offset picker, Info "Keep motors powered". Stop spindle stays always enabled. Every disabled control gets a reason.
- Zero undo: before every zero or `set_position`, store the previous work position per axis; show "X zeroed (was −12.400) · Undo" for 8 s; Undo calls the existing `set_position` op with the old values; the DRO row flashes accent (instant highlight under reduce motion). "Zero all" always opens `confirm_modal`; with `confirm_zero` on, single-axis zero also uses the modal (centred, so it works from any tab), replacing the inline row.
- Tool change: `tc_ready()` shared by the wizard and the run row; during a tool-change pause the run-row Resume becomes "Continue job" calling `toolchange_continue`, enabled only when ready; the top-bar Resume and the `job_pause`/`hold_toggle` key paths follow the same branch.
- `hold_toggle`/resume key path: `job_resume` when the job is Paused, `cycle_start` when the controller is in Hold/Door without a paused job, else `feed_hold` – never both calls.
- Run gating: `dry_rev = None` in `track_job_end` so the check reruns; Run disabled when the check blocks, when a rotary file is loaded with rotary off, or a 4-axis file is loaded on Y-port rotary (reason shown; the rotary card's Close becomes "Run without rotary…" with a one-time confirm); "1 problem blocks" pluralised; blocking rows with direct fix buttons ("Home now", "Open Safety settings") and "See all (N)".
- Start at line > 1: Run label becomes "Run from line N" and opens `confirm_modal` listing what the UI knows (units (always mm), WCS, safe height, spindle state from the loaded program analysis where `xsender-gcode` exposes it).
- Program header (Open, Recent, Close, Reload, Watched) and Surfacing/Rotary "make and load" disabled while a job is active ("Stop the job before loading another program"); Edit opens read-only while busy; replacing a loaded program asks "Replace star.nc?" inline. The `file_unload` shortcut is refused with a toast while busy.
- Keyboard (no default bindings change):
  - Safety actions (`feed_hold`, `hold_toggle`, `soft_reset`, `job_stop`) run before the typing early-return when their chord has a modifier or is an F-key, run even before config loads (fallback to `xsender_core::config::default_shortcuts()` read-only), and ignore `shortcuts_toggle`.
  - Skip Escape-bound actions when a popup, modal, menu, combo, notices window or editor is open, or a widget has focus.
  - Skip bare Space/Enter shortcuts when a widget has focus; when a shortcut fires, `consume_key` so the focused widget does not also react.
  - Skip non-safety shortcuts while any modal is open.
- Console: Send disabled when disconnected ("Connect first"); while a job is active, show a warn line "Commands run between job lines" and require an inline "Send anyway" confirm for lines starting with G, M or $ (status queries `?`, `$G`, `$#` pass). The quick macro bar follows the same rule.
- Disabled-state hint above the jog pad: "Jogging is off while the machine is {state}".

Acceptance (`tests/ui_safety.rs` unless noted):

- With `machine("Run")` and job Running: "Zero X", "Zero all", "Home", "Go to…", "CW", the work offset combo and Probe… are disabled; Shift+Q (existing default) records no `zero` call.
- Tool-change pause, steps not done: "Continue job" disabled, Space and Ctrl+8 record neither `job_resume` nor `cycle_start`; after marking steps done, clicking it records `toolchange_continue`.
- Paused job + Ctrl+8 records exactly one `job_resume` and no `cycle_start`.
- Focus a button, press Space with job Paused: no `job_resume` (A11Y-03 case). Open the Work offset combo, press Escape: no `job_stop`.
- Focus the console field, press Ctrl+8 with job Running: `feed_hold` (or `hold_toggle` op) recorded.
- Zero X then Undo records `set_position` with the previous value; Zero all opens a modal and records nothing until confirmed.
- Dry run with one blocking item: Run disabled and its disabled tooltip equals the first blocking message; label reads "1 problem blocks the run".
- `ui_toolchange.rs`, `ui_keys.rs`, `ui_job.rs`, `ui_position.rs` updated and green.

Findings: ux-flows-UX-001, ux-flows-UX-002, ux-flows-UX-003, ux-flows-UX-004, ux-flows-UX-005, ux-flows-UX-012, ux-flows-UX-014, ux-flows-UX-016, ux-flows-UX-026, ux-flows-UX-038, ux-flows-UX-045, ux-flows-UX-048, accessibility-A11Y-03, accessibility-A11Y-04, accessibility-A11Y-21, accessibility-A11Y-32, shop-floor-UX-001, shop-floor-UX-002, shop-floor-UX-003, shop-floor-UX-004, shop-floor-UX-006, shop-floor-UX-012, shop-floor-UX-020, shop-floor-UX-021, shop-floor-UX-022, shop-floor-UX-023, shop-floor-UX-028, shop-floor-UX-029.

### P5 – Control and program card redesign

Status: applied. Open points: the plate corner is saved as `{"probe":{"corner":…}}` and kept by the daemon (`Config.probe.corner`, added in the PR review fixes); Big DRO and the overrides' Fine toggle are session-only; `program_pinned` is still not in `LayoutRects` (the run row is pinned inside the card instead); the keyboard probe now goes through `start_probe` and shows the result card with Undo (PR review fix); screenshots 01–04 and 10 were not retaken (they need the daemon and simulator from `scripts/ui-screenshots.sh`). At 1600×1000 the spindle and coolant panels and the lower program details (Test run, Outline) sit below the fold and scroll; the tests scroll to them with `tests/common` `reveal`. The jog panel moved into a new `src/app/jog.rs`; `app.rs` (fields, Go to preview in the view), `shell.rs` (top-bar pill reads "Jogging X+"), `prefs.rs` (Touch preset), `tests/ui_safety.rs`, `tests/ui_display.rs`, `tests/ui_rotary.rs` and `tests/common/mod.rs` changed beyond the file list because the moved controls and new names reach them.

Files: `apps/xsender-ui/src/app/control.rs`, `apps/xsender-ui/src/app/job.rs`, `apps/xsender-ui/src/app/toolchange.rs`, `apps/xsender-ui/src/app/probe.rs`, `apps/xsender-ui/src/app/macros.rs`, `apps/xsender-ui/src/app/spindle.rs`, `apps/xsender-ui/src/app/console.rs` (header), updates in `tests/ui_control.rs`, `tests/ui_jog.rs`, `tests/ui_position.rs`, `tests/ui_probe.rs`, `tests/ui_macros.rs`, `tests/ui_job.rs`, `tests/ui_spindle.rs`, `tests/ui_toolchange.rs`.

Changes:

- DRO: header row "Position" caption, `Work offset` label + combo (each option shows its stored offset "G55 X12.0 Y40.0"), units in mm only (the mm | in switch is removed, owner decision 2026-12-13). Grid columns: axis letter (19 pt semibold, axis colour) | work value (`ty::DRO`, right-aligned, leading zeros in `dim`) | machine value (12 pt mono under a "MACHINE" caption) | actions. 3 px state-rail edge on the DRO block. "Big DRO" toggle (`ty::DRO_LG`). Click-to-edit shows a pencil on hover, opens on double-click, requests focus once, cancels on lost focus, accepts comma decimals, keeps the editor open with an err border and "Type a number" on bad input, and commits only through Enter with a "Set X" button visible. AccessKit names "X work position 50.000 mm. Activate to type a new value", "X machine position …", (a units switch was planned and is removed).
- Coordinate vs motion: per-axis "Set 0" (accent outline, crosshair icon, 64×30 / Shop floor 72×40); "Go to 0" moves into the motion row ("Go to X0 / Y0 / Z0 / XY zero / Go to… / Park"), target icon, named "Go to work X zero". "Home axes" mode removed – per-axis Home lives in the axis letter's context menu and in a "Home: X Y Z All" row gated by `machine_free`.
- Go to: 70 px fields, all parsed, invalid fields get an err stroke and message, Go disabled until at least one valid value and no invalid ones, summary line "→ X 10.000 Y – Z 5.000 (work, mm, absolute)", "Relative to here" changes the summary arrow to "Δ", preview target sent to `Scene.preview`.
- Jog: step as a chip ladder 0.01 / 0.1 / 0.5 / 1 / 5 / 10 / 50 (steps ≥ 10 in warn), custom value through a click-to-type field with drag disabled (`speed(0.0)`), preset shows "Custom" when values diverge; feed the same. Every jog key is the same size, labels in `text`, a 2 px bottom bar in the axis colour, accessible names ("Jog X minus, Y plus"), tooltip "X+ 5.0 mm at 3000 mm/min". Centre key is "Stop jog" (danger outline, stop icon), enabled only while jogging. Continuous jog continues only while the pointer is down on that key, stops on window focus loss or pointer leave, paints the key warn and shows "Jogging X+" in the state pill. Touch preset in Settings › Jogging sets the user's hold delay to 600 ms (user value, not a default change).
- Overrides: Grid [label | value | controls]; value shows the drag value live in accent, warn when not 100 %; buttons −10 / 100 % / +10 at 40×28 (±1 kept on keyboard and in Comfortable only behind a "Fine" toggle); "100 %" separated with tooltip "Back to 100 %"; Rapid row uses the same segmented 25 / 50 / 100.
- Spindle: Stop spindle danger outline with `space::M` before it; $30/$31 shown read-only "0–1000 rpm · edit in Firmware" with a link to Settings › Firmware filtered to $30.
- Program card: header = "PROGRAM" caption + file name title + Open… primary + ⋯ menu (Edit, Reload, Recent, Close); facts grid with right-aligned numbers; empty state with "Open G-code file…", three recent files and the drop hint. Run row pinned: idle `[Run]`; running `[Pause] [Stop job]`; paused `[Resume] [Stop job]` (no disabled Pause). Pause reason becomes a button-less `inset` banner (warn), except reason-specific actions: rejected line shows the line in mono, "The next moves assume this line ran", Stop job primary and "Skip this line and continue" as a two-step secondary. Progress bar 10 px, pill radius, colour by job state, plain-word state labels. Outline speed gets a visible label and shows "Rapid" for 0. Start-at-line uses a click-to-type field. G-code list: gutter sized to digits, mono 12 for gutter and code, current line with 3 px accent bar and accent gutter number.
- Tool change: floating focused card (centre of view rect, `e3`, 420 wide) with "Tool change · T2 · line 4", progress dots, current step at 15 pt with one 40 px primary, "Redo previous step", a mini jog row (Z+/Z−/XY step), Stop job in danger; the program card keeps a one-line summary with "Show steps".
- Probe: 2×2 plate-corner diagram (selected corner accent, labelled), Probe… disabled with reason, circuit test result cleared when the confirm panel opens with a ✓ when passed and a warning on Start if not passed, result card "Zero set: X … Y … Z … · Undo" (P4 undo), static numbered step dots under reduce motion or after one loop with a "Play preview" button, 20 px caption strip so text never overlaps the path, `T.dim` instead of grey 140, AccessKit image summary; all DragValues `labelled_by` their labels.
- Macros: two-line rows (name strong + truncate with tooltip, description dim), Run as 28 px primary on the right with the G-code in its tooltip and disabled reason, ⋯ menu with Edit / Set key / Move up / Move down / Delete; shortcut shown as a chip.
- Console header: caret icon with expanded state, Save command as a bookmark icon button, input width from available space, Send as primary outline.

Acceptance:

- Labels updated in existing tests ("Stop" → "Stop jog", "Zero X" → "Set 0" with AccessKit name "Set X zero", "→0" → "Go to X0"); `ui_control.rs`, `ui_jog.rs`, `ui_position.rs` green.
- New tests: typing "1O" in the DRO editor keeps it open and records no `set_position`; "1,5" records 1.5. Go with X "5O" and Y "10" is disabled. Jog chip "10" sets XY step to 10. Override drag shows the dragged value. "Stop jog" disabled when Idle. Macro row actions reachable through the ⋯ menu (`get_by_label("Edit")` after opening it). Plate diagram click selects the corner and records it in config. Tool-change card visible with a ToolChange pause and its "Stop job" records `job_stop`.
- Screenshot check: 01, 02, 03, 04, 10 show no clipped text and no wrapped tab rows.

Findings: ux-flows-UX-007, ux-flows-UX-013, ux-flows-UX-022, ux-flows-UX-023, ux-flows-UX-024, ux-flows-UX-025, ux-flows-UX-027, ux-flows-UX-028, ux-flows-UX-029, ux-flows-UX-034, ux-flows-UX-035, ux-flows-UX-036, ux-flows-UX-037, visual-craft-VD-010, visual-craft-VD-016, visual-craft-VD-017, visual-craft-VD-018, visual-craft-VD-019, visual-craft-VD-020, visual-craft-VD-027, visual-craft-VD-031, visual-craft-VD-032, visual-craft-VD-037, accessibility-A11Y-09, accessibility-A11Y-10, accessibility-A11Y-11, accessibility-A11Y-23, accessibility-A11Y-24, accessibility-A11Y-29, accessibility-A11Y-31, accessibility-A11Y-34, shop-floor-UX-010, shop-floor-UX-011, shop-floor-UX-016, shop-floor-UX-017, shop-floor-UX-018, shop-floor-UX-019, shop-floor-UX-024, shop-floor-UX-025, shop-floor-UX-032, shop-floor-UX-033.

### P6 – Tools, settings and info pages, plus visual regression

Status: applied. Open points: snapshot tests are structural (role, name and rounded rect of every control, plus the rail colour, stored in `tests/snapshots/*.txt`; `UPDATE_SNAPSHOTS=1` rewrites them) because the `egui_kittest` `snapshot`/`wgpu` features are still not enabled; the page picker is a combo in the standard 344 px card and a side list only from 520 px of body width (the stacked layout), because a side list at 300 px left too little room for the form column; the global search covers every page except Keyboard and Firmware, which have their own finders and are linked from the results; the search field is disabled while firmware changes wait; the status bar lists protective rules that are off ("Off: travel check, jog limits"), agent approval keeps its own text; on a Y-port rotary the pad's Y keys send `a` (the daemon maps it to Y) with the A step, the separate A column and A DRO row are dropped, and keyboard jog shortcuts still send Y; screenshot 13 shows Shop floor through the window's `XSENDER_UI_DENSITY=shop_floor` override (the daemon still drops `ui_density`, P1 open point; when the variable is set the Density picker is disabled and says so); `layout.rs` (scroll fade in `card_body`), `ui_kit/mod.rs` (`segmented_fill`, `about`, `help`, `field_error`, `field_warning`), `viewport.rs` (`Scene.preview_segments`), `shell.rs` (status bar), `control.rs`/`jog.rs` (Y-port labels), `display.rs`, `toolchange.rs`, new `app/settings.rs` and the tests that opened the old "xsender" page changed beyond the file list.

Final visual review fixes (VD-FIDELITY-01 to 03): the tool-change card now sits centred in the view and never above the view toolbar or the banner, and the pop-ups stack under it when they share its columns (`tc_rect`; test `ui_shell::tool_change_card_sits_below_the_toolbar_and_toasts_clear_it`); the DRO work-value column is capped at 200 px and the row packs left, with the WORK and MACHINE captions on the value columns (test `ui_layout::narrow_dro_keeps_values_next_to_their_axis_letters`); Shop floor key hints are drawn under Hold/Resume, Stop job and Stop now (tests `ui_shell::shop_floor_shows_the_key_under_each_safety_label`, `ui_shell::shop_floor_key_hints_fit_in_the_narrow_action_bar`). Resolved in the PR #1 review fixes: `ui_density`, `vis_background`, `big_progress` and `reduce_motion` are `Config` fields, so a daemon-backed session keeps them; in the narrow layout the pop-ups stack up from the action bar and are not yet moved clear of a tool-change card.

Files: `apps/xsender-ui/src/app.rs` (`tab_tools`, `tab_settings`), `apps/xsender-ui/src/app/prefs.rs`, `apps/xsender-ui/src/app/surfacing.rs`, `apps/xsender-ui/src/app/rotary.rs`, `apps/xsender-ui/src/app/machine.rs`, `apps/xsender-ui/src/app/firmware.rs`, `apps/xsender-ui/src/app/info.rs`, `apps/xsender-ui/src/app/stats.rs`, `apps/xsender-ui/src/app/calibrate.rs`, `apps/xsender-ui/tests/ui_settings.rs`, `tests/ui_prefs.rs`, `tests/ui_tools.rs`, `tests/ui_rotary.rs`, `tests/ui_machine.rs`, `tests/ui_info.rs`, new `tests/ui_snapshots.rs`, `scripts/ui-screenshots.sh`, `docs/screenshots/*`.

Changes:

- Settings structure: Safety · Machine · General (display, connection) · Jogging · Spindle and coolant · Tool change · Jobs and files · Notifications · Keyboard · Firmware. Page picker is a vertical list when the panel is wider than 300 px, otherwise a combo. Search field at the top filters rows by label text across pages. Tool-change settings live in one place with a link from Tools › Tool change. "Keep motors powered when idle" moves to Settings › Machine with a link from Info.
- Safety page: dim description under each rule; turning a rule off asks inline ("Runs may crash into the frame. Turn off?"); rules that are off are listed in warn in the status bar.
- Tools sub-navigation with the `segmented` control at equal widths and short labels (Surface, Outline, Calibrate, Tool, Rotary) – never wraps.
- Every tool and settings page uses `form_row` in a Grid, sections in `inset` with titles, long help in collapsible "About …" headers, bottom fade when a scroll area can scroll further. Firmware values in a 2-column mono 12 Grid.
- Surfacing: minimums on every field (`0.01..`), inline warnings for rpm above $30 and stepdown above depth, unit suffixes in mm, stepover as a percentage everywhere, Preview draws the generated segments as a ghost layer in the viewport (`Scene.preview_segments`) instead of text.
- Rotary: second-level tabs Setup (mode, wiring, steps/°, max speed, "Unsaved" chip with Revert) · Zero (numbered 1-2-3: test turn, probe Z, find centre, "Zero Z from bed") · Make a job (surfacing, track holes); the Rotary page appears automatically when the profile has a rotary or the loaded file uses A, and the show/hide checkbox moves into Tools › Rotary. When Y-port rotary is active, the Y DRO row and jog keys read "A (Y port)" in degrees.
- Info: renamed "Machine info"; tips keep their full list here (the first relevant tip already surfaces in the P3 banner).
- Snapshot tests (after the proposed `egui_kittest` features): `control_dark`, `control_light`, `running_dark`, `paused_toolchange`, `narrow_running`, `settings_safety`, `shop_floor` at 1600×1000 and 800×900.
- `scripts/ui-screenshots.sh`: add shots 13-shop-floor, 14-alarm, 15-light-running, 16-narrow-running, 17-disconnected; set density and theme through `x config_set` before each.

Acceptance:

- Settings search "safe height" shows only matching rows; each old settings label is still found by `get_by_label` on its new page (`ui_settings.rs`, `ui_prefs.rs`).
- Surfacing with stepdown 0 shows the field error and disables Make; rpm above $30 shows the warning row (`ui_tools.rs`).
- Rotary Y-port active: Y row label reads "A (Y port)"; rotary edits show "Unsaved" until saved (`ui_rotary.rs`).
- Turning off "Block runs that leave the machine travel" needs the inline confirm (`ui_settings.rs`).
- `cargo test -p xsender-ui` green including `ui_snapshots.rs`; screenshot script produces 01–17 and they are reviewed against this plan.

Findings: ux-flows-UX-031, ux-flows-UX-032, ux-flows-UX-039, ux-flows-UX-044, visual-craft-VD-022, visual-craft-VD-035, visual-craft-VD-041.

---

## 3. Declined or deferred parts

No finding is dropped entirely. These parts are out of scope under the constraints and are deferred; the UI part of each finding is in the package listed above.

| Finding | Part not done | Reason | UI part in |
|---|---|---|---|
| ux-flows-UX-001, shop-floor-UX-001, shop-floor-UX-002, shop-floor-UX-003, shop-floor-UX-006 | Daemon guards in `service.rs` (`zero`, `set_position`, `wcs_select`, `job_resume`, `file_unload`, `disconnect`) | No changes to `crates/xsender-core`; recommended as a follow-up for other clients (CLI, agents) | P4 |
| shop-floor-UX-001, accessibility-A11Y-32 | Changing the `confirm_zero` default to true | Config defaults live in core; replaced by always-confirm for Zero all plus undo for every zero | P4 |
| ux-flows-UX-003, ux-flows-UX-005, accessibility-A11Y-04, accessibility-A11Y-21, shop-floor-UX-004, shop-floor-UX-012 | New default bindings (Escape, Space, Shift+Q/W/E/R, feed_hold default key, split hold/resume keys) | The parity plan owns default shortcuts; the UI guards (popup and focus checks, key consumption, safety keys while typing, single-branch resume) are built | P4 |
| shop-floor-UX-018 | Raising the default `jog_hold_ms` | Core default; a Touch preset sets the user value instead | P5 |
| ux-flows-UX-019 | A daemon-side readable `summary` | Core change; the UI formats the args | P3 |
| ux-flows-UX-045, shop-floor-UX-021 | Full modal-state replay of skipped lines | Only what `xsender-gcode` already exposes is shown; deeper analysis needs core work | P4 |
| visual-craft-VD-028 | Adding the `egui-phosphor` icon font | Avoids a new dependency and licence review; painter-drawn icons give the same consistency | P2 |
| visual-craft-VD-040 | Translucent card fills | Lowers text contrast over busy toolpaths; the state rail and instrument DRO carry the signature instead | P3, P5 |

The core work these parts leave open, plus later items from the PR #1 reviews, is tracked in [`docs/core-followups.md`](core-followups.md).

---

## Appendix – status of every finding

Applied means the package that lists the finding shipped it; a "partly declined" part was not done, for the reason given (core or default-key changes are out of scope). Package open points are in the package Status lines; core work still open is in [`docs/core-followups.md`](core-followups.md).

| Finding | Package | Status | Declined part and reason |
|---|---|---|---|
| accessibility-A11Y-01 | P2 | applied | – |
| accessibility-A11Y-02 | P2 | applied | – |
| accessibility-A11Y-03 | P4 | applied | – |
| accessibility-A11Y-04 | P4 | applied, partly declined | Partly declined: moving job_stop off Escape is a default-binding change. The UI skips Escape actions while a popup, modal or focus is open (P4). |
| accessibility-A11Y-05 | P3 | applied | – |
| accessibility-A11Y-06 | P2 | applied | – |
| accessibility-A11Y-07 | P2 | applied | – |
| accessibility-A11Y-08 | P3 | applied | – |
| accessibility-A11Y-09 | P5 | applied | – |
| accessibility-A11Y-10 | P5 | applied | – |
| accessibility-A11Y-11 | P5 | applied | – |
| accessibility-A11Y-12 | P3 | applied | – |
| accessibility-A11Y-13 | P3 | applied | – |
| accessibility-A11Y-14 | P1 | applied | – |
| accessibility-A11Y-15 | P1 | applied | – |
| accessibility-A11Y-16 | P1 | applied | – |
| accessibility-A11Y-17 | P1 | applied | – |
| accessibility-A11Y-18 | P2 | applied | – |
| accessibility-A11Y-19 | P3 | applied | – |
| accessibility-A11Y-20 | P3 | applied | – |
| accessibility-A11Y-21 | P4 | applied, partly declined | Partly declined: giving feed_hold a default key (F9) is a default-binding change. Safety keys working while typing and before config loads are in P4. |
| accessibility-A11Y-22 | P2 | applied | – |
| accessibility-A11Y-23 | P5 | applied | – |
| accessibility-A11Y-24 | P5 | applied | – |
| accessibility-A11Y-25 | P1 | applied | – |
| accessibility-A11Y-26 | P1 | applied | – |
| accessibility-A11Y-27 | P3 | applied | – |
| accessibility-A11Y-28 | P3 | applied | – |
| accessibility-A11Y-29 | P5 | applied | – |
| accessibility-A11Y-30 | P2 | applied | – |
| accessibility-A11Y-31 | P5 | applied | – |
| accessibility-A11Y-32 | P4 | applied, partly declined | Partly declined: changing the confirm_zero default lives in core config. P4 makes Zero all always confirm and adds undo to every zero. |
| accessibility-A11Y-33 | P3 | applied | – |
| accessibility-A11Y-34 | P5 | applied | – |
| accessibility-A11Y-35 | P3 | applied | – |
| shop-floor-UX-001 | P4 | applied, partly declined | Partly declined: the service.rs guard and the change to the confirm_zero default need core changes. Instead, P4 makes Zero all always confirm and adds undo to every zero. |
| shop-floor-UX-002 | P4 | applied, partly declined | Partly declined: the wcs_select daemon guard is core. The UI gating is in P4. |
| shop-floor-UX-003 | P4 | applied, partly declined | Partly declined: the job_resume daemon guard is core. The UI tool-change gating is in P4. |
| shop-floor-UX-004 | P4 | applied, partly declined | Partly declined: a new feed_hold default key is a default-binding change. The always-active safety list is in P4. |
| shop-floor-UX-005 | P3 | applied | – |
| shop-floor-UX-006 | P4 | applied, partly declined | Partly declined: the file_unload and disconnect daemon guards are core. The UI gating and disconnect confirm are in P3 and P4. |
| shop-floor-UX-007 | P1 | applied | – |
| shop-floor-UX-008 | P3 | applied | – |
| shop-floor-UX-009 | P3 | applied | – |
| shop-floor-UX-010 | P5 | applied | – |
| shop-floor-UX-011 | P5 | applied | – |
| shop-floor-UX-012 | P4 | applied, partly declined | Partly declined: splitting the hold/resume keys and moving job_stop are default-binding changes. Key consumption, focus guards and single-branch resume are in P4. |
| shop-floor-UX-013 | P3 | applied | – |
| shop-floor-UX-014 | P2 | applied | – |
| shop-floor-UX-015 | P3 | applied | – |
| shop-floor-UX-016 | P5 | applied | – |
| shop-floor-UX-017 | P5 | applied | – |
| shop-floor-UX-018 | P5 | applied, partly declined | Partly declined: raising the jog_hold_ms default is a core config default. The P5 Touch preset sets the user's own value, and continuous jog is made safer. |
| shop-floor-UX-019 | P5 | applied | – |
| shop-floor-UX-020 | P4 | applied | – |
| shop-floor-UX-021 | P4 | applied, partly declined | Partly declined: the same modal-state replay limit as UX-045. The start-line confirm and pre-flight chips are in P4. |
| shop-floor-UX-022 | P4 | applied | – |
| shop-floor-UX-023 | P4 | applied | – |
| shop-floor-UX-024 | P5 | applied | – |
| shop-floor-UX-025 | P5 | applied | – |
| shop-floor-UX-026 | P3 | applied | – |
| shop-floor-UX-027 | P2 | applied | – |
| shop-floor-UX-028 | P4 | applied | – |
| shop-floor-UX-029 | P4 | applied | – |
| shop-floor-UX-030 | P3 | applied | – |
| shop-floor-UX-031 | P3 | applied | – |
| shop-floor-UX-032 | P5 | applied | – |
| shop-floor-UX-033 | P5 | applied | – |
| shop-floor-UX-034 | P3 | applied | – |
| ux-flows-UX-001 | P4 | applied, partly declined | Partly declined: the daemon guards it asks for in crates/xsender-core service.rs (zero, set_position) are out of scope because core must not change. The UI gating and undo are in P4. |
| ux-flows-UX-002 | P4 | applied | – |
| ux-flows-UX-003 | P4 | applied, partly declined | Partly declined: rebinding the Escape and Space defaults belongs to the separate parity plan. The UI guards (skip when a popup, modal or focus is open; consume keys) are in P4. |
| ux-flows-UX-004 | P4 | applied | – |
| ux-flows-UX-005 | P4 | applied, partly declined | Partly declined: making the default zero shortcuts two-modifier changes default bindings (parity plan). Undo, row flash and the modal confirm are in P4. |
| ux-flows-UX-006 | P3 | applied | – |
| ux-flows-UX-007 | P5 | applied | – |
| ux-flows-UX-008 | P3 | applied | – |
| ux-flows-UX-009 | P3 | applied | – |
| ux-flows-UX-010 | P2 | applied | – |
| ux-flows-UX-011 | P1 | applied | – |
| ux-flows-UX-012 | P4 | applied | – |
| ux-flows-UX-013 | P5 | applied | – |
| ux-flows-UX-014 | P4 | applied | – |
| ux-flows-UX-015 | P3 | applied | – |
| ux-flows-UX-016 | P4 | applied | – |
| ux-flows-UX-017 | P3 | applied | – |
| ux-flows-UX-018 | P3 | applied | – |
| ux-flows-UX-019 | P3 | applied, partly declined | Partly declined: a daemon-sent readable summary is core. P3 formats the args into a readable summary in the UI. |
| ux-flows-UX-020 | P3 | applied | – |
| ux-flows-UX-021 | P3 | applied | – |
| ux-flows-UX-022 | P5 | applied | – |
| ux-flows-UX-023 | P5 | applied | – |
| ux-flows-UX-024 | P5 | applied | – |
| ux-flows-UX-025 | P5 | applied | – |
| ux-flows-UX-026 | P4 | applied | – |
| ux-flows-UX-027 | P5 | applied | – |
| ux-flows-UX-028 | P5 | applied | – |
| ux-flows-UX-029 | P5 | applied | – |
| ux-flows-UX-030 | P3 | applied | – |
| ux-flows-UX-031 | P6 | applied | – |
| ux-flows-UX-032 | P6 | applied | – |
| ux-flows-UX-033 | P2 | applied | – |
| ux-flows-UX-034 | P5 | applied | – |
| ux-flows-UX-035 | P5 | applied | – |
| ux-flows-UX-036 | P5 | applied | – |
| ux-flows-UX-037 | P5 | applied | – |
| ux-flows-UX-038 | P4 | applied | – |
| ux-flows-UX-039 | P6 | applied | – |
| ux-flows-UX-040 | P3 | applied | – |
| ux-flows-UX-041 | P3 | applied | – |
| ux-flows-UX-042 | P3 | applied | – |
| ux-flows-UX-043 | P3 | applied | – |
| ux-flows-UX-044 | P6 | applied | – |
| ux-flows-UX-045 | P4 | applied, partly declined | Partly declined: a full modal-state replay of skipped lines needs core or gcode work. P4 shows what the existing analysis exposes and asks for a confirm. |
| ux-flows-UX-046 | P1 | applied | – |
| ux-flows-UX-047 | P3 | applied | – |
| ux-flows-UX-048 | P4 | applied | – |
| visual-craft-VD-001 | P2 | applied | – |
| visual-craft-VD-002 | P1 | applied | – |
| visual-craft-VD-003 | P3 | applied | – |
| visual-craft-VD-004 | P2 | applied | – |
| visual-craft-VD-005 | P3 | applied | – |
| visual-craft-VD-006 | P2 | applied | – |
| visual-craft-VD-007 | P3 | applied | – |
| visual-craft-VD-008 | P1 | applied | – |
| visual-craft-VD-009 | P1 | applied | – |
| visual-craft-VD-010 | P5 | applied | – |
| visual-craft-VD-011 | P2 | applied | – |
| visual-craft-VD-012 | P2 | applied | – |
| visual-craft-VD-013 | P1 | applied | – |
| visual-craft-VD-014 | P1 | applied | – |
| visual-craft-VD-015 | P1 | applied | – |
| visual-craft-VD-016 | P5 | applied | – |
| visual-craft-VD-017 | P5 | applied | – |
| visual-craft-VD-018 | P5 | applied | – |
| visual-craft-VD-019 | P5 | applied | – |
| visual-craft-VD-020 | P5 | applied | – |
| visual-craft-VD-021 | P3 | applied | – |
| visual-craft-VD-022 | P6 | applied | – |
| visual-craft-VD-023 | P2 | applied | – |
| visual-craft-VD-024 | P1 | applied | – |
| visual-craft-VD-025 | P1 | applied | – |
| visual-craft-VD-026 | P3 | applied | – |
| visual-craft-VD-027 | P5 | applied | – |
| visual-craft-VD-028 | P2 | applied, partly declined | Partly declined: no egui-phosphor dependency (avoids a new dependency and a licence review). P2 adds a painter-drawn icon set instead. |
| visual-craft-VD-029 | P1 | applied | – |
| visual-craft-VD-030 | P1 | applied | – |
| visual-craft-VD-031 | P5 | applied | – |
| visual-craft-VD-032 | P5 | applied | – |
| visual-craft-VD-033 | P3 | applied | – |
| visual-craft-VD-034 | P3 | applied | – |
| visual-craft-VD-035 | P6 | applied | – |
| visual-craft-VD-036 | P3 | applied | – |
| visual-craft-VD-037 | P5 | applied | – |
| visual-craft-VD-038 | P1 | applied | – |
| visual-craft-VD-039 | P1 | applied | – |
| visual-craft-VD-040 | P3 | applied, partly declined | Partly declined: translucent card fills would lower text contrast over busy toolpaths. The state-rail signature and the instrument DRO are adopted in P3 and P5. |
| visual-craft-VD-041 | P6 | applied | – |
| visual-craft-VD-042 | P3 | applied | – |
