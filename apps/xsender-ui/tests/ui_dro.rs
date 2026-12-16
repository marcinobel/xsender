//! Control screen sizes, DRO and layout (UI plan 2026-12-16, wave 2 card
//! S8): the position read-out at the density's size, without leading zeros,
//! on one baseline and in IBM Plex Mono SemiBold (E1b, E1c); gloved Control
//! targets in Shop floor (E2b); quiet reason lines (E3d); short jog steps in
//! the text colour (E4b); the A axis colour (E8c); room for the jog pad and
//! the A keys (B2b, B2c); the stacked Shop floor program card (B2d); the tab
//! named "Machine" (D6b); and the inch hint that points to the banner (A7b).

mod common;
use common::*;
use egui::accesskit::Role;
use egui::epaint::{ClippedShape, Shape, TextShape};
use egui::{Color32, FontFamily, Rect};
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;
use serde_json::json;
use xsender_core::state::{AlarmInfo, JobState, MachineState, PauseReason};
use xsender_ui::app::{App, Tab};
use xsender_ui::theme::{self, layout, ty, T};

type H = Harness<'static, App>;

/// The keys of the X/Y grid and the Z column.
const JOG_KEYS: [&str; 11] = [
    "Jog X minus, Y plus", "Jog Y plus", "Jog X plus, Y plus",
    "Jog X minus", "Stop jog", "Jog X plus",
    "Jog X minus, Y minus", "Jog Y minus", "Jog X plus, Y minus",
    "Jog Z plus", "Jog Z minus",
];

/// A fresh window (scrolled to the top) at `w`×`hh` in `density`.
fn window(m: &MachineState, w: f32, hh: f32, density: &str) -> H {
    let mut h = harness_sized(Tab::Control, status(m), w, hh);
    patch_config(&mut h, json!({ "ui_density": density }));
    h.run_steps(4);
    h
}

fn running() -> MachineState {
    let mut m = machine("Run");
    m.job.state = JobState::Running;
    m.job.total_lines = 200;
    m.job.current_line = 124;
    m
}

fn alarm(code: u32) -> MachineState {
    let mut m = machine("Alarm");
    m.alarm = Some(AlarmInfo { code, title: "Soft limit".into(), help: String::new() });
    m
}

/// Idle, with these work and machine positions.
fn at(wpos: [f64; 3], mpos: [f64; 3]) -> MachineState {
    let mut m = machine("Idle");
    m.status.wpos = wpos;
    m.status.mpos = mpos;
    m.status.wco = std::array::from_fn(|i| mpos[i] - wpos[i]);
    m
}

/// A machine with a fourth (A) axis.
fn four_axes() -> MachineState {
    let mut m = machine("Idle");
    m.status.a = Some(0.0);
    m
}

/// Every text shape painted this frame, nested lists flattened.
fn text_shapes(shapes: &[ClippedShape]) -> Vec<TextShape> {
    fn walk(s: &Shape, out: &mut Vec<TextShape>) {
        match s {
            Shape::Text(t) => out.push(t.clone()),
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = vec![];
    for c in shapes {
        walk(&c.shape, &mut out);
    }
    out
}

/// Fills of the rectangles painted inside `area`.
fn fills_in(shapes: &[ClippedShape], area: Rect) -> Vec<Color32> {
    fn walk(s: &Shape, area: Rect, out: &mut Vec<Color32>) {
        match s {
            Shape::Rect(r) if area.contains_rect(r.rect) && r.rect.height() <= 3.0 => out.push(r.fill),
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, area, out)),
            _ => {}
        }
    }
    let mut out = vec![];
    for c in shapes {
        walk(&c.shape, area, &mut out);
    }
    out
}

fn screen_rect(t: &TextShape) -> Rect {
    t.galley.rect.translate(t.pos.to_vec2())
}

/// Text shapes whose centre is inside `area` and whose text, trimmed, is
/// `text` (or contains it, with `contains`).
fn texts_in(h: &H, area: Rect, text: &str, contains: bool) -> Vec<TextShape> {
    text_shapes(&h.output().shapes)
        .into_iter()
        .filter(|t| area.contains(screen_rect(t).center()))
        .filter(|t| if contains { t.galley.text().contains(text) } else { t.galley.text().trim() == text })
        .collect()
}

/// The screen y of a text shape's first baseline.
fn baseline(t: &TextShape) -> f32 {
    let row = &t.galley.rows[0];
    t.pos.y + row.pos.y + row.row.glyphs.first().map_or(0.0, |g| g.pos.y)
}

/// The rect of the node in the machine card whose name starts with
/// "`axis` `what`" (a button keeps its name as the label, a label as the
/// value; kittest's name queries read both).
fn named_in_card(h: &H, axis: &str, what: &str) -> Rect {
    let card = rect_of(h, "Machine panel");
    let want = format!("{axis} {what}");
    h.query_all_by_label_contains(&want)
        .filter(|n| n.accesskit_node().bounding_box().is_some())
        .map(|n| n.rect())
        .find(|r| card.contains_rect(*r))
        .unwrap_or_else(|| panic!("no `{want}` in the machine card"))
}

/// The work value of `axis` (its button or label).
fn work_value(h: &H, axis: &str) -> Rect {
    named_in_card(h, axis, "work position")
}

fn machine_value(h: &H, axis: &str) -> Rect {
    named_in_card(h, axis, "machine position")
}

// ------------------------------------------------------------- E1b, E1c

#[test]
fn dro_uses_density_size() {
    let m = at([12.5, -34.25, 7.0], [-100.0, -200.0, -10.0]);
    for density in ["comfortable", "shop_floor"] {
        let h = window(&m, 1600.0, 1000.0, density);
        let want = layout::current().dro;
        for (axis, digits) in [("X", "12.500"), ("Y", "34.250"), ("Z", "7.000")] {
            let shapes = texts_in(&h, work_value(&h, axis), digits, true);
            assert!(!shapes.is_empty(), "{density}: no {axis} digits {digits} painted in its work value");
            for t in shapes {
                for sec in &t.galley.job.sections {
                    assert_eq!(sec.format.font_id.size, want, "{density}: {axis} work value in {} pt, the density's DRO is {want}", sec.format.font_id.size);
                }
            }
        }
    }
}

#[test]
fn dro_has_no_leading_zeros() {
    let m = at([50.0, -5.0, 0.0], [-100.0, -200.0, -10.0]);
    let h = window(&m, 1600.0, 1000.0, "comfortable");
    for (axis, want) in [("X", "50.000"), ("Y", "−5.000"), ("Z", "0.000")] {
        let area = work_value(&h, axis);
        let shown: Vec<String> = text_shapes(&h.output().shapes).into_iter().filter(|t| area.contains(screen_rect(t).center())).map(|t| t.galley.text().trim().to_string()).collect();
        assert_eq!(shown, vec![want.to_string()], "{axis}: the work value reads {want}, no padding zeros (owner decision Q4)");
    }
}

#[test]
fn dro_row_baseline_aligned() {
    let m = at([12.5, -34.25, 7.0], [-100.0, -200.0, -10.0]);
    for (w, hh, density) in [(1600.0, 1000.0, "comfortable"), (800.0, 900.0, "comfortable"), (1600.0, 1000.0, "shop_floor")] {
        let h = window(&m, w, hh, density);
        let card = rect_of(&h, "Machine panel");
        for (axis, work, mach) in [("X", "12.500", "-100.000"), ("Y", "34.250", "-200.000"), ("Z", "7.000", "-10.000")] {
            let value = work_value(&h, axis);
            let digits = texts_in(&h, value, work, true);
            assert_eq!(digits.len(), 1, "{w}×{hh} {density}: one {axis} work value");
            let base = baseline(&digits[0]);
            // The letter: left of the value, on its row.
            let band = Rect::from_min_max(egui::pos2(card.min.x, value.min.y - 8.0), egui::pos2(value.min.x, value.max.y + 8.0));
            let letter = texts_in(&h, band, axis, false);
            assert_eq!(letter.len(), 1, "{w}×{hh} {density}: one {axis} letter beside its value");
            assert!((baseline(&letter[0]) - base).abs() <= 1.0, "{w}×{hh} {density}: {axis} letter baseline {} vs work value {base}", baseline(&letter[0]));
            // The machine value, where it sits on the same row (the desk).
            let mv = machine_value(&h, axis);
            if (mv.center().y - value.center().y).abs() < value.height() / 2.0 {
                let shown = texts_in(&h, mv.expand(1.0), mach, false);
                assert_eq!(shown.len(), 1, "{w}×{hh} {density}: one {axis} machine value");
                assert!((baseline(&shown[0]) - base).abs() <= 1.0, "{w}×{hh} {density}: {axis} machine value baseline {} vs work value {base}", baseline(&shown[0]));
            } else {
                assert_eq!(density, "shop_floor", "{w}×{hh}: the desk keeps the machine value on the row");
            }
        }
    }
}

#[test]
fn long_dro_value_steps_down_only_as_far_as_it_must() {
    // A big table: 123.456 has three whole digits and a sign.
    let m = at([-123.456, 345.678, -12.5], [-400.0, -50.0, -60.0]);
    for density in ["comfortable", "shop_floor"] {
        let h = window(&m, 1600.0, 1000.0, density);
        let full = layout::current().dro;
        for (axis, digits) in [("X", "123.456"), ("Y", "345.678")] {
            let area = work_value(&h, axis);
            let shapes = texts_in(&h, area, digits, true);
            assert_eq!(shapes.len(), 1, "{density}: the {axis} value is painted");
            let t = &shapes[0];
            let size = t.galley.job.sections[0].format.font_id.size;
            assert!(size >= 0.85 * full, "{density}: {axis} value at {size} pt, far under the DRO's {full}");
            assert!(screen_rect(t).width() <= area.width() + 0.5, "{density}: {axis} value {:?} wider than its column {area:?}", screen_rect(t));
        }
    }
}

#[test]
fn dro_digits_use_semibold_mono() {
    let m = at([12.5, -34.25, 7.0], [-100.0, -200.0, -10.0]);
    let h = window(&m, 1600.0, 1000.0, "comfortable");
    let family = ty::mono_semibold();
    for (axis, digits) in [("X", "12.500"), ("Y", "34.250"), ("Z", "7.000")] {
        for t in texts_in(&h, work_value(&h, axis), digits, true) {
            for sec in &t.galley.job.sections {
                assert_eq!(sec.format.font_id.family, family, "{axis} work digits in {:?}", sec.format.font_id.family);
            }
        }
    }
    // The family is IBM Plex Mono SemiBold, bundled with the window.
    let first = h.ctx.fonts(|f| f.definitions().families.get(&family).and_then(|l| l.first().cloned()));
    let first = first.expect("the semibold mono family is registered");
    let bytes = h.ctx.fonts(|f| f.definitions().font_data.get(&first).map(|d| (*d.font).as_ref().to_vec()));
    assert_eq!(bytes.as_deref(), Some(&include_bytes!("../assets/fonts/IBMPlexMono-SemiBold.ttf")[..]), "the family's first face is IBMPlexMono-SemiBold.ttf");
    // Machine values stay regular: the work position leads.
    let mv = machine_value(&h, "X");
    for t in texts_in(&h, mv.expand(1.0), "-100.000", false) {
        assert_eq!(t.galley.job.sections[0].format.font_id.family, FontFamily::Monospace, "the machine value stays in the regular mono face");
    }
}

// ------------------------------------------------------------------ E2b

#[test]
fn shop_floor_control_targets_are_gloved() {
    let h = window(&machine("Idle"), 1600.0, 1000.0, "shop_floor");
    let s = layout::of(theme::Density::ShopFloor);
    for k in JOG_KEYS {
        let r = rect_of(&h, k);
        assert!(r.width() >= s.jog_key.x - 0.5 && r.height() >= s.jog_key.y - 0.5, "{k} {r:?} under the gloved {:?}", s.jog_key);
    }
    for b in ["Feed −10 %", "Feed +10 %", "Spindle −10 %", "Spindle +10 %"] {
        let r = rect_of(&h, b);
        assert!(r.width() >= s.override_step.x - 0.5 && r.height() >= s.override_step.y - 0.5, "{b} {r:?} under the gloved {:?}", s.override_step);
    }
    assert!(s.jog_key.x >= 88.0 && s.jog_key.y >= 80.0 && s.override_step.x >= 72.0 && s.override_step.y >= 56.0, "the card's gloved sizes");
}

// ------------------------------------------------------------------ E3d

#[test]
fn control_reason_lines_use_off_line() {
    let mut unhomed = machine("Idle");
    unhomed.status.homed = false;
    let mut tool_change = machine("Idle");
    tool_change.job.state = JobState::Paused;
    tool_change.job.total_lines = 200;
    tool_change.job.pause_reason = Some(PauseReason::ToolChange { tool: 2, line: 9 });
    for (name, m) in [("Run", running()), ("Alarm 2", alarm(2)), ("Jog", machine("Jog")), ("tool change", tool_change), ("not homed", unhomed)] {
        let mut h = window(&m, 1600.0, 1000.0, "comfortable");
        if name == "not homed" {
            reveal(&mut h, "Go to…");
            h.get_by_label("Go to…").click();
            h.run_steps(3);
        }
        let card = rect_of(&h, "Machine panel");
        let lines: Vec<TextShape> = text_shapes(&h.output().shapes).into_iter().filter(|t| card.contains(screen_rect(t).center()) && t.galley.text().contains(" off: ")).collect();
        assert!(!lines.is_empty(), "{name}: a reason line shows");
        for t in lines {
            let sec = &t.galley.job.sections[0];
            let color = t.override_text_color.unwrap_or(sec.format.color);
            assert_eq!(color, T.dim, "{name}: `{}` is information, in the dim colour", t.galley.text());
            assert_eq!(sec.format.font_id.size, ty::SMALL, "{name}: `{}` in the small text of `off_line`", t.galley.text());
        }
    }
}

// ------------------------------------------------------------------ E4b

#[test]
fn short_jog_steps_use_text_colour() {
    // Normal preset: 5 mm is chosen; the other short steps rest.
    let h = window(&machine("Idle"), 1600.0, 1000.0, "comfortable");
    for ladder in ["XY", "Z"] {
        for step in ["0.1", "0.5", "1"] {
            let area = rect_of(&h, &format!("{ladder} step {step} mm"));
            let shown = texts_in(&h, area, step, false);
            assert!(!shown.is_empty(), "{ladder} {step}: no label painted");
            for t in shown {
                let color = t.override_text_color.unwrap_or(t.galley.job.sections[0].format.color);
                assert_eq!(color, T.text, "{ladder} {step}: a step at rest is in the text colour, not dim");
            }
        }
    }
}

// ------------------------------------------------------------------ E8c

#[test]
fn a_axis_uses_its_own_colour() {
    let a = theme::axis_color(3);
    assert_ne!(a, T.accent);
    // A fourth axis: its own DRO row and jog keys.
    let h = window(&four_axes(), 1600.0, 1000.0, "comfortable");
    let set0 = rect_of(&h, "Set 0 A");
    let band = Rect::from_min_max(egui::pos2(rect_of(&h, "Machine panel").min.x, set0.min.y - 4.0), egui::pos2(set0.min.x, set0.max.y + 4.0));
    let letter = texts_in(&h, band, "A", false);
    assert_eq!(letter.len(), 1, "one A letter on the A row");
    assert_eq!(letter[0].galley.job.sections[0].format.color, a, "the A letter in the A colour");
    for key in ["Jog A plus", "Jog A minus"] {
        assert_eq!(fills_in(&h.output().shapes, rect_of(&h, key)), vec![a], "{key}: its axis bar in the A colour");
    }
    // A rotary on the Y port: the Y row and keys are A.
    let mut h = window(&machine("Idle"), 1600.0, 1000.0, "comfortable");
    patch_config(&mut h, json!({ "rotary": { "enabled": true, "port": "y_port" } }));
    h.run_steps(3);
    let set0 = rect_of(&h, "Set 0 A (Y port)");
    let band = Rect::from_min_max(egui::pos2(rect_of(&h, "Machine panel").min.x, set0.min.y - 4.0), egui::pos2(set0.min.x, set0.max.y + 4.0));
    let letter = texts_in(&h, band, "A", false);
    assert_eq!(letter.len(), 1, "one A letter on the Y-port row");
    assert_eq!(letter[0].galley.job.sections[0].format.color, a, "the Y-port A letter in the A colour");
    assert_eq!(fills_in(&h.output().shapes, rect_of(&h, "Jog A (Y port) plus")), vec![a], "the Y-port A key's bar");
    assert_eq!(fills_in(&h.output().shapes, rect_of(&h, "Jog X plus, A (Y port) plus")), vec![T.axis[0], a], "a diagonal: X then A");
}

// ----------------------------------------------------------- B2b, B2c, B2d

#[test]
fn jog_pad_visible_at_800x900() {
    for (name, m) in [("Idle", machine("Idle")), ("Alarm 2", alarm(2))] {
        let h = window(&m, 800.0, 900.0, "comfortable");
        let card = rect_of(&h, "Machine panel");
        let screen = h.ctx.content_rect();
        for key in JOG_KEYS {
            let r = rect_of(&h, key);
            assert!(card.contains_rect(r) && screen.contains_rect(r), "{name}: {key} {r:?} is out of view (card {card:?})");
        }
    }
}

#[test]
fn a_axis_column_fits_shop_floor_card() {
    let keys: Vec<&str> = JOG_KEYS.iter().copied().chain(["Jog A plus", "Jog A minus"]).collect();
    for density in ["shop_floor", "comfortable"] {
        let h = window(&four_axes(), 1600.0, 1000.0, density);
        let card = rect_of(&h, "Machine panel");
        let pad = f32::from(layout::current().card_pad);
        let rects: Vec<(&str, Rect)> = keys.iter().map(|k| (*k, rect_of(&h, k))).collect();
        for (k, r) in &rects {
            assert!(r.min.x >= card.min.x + pad - 0.5 && r.max.x <= card.max.x - pad + 0.5, "{density}: {k} {r:?} is past the card's padding (card {card:?})");
        }
        assert_no_overlap(&rects);
    }
}

#[test]
fn narrow_shop_floor_current_line_in_view() {
    let mut m = running();
    m.job.total_lines = 4;
    m.job.current_line = 3;
    let mut h = window(&m, 800.0, 900.0, "shop_floor");
    h.state().be.shared.lock().unwrap().slots.insert("canned:file_text".into(), json!({ "text": "G21 G90\nG0 X1\nG1 X20 Y5 F300\nG0 Z5\n", "revision": 7 }));
    let mut st = status(&m);
    st["file"] = json!({ "name": "star.nc", "revision": 7, "info": { "total_lines": 4 } });
    set_status(&mut h, st);
    h.run_steps(6);
    let card = rect_of(&h, "Program panel");
    let pad = f32::from(layout::current().card_pad);
    let row = h.get_by_label("line 3: G1 X20 Y5 F300").rect();
    // Clear of the card's padding and of the fade that marks more below.
    let bottom = card.max.y - pad - xsender_ui::app::layout::FADE_H;
    assert!(row.min.y >= card.min.y && row.max.y <= bottom + 0.5, "the current line {row:?} is cut (visible down to {bottom}, card {card:?})");
}

// ------------------------------------------------------------------ D6b

#[test]
fn tab_named_machine_in_both_layouts() {
    assert_eq!((Tab::Info.label(), Tab::Info.short_label()), ("Machine", "Machine"));
    for (w, hh) in [(1600.0, 1000.0), (800.0, 900.0)] {
        let h = harness_sized(Tab::Info, status(&machine("Idle")), w, hh);
        let tab = h.get_by_role_and_label(Role::Tab, "Machine");
        assert_eq!(tab.accesskit_node().is_selected(), Some(true), "{w}×{hh}: the Machine tab is selected");
        for old in ["Info", "Machine info"] {
            assert!(h.query_by_role_and_label(Role::Tab, old).is_none(), "{w}×{hh}: no `{old}` tab");
        }
        let card = rect_of(&h, "Machine panel");
        assert_eq!(texts_in(&h, tab.rect().expand(1.0), "Machine", false).len(), 1, "{w}×{hh}: the tab reads Machine (card {card:?})");
    }
}

// ------------------------------------------------------------------ A7b

#[test]
fn inch_hint_points_to_banner() {
    let mut m = machine("Idle");
    m.settings.insert(13, "1".into());
    let h = window(&m, 1600.0, 1000.0, "comfortable");
    let card = rect_of(&h, "Machine panel");
    let hint: Vec<String> = h
        .query_all_by_label_contains("The machine reports in inches, so these positions are wrong")
        .filter(|n| card.contains_rect(n.rect()))
        .map(|n| n.accesskit_node().label().or(n.accesskit_node().value()).unwrap_or_default().to_string())
        .collect();
    assert_eq!(hint.len(), 1, "one inch hint in the machine card: {hint:?}");
    assert!(hint[0].contains("Send $13=0") && hint[0].contains("banner"), "the hint points to the banner's button: {:?}", hint[0]);
    assert!(!hint[0].contains("Type $13=0 in the console"), "no typing in the console: {:?}", hint[0]);
    // The button it names is there and on.
    let button = h.get_by_label("Send $13=0");
    let in_banner = h.query_all_by_label("Machine reports in inches").any(|n| n.rect().contains_rect(button.rect()));
    assert!(in_banner && !button.accesskit_node().is_disabled(), "the banner offers Send $13=0");
}
