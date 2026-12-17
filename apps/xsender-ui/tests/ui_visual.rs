//! Visual system (UI plan 2026-12-16, stream S7): the per-density DRO size,
//! the shop-floor sizes for gloves, quiet reason lines, disabled and
//! unselected looks, the one sub-navigation, the one dialog frame, choice
//! groups that never break inside, the one main button per card, the Run
//! tone of macros, softer shop-floor edges and the A axis colour.

mod common;
use common::*;
use egui::accesskit::Role;
use egui::epaint::{ClippedShape, Shape};
use egui::{Color32, Rect};
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;
use serde_json::{json, Value};
use xsender_core::state::MachineState;
use xsender_ui::app::Tab;
use xsender_ui::theme::{self, layout, solid, space, ty, Density, Tokens, Tone, DARK, LIGHT};
use xsender_ui::ui_kit;

/// A bare test window with the app's fonts and styles.
fn kit_ui<'a>(app: impl FnMut(&mut egui::Ui) + 'a) -> Harness<'a> {
    Harness::builder().with_context_setup(theme::apply).build_ui(app)
}

fn kit_state<'a, S>(app: impl FnMut(&mut egui::Ui, &mut S) + 'a, state: S) -> Harness<'a, S> {
    Harness::builder().with_context_setup(theme::apply).build_ui_state(app, state)
}

/// Every shape painted this frame, with nested lists flattened.
fn flat(shapes: &[ClippedShape]) -> Vec<Shape> {
    fn walk(s: &Shape, out: &mut Vec<Shape>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            s => out.push(s.clone()),
        }
    }
    let mut out = vec![];
    for c in shapes {
        walk(&c.shape, &mut out);
    }
    out
}

/// (colour, font family, screen rect) of every text shape whose text is `text`.
fn texts(shapes: &[ClippedShape], text: &str) -> Vec<(Color32, egui::FontFamily, Rect)> {
    flat(shapes)
        .into_iter()
        .filter_map(|s| match s {
            Shape::Text(t) if t.galley.text() == text => {
                let rect = t.galley.rect.translate(t.pos.to_vec2());
                Some(t.galley.job.sections.iter().map(|sec| (t.override_text_color.unwrap_or(sec.format.color), sec.format.font_id.family.clone(), rect)).collect::<Vec<_>>())
            }
            _ => None,
        })
        .flatten()
        .collect()
}

/// Fills of the rectangles painted exactly over `r` (a button's frame).
fn fills_at(shapes: &[ClippedShape], r: Rect) -> Vec<Color32> {
    flat(shapes)
        .into_iter()
        .filter_map(|s| match s {
            Shape::Rect(rs) if (rs.rect.min - r.min).length() < 1.0 && (rs.rect.max - r.max).length() < 1.0 => Some(rs.fill),
            _ => None,
        })
        .collect()
}

/// WCAG 2.x relative luminance and contrast ratio.
fn luminance(c: Color32) -> f64 {
    let lin = |v: u8| {
        let s = v as f64 / 255.0;
        if s <= 0.03928 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

fn contrast(a: Color32, b: Color32) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

// ---------------------------------------------------------------- E1a, E2

#[test]
fn shop_floor_dro_is_at_least_double() {
    let (c, s) = (layout::of(Density::Comfortable), layout::of(Density::ShopFloor));
    // Plan E1a: comfortable 28, shop floor 56 – readable at 1–2 m.
    assert_eq!(c.dro, ty::DRO, "the desk DRO keeps the type scale's size");
    assert_eq!((c.dro, s.dro), (28.0, 56.0));
    assert!(s.dro >= 2.0 * c.dro, "shop floor DRO {} is not double the desk {}", s.dro, c.dro);
}

/// Points at 100 % UI size on a 96 ppi reference screen.
const MM_PER_POINT: f32 = 25.4 / 96.0;
/// The gloved finger: 19 mm (audit E2, touch-target research).
const GLOVE_MM: f32 = 19.0;

/// Plan E2 and, for the Control screen sizes, E2b (wave 2, S8): the
/// safety buttons, the jog keys, the motion buttons, the step gap and the
/// override steps at the gloved sizes the card sets. The jog step width of
/// 72 waits for an owner decision: with it each step ladder takes two rows
/// and the jog pad leaves the machine card while a job runs (`ui_layout.rs`
/// `running_job_keeps_the_overrides_in_view_and_shop_floor_the_jog_pad`).
#[test]
fn shop_floor_safety_buttons_at_least_19mm_at_100_percent() {
    let s = layout::of(Density::ShopFloor);
    // The gloved minimum the plan's card E2 sets, in points.
    assert!(s.safety_btn.x >= 160.0 && s.safety_btn.y >= 72.0, "safety button {:?} under 160×72", s.safety_btn);
    assert!(s.jog_key.x >= 88.0 && s.jog_key.y >= 80.0, "jog key {:?} under 88×80", s.jog_key);
    assert!(s.motion_h >= 72.0, "motion height {} under 72", s.motion_h);
    assert!(s.override_step.x >= 72.0 && s.override_step.y >= 56.0, "override step {:?} under 72×56", s.override_step);
    assert!(s.step_gap >= 12.0, "gap between jog steps {} under 12", s.step_gap);
    // Plan E2b: "Set 0 follows the motion floor (72)" (test reviewer, wave 4:
    // no test checked it any more).
    assert!(s.set0.y >= 72.0, "Set 0 {:?} under 72 high", s.set0);
    // Hold, Stop job and Stop now, the jog keys and the motion buttons are
    // 19 mm both ways.
    for (what, side) in [("safety button", s.safety_btn.min_elem()), ("jog key", s.jog_key.min_elem()), ("motion button", s.motion_h)] {
        assert!(side * MM_PER_POINT >= GLOVE_MM - 0.5, "{what}: {side} pt is {:.1} mm, needs {GLOVE_MM} mm", side * MM_PER_POINT);
    }
    // Comfortable keeps its desk size.
    assert_eq!(layout::of(Density::Comfortable).safety_btn, egui::vec2(112.0, 40.0));
}

#[test]
fn shop_floor_bars_hold_the_safety_buttons() {
    for d in Density::ALL {
        let m = layout::of(d);
        assert!(m.bar_h >= m.safety_btn.y + 2.0 * space::XS, "{d:?}: top bar {} cannot hold a {} safety button", m.bar_h, m.safety_btn.y);
        assert!(m.action_bar_h >= m.safety_btn.y + 2.0 * space::XS, "{d:?}: action bar {} cannot hold a {} safety button", m.action_bar_h, m.safety_btn.y);
    }
}

#[test]
fn shop_floor_jog_pad_fits_the_machine_card() {
    // Three X/Y keys with the 12 px gap around Stop jog, then the Z column
    // after another 12 px (`jog.rs` `jog_pad`), inside the card's padding.
    for d in Density::ALL {
        let m = layout::of(d);
        let pad = 3.0 * m.jog_key.x + 2.0 * space::M + space::M + m.jog_key.x;
        let room = m.right_w - 2.0 * f32::from(m.card_pad);
        assert!(pad <= room, "{d:?}: jog pad {pad} wider than the machine card's {room}");
    }
}

// ------------------------------------------------------------------ E3c

#[test]
fn off_line_is_not_warn_coloured() {
    for light in [false, true] {
        let mut h = kit_ui(move |ui| {
            theme::set_light(ui.ctx(), light);
            ui_kit::off_line(ui, "Jogging is off", "Wait until the machine stops moving");
        });
        h.run();
        let line = "Jogging is off: wait until the machine stops moving";
        let got = texts(&h.output().shapes, line);
        assert!(!got.is_empty(), "light={light}: the reason line is not painted");
        for (c, _, _) in &got {
            assert_eq!(*c, theme::T.dim, "light={light}: reason line colour");
            assert_ne!(*c, theme::T.warn);
        }
        // The info icon: a ring in the dim colour, left of the text and on
        // its first line.
        let text = got[0].2;
        let ring = flat(&h.output().shapes).into_iter().any(|s| match s {
            Shape::Circle(c) => c.stroke.color == theme::T.dim && c.center.x < text.min.x && c.center.y > text.min.y && c.center.y < text.min.y + ty::SMALL * 1.5,
            _ => false,
        });
        assert!(ring, "light={light}: no dim info icon before the reason line");
        // Still read out, by the same words.
        h.get_by_label(line);
    }
}

#[test]
fn off_line_still_wraps_in_a_narrow_column() {
    let mut h = kit_ui(|ui| {
        ui.set_max_width(200.0);
        ui_kit::off_line(ui, "Jogging is off", "Wait until the machine stops moving and the job has ended");
    });
    h.run();
    let r = h.get_by_label("Jogging is off: wait until the machine stops moving and the job has ended").rect();
    assert!(r.max.x <= 200.0 + 8.0 + 0.5, "reason line {r:?} runs past the 200 px column");
    assert!(r.height() > ty::SMALL * 1.5, "reason line {r:?} did not wrap");
}

// ------------------------------------------------------------------- E4

#[test]
fn disabled_tone_button_not_bold() {
    let semibold = ty::semibold();
    for (enabled, want_bold) in [(true, true), (false, false)] {
        let mut h = kit_ui(move |ui| {
            ui_kit::tone_btn_lg(ui, "Run", Tone::Ok, enabled);
            ui_kit::tone_btn_sized(ui, "Allow", Tone::Ok, enabled, egui::vec2(112.0, 40.0));
            ui_kit::tone_btn_hint(ui, "Hold", Some("Space"), Tone::Warn, enabled, egui::vec2(160.0, 72.0));
        });
        h.run();
        for label in ["Run", "Allow", "Hold"] {
            let got = texts(&h.output().shapes, label);
            assert!(!got.is_empty(), "{label} not painted");
            for (_, family, _) in got {
                assert_eq!(family == semibold, want_bold, "{label} enabled={enabled}: family {family:?}");
            }
        }
    }
}

#[test]
fn unselected_choice_uses_text_colour() {
    for light in [false, true] {
        let mut h = kit_state(
            move |ui, v: &mut &'static str| {
                theme::set_light(ui.ctx(), light);
                ui_kit::choice(ui, false, "Info");
                ui_kit::choice(ui, true, "Errors");
                ui_kit::choice_btn(ui, false, "Off", false, egui::vec2(0.0, 24.0));
                ui_kit::segmented(ui, v, &[("mm", "mm"), ("in", "in")]);
                ui_kit::segmented_fill(ui, v, &[("mm", "Metric"), ("in", "Imperial")]);
            },
            "mm",
        );
        // Away from every control, so no hover look.
        h.hover_at(egui::pos2(-10.0, -10.0));
        h.run();
        let shapes = &h.output().shapes;
        for label in ["Info", "Errors", "in", "Imperial"] {
            let got = texts(shapes, label);
            assert!(!got.is_empty(), "{label} not painted");
            assert!(got.iter().all(|(c, _, _)| *c == theme::T.text), "light={light}: {label} is {:?}, not the text colour", got[0].0);
        }
        // A choice that is off keeps the dim disabled look.
        assert!(texts(shapes, "Off").iter().all(|(c, _, _)| *c == theme::T.dim), "light={light}: a disabled choice stays dim");
    }
}

// ------------------------------------------------------------------ E5a

#[test]
fn subnav_component_draws_selected_state() {
    let pages = [("surfacing", "Surfacing"), ("calibrate", "Calibrate"), ("rotary", "Rotary")];
    let mut h = kit_state(
        move |ui, page: &mut &'static str| {
            let items: Vec<(&'static str, &str)> = pages.to_vec();
            if let Some(p) = ui_kit::subnav(ui, "Tools pages", page, &items) {
                *page = p;
            }
        },
        "calibrate",
    );
    h.run();
    h.get_by_role_and_label(Role::TabList, "Tools pages");
    let selected = |h: &Harness<'_, &'static str>, l: &str| h.get_by_role_and_label(Role::Tab, l).accesskit_node().is_selected();
    assert_eq!(selected(&h, "Calibrate"), Some(true));
    assert_eq!(selected(&h, "Surfacing"), Some(false));
    assert_eq!(selected(&h, "Rotary"), Some(false));
    // Drawn selected: the soft accent fill under it and a semibold label;
    // the others plain, in the text colour.
    let cal = h.get_by_role_and_label(Role::Tab, "Calibrate").rect();
    let shapes = &h.output().shapes;
    assert!(fills_at(shapes, cal).contains(&theme::T.accent_soft), "no selected fill under Calibrate");
    assert!(texts(shapes, "Calibrate").iter().all(|(_, f, _)| *f == ty::semibold()), "selected label not semibold");
    assert!(texts(shapes, "Rotary").iter().all(|(c, f, _)| *f != ty::semibold() && *c == theme::T.text), "unselected label");
    // One row, equal segments.
    let rects: Vec<Rect> = ["Surfacing", "Calibrate", "Rotary"].iter().map(|l| h.get_by_role_and_label(Role::Tab, l).rect()).collect();
    assert!(rects.windows(2).all(|p| (p[0].center().y - p[1].center().y).abs() < 0.5), "segments on one row: {rects:?}");
    assert!(rects.windows(2).all(|p| (p[0].width() - p[1].width()).abs() < 1.0), "segments of equal width: {rects:?}");
    // A click switches; clicking the current one changes nothing.
    h.get_by_role_and_label(Role::Tab, "Rotary").click();
    h.run();
    assert_eq!(*h.state(), "rotary");
    assert_eq!(selected(&h, "Rotary"), Some(true));
    assert_eq!(selected(&h, "Calibrate"), Some(false));
}

#[test]
fn dialog_frame_has_title_left_and_close() {
    let mut h = Harness::builder().with_size(egui::vec2(900.0, 700.0)).with_context_setup(theme::apply).build_ui_state(
        |ui, open: &mut bool| {
            ui_kit::dialog(ui.ctx(), "Edit program", open, |w| w.default_size(egui::vec2(500.0, 300.0)).default_pos(egui::pos2(100.0, 100.0)), |ui| {
                ui.label("G0 X10");
            });
        },
        true,
    );
    h.run();
    let win = h.get_by_role_and_label(Role::Window, "Edit program").rect();
    let title = h.get_by_role_and_label(Role::Heading, "Edit program").rect();
    let close = h.get_by_role_and_label(Role::Button, "Close Edit program").rect();
    let body = h.get_by_label("G0 X10").rect();
    let edge = space::L + 1.0 + 0.5;
    assert!(title.min.x - win.min.x <= edge, "title {title:?} not at the left of {win:?}");
    assert!(win.max.x - close.max.x <= edge, "close {close:?} not at the right of {win:?}");
    assert!((title.center().y - close.center().y).abs() <= 1.0, "title {title:?} and close {close:?} not on one row");
    assert!(close.min.x > title.max.x, "close sits after the title");
    assert!(body.min.y >= title.max.y, "the body {body:?} is under the title {title:?}");
    // The shared frame: the dialog radius and the panel fill.
    assert_eq!(ui_kit::dialog_frame().fill, theme::T.panel);
    assert_eq!(ui_kit::dialog_frame().corner_radius, egui::CornerRadius::same(theme::radius::LG));
    h.get_by_role_and_label(Role::Button, "Close Edit program").click();
    h.run();
    assert!(!*h.state(), "Close closes");
    h.run();
    assert!(h.query_by_role_and_label(Role::Window, "Edit program").is_none(), "the window is gone");
}

/// Option rects of a `segmented` group after `prefix` in a 300 px wrapping
/// row, with the prefix label's rect.
fn group_after(prefix: &'static str) -> (Rect, Vec<Rect>) {
    let mut h = kit_state(
        move |ui, v: &mut &'static str| {
            ui.set_max_width(300.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(prefix);
                ui_kit::segmented(ui, v, &[("metric", "Metric"), ("imperial", "Imperial"), ("both", "Both")]);
            });
        },
        "metric",
    );
    h.run();
    h.run();
    let label = h.get_by_label(prefix).rect();
    let opts = ["Metric", "Imperial", "Both"].iter().map(|l| h.get_by_label(l).rect()).collect();
    (label, opts)
}

#[test]
fn choice_group_keeps_one_line_or_breaks_before() {
    // Room after a short label: the group stays on the label's line.
    let (label, opts) = group_after("Units");
    assert!(opts.windows(2).all(|p| (p[0].center().y - p[1].center().y).abs() < 0.5), "group broke inside: {opts:?}");
    assert!(opts[0].min.x > label.max.x && opts[0].center().y > label.min.y && opts[0].center().y < label.max.y + space::S, "group {opts:?} left the label's line {label:?}");
    // No room after a long label: the whole group starts the next line,
    // inside the 300 px row.
    let (label, opts) = group_after("Units shown in every field of this page");
    assert!(opts.windows(2).all(|p| (p[0].center().y - p[1].center().y).abs() < 0.5), "group broke inside: {opts:?}");
    assert!(opts[0].min.y >= label.max.y, "group {opts:?} did not move under the label {label:?}");
    assert!(opts[0].min.x < label.min.x + space::M, "group {opts:?} does not start the line");
    assert!(opts[2].max.x <= label.min.x + 300.0 + 0.5, "group {opts:?} runs past the row");
}

// ------------------------------------------------------------------ E6b

#[test]
fn main_button_is_one_per_card() {
    let mut h = kit_ui(|ui| {
        ui_kit::main_btn(ui, "program", "Open…", true);
        ui_kit::main_btn(ui, "program", "Load sample", true);
        ui_kit::main_btn(ui, "probe", "Probe…", true);
    });
    h.run();
    h.run();
    let fill = |h: &Harness<'_>, l: &str| fills_at(&h.output().shapes, h.get_by_label(l).rect());
    assert!(fill(&h, "Open…").contains(&solid(Tone::Primary).0), "the card's first main button is Primary: {:?}", fill(&h, "Open…"));
    assert!(fill(&h, "Load sample").contains(&solid(Tone::Neutral).0), "a second main button in the card is Neutral: {:?}", fill(&h, "Load sample"));
    assert!(!fill(&h, "Load sample").contains(&solid(Tone::Primary).0));
    assert!(fill(&h, "Probe…").contains(&solid(Tone::Primary).0), "another card has its own main button");
}

fn with_file(m: &MachineState) -> Value {
    let mut s = status(m);
    s["file"] = json!({ "name": "part.nc", "path": "/tmp/part.nc", "lines": 120, "bounds": { "min": [0.0, 0.0, -3.0], "max": [50.0, 40.0, 5.0] }, "est_seconds": 300.0, "tools": [], "has_m6": false });
    s
}

#[test]
fn macro_run_tone_matches_program_run() {
    let mut h = harness(Tab::Macros, with_file(&machine("Idle")));
    {
        let mut s = h.state().be.shared.lock().unwrap();
        let list = json!([{ "name": "Park", "description": "", "gcode": "G53 G0 Z-1" }]);
        s.slots.insert("macros".into(), list.clone());
        s.slots.insert("canned:macro_list".into(), list);
    }
    h.run_steps(3);
    let shapes = h.output().shapes.clone();
    let macro_run = fills_at(&shapes, rect_of(&h, "Run Park"));
    let program_run = fills_at(&shapes, get_within(&h, "Program panel", "Run").rect());
    assert!(program_run.contains(&solid(Tone::Ok).0), "the program Run is the Ok tone: {program_run:?}");
    assert!(macro_run.contains(&solid(Tone::Ok).0), "macro Run {macro_run:?} is not the program Run's tone");
    assert!(!macro_run.contains(&solid(Tone::Primary).0), "macro Run still accent: {macro_run:?}");
}

// ------------------------------------------------------------- wave 4 F3

/// Plan 8a: emphasis uses the semibold face; a badge's text had
/// `.color(..).strong()`, which changes nothing once a colour is set.
#[test]
fn badge_text_is_semibold() {
    let mut h = kit_ui(|ui| {
        ui_kit::badge(ui, "changed", theme::T.warn);
    });
    h.run();
    let runs = texts(&h.output().shapes, "changed");
    assert!(!runs.is_empty() && runs.iter().all(|(_, f, _)| *f == ty::semibold()), "{runs:?}");
}

/// Callers that lay out around a badge (the status bar's spindle badge)
/// ask the kit for its width instead of measuring it again their own way.
#[test]
fn badge_width_is_the_drawn_width() {
    let mut h = kit_state(
        |ui, w: &mut f32| {
            ui.horizontal(|ui| {
                *w = ui_kit::badge_width(ui, "Spindle 12000 rpm");
                ui_kit::badge(ui, "Spindle 12000 rpm", theme::T.ok);
            });
        },
        0.0_f32,
    );
    h.run();
    let want = h.get_by_label("Spindle 12000 rpm").rect().width();
    assert!((h.state() - want).abs() < 0.5, "badge_width {} but the badge is {want} wide", h.state());
}

// ------------------------------------------------------------------- E7

#[test]
fn shop_floor_neutral_border_softer_than_safety() {
    for (name, t, shop) in [("dark", &DARK, &theme::DARK_SHOP_FLOOR), ("light", &LIGHT, &theme::LIGHT_SHOP_FLOOR)] {
        let edge = shop.control_border;
        // Stop now at rest is a red outline on the top bar: the strongest
        // edge at rest, so it leads.
        let stop = contrast(shop.err, shop.bar);
        for (bg_name, bg) in [("bar", shop.bar), ("panel", shop.panel), ("field", shop.field)] {
            let r = contrast(edge, bg);
            assert!(r >= 3.0, "{name}: shop floor control edge on {bg_name} is {r:.2}:1, needs 3:1");
            assert!(r < stop, "{name}: shop floor control edge on {bg_name} ({r:.2}:1) is not softer than the Stop now outline ({stop:.2}:1)");
        }
        // Softer than the old high-contrast edge (the text colour).
        assert!(contrast(edge, shop.panel) < contrast(t.text, t.panel), "{name}: edge is as loud as text");
    }
}

// ------------------------------------------------------------------ E8b

#[test]
fn a_axis_colour_differs_from_z() {
    for (name, t, light) in [("dark", &DARK, false), ("light", &LIGHT, true)] {
        let a = t.axis_a;
        for (other, c) in [("X", t.axis[0]), ("Y", t.axis[1]), ("Z", t.axis[2]), ("accent", t.accent)] {
            assert_ne!(a, c, "{name}: A has the colour of {other}");
        }
        let mut surfaces: Vec<(&str, Color32)> = vec![("field", t.field), ("panel", t.panel)];
        if !light {
            surfaces.push(("header", t.header));
        }
        for (bg_name, bg) in surfaces {
            let r = contrast(a, bg);
            assert!(r >= 4.5, "{name}: A on {bg_name} is {r:.2}:1, needs 4.5:1");
        }
    }
}

#[test]
fn axis_colour_lookup_covers_four_axes() {
    let mut h = kit_ui(|_| {});
    for light in [false, true] {
        theme::set_light(&h.ctx, light);
        h.run();
        let t: &Tokens = if light { &LIGHT } else { &DARK };
        assert_eq!([0, 1, 2, 3].map(theme::axis_color), [t.axis[0], t.axis[1], t.axis[2], t.axis_a], "light={light}");
    }
}

// ------------------------------------------------------------------- F8

fn macros_tab() -> Harness<'static, xsender_ui::app::App> {
    let mut h = harness(Tab::Macros, status(&machine("Idle")));
    {
        let mut s = h.state().be.shared.lock().unwrap();
        let list = json!([
            { "name": "Park", "description": "Lift and go to the back", "gcode": "G53 G0 Z-1" },
            { "name": "Probe Z", "description": "", "gcode": "G38.2 Z-20 F100" }
        ]);
        s.slots.insert("macros".into(), list.clone());
        s.slots.insert("canned:macro_list".into(), list);
    }
    h.run_steps(3);
    h
}

/// The macro panel's copy of `label` (the console may show the same words).
fn in_panel(h: &Harness<'static, xsender_ui::app::App>, label: &str) -> Option<Rect> {
    let panel = rect_of(h, "Machine panel");
    h.query_all_by_label(label).map(|n| n.rect()).find(|r| panel.contains_rect(*r))
}

#[test]
fn edited_macro_row_marked() {
    let mut h = macros_tab();
    assert!(in_panel(&h, "Editing").is_none(), "no mark before Edit");
    h.get_by_label("More actions for Park").click();
    h.run_steps(2);
    h.get_by_label("Edit").click();
    h.run_steps(3);
    // The mark sits in the Park row: level with its name, before Run.
    let mark = in_panel(&h, "Editing").expect("an Editing mark on the edited row");
    let (name, run, other) = (in_panel(&h, "Park").expect("Park"), rect_of(&h, "Run Park"), in_panel(&h, "Probe Z").expect("Probe Z"));
    assert!((mark.center().y - name.center().y).abs() <= 2.0, "mark {mark:?} not on the Park line {name:?}");
    assert!(mark.min.x > name.max.x && mark.max.x < run.min.x, "mark {mark:?} not between the name {name:?} and Run {run:?}");
    assert!(mark.max.y < other.min.y, "mark {mark:?} is not on the Probe Z row {other:?}");
    assert_eq!(h.query_all_by_label("Editing").count(), 1, "only the edited row is marked");
    // Cancel ends the edit and the mark.
    reveal(&mut h, "Cancel");
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert!(in_panel(&h, "Editing").is_none(), "mark gone after Cancel");
}

#[test]
fn percent_help_explains_macro_commands() {
    let h = macros_tab();
    let old = "Use [ ] for math, for example G0 X[xmax + 5]. Lines starting with % are macro commands.";
    assert!(h.query_by_label(old).is_none(), "the old % help is still shown");
    h.get_by_label("Use [ ] for math, for example G0 X[xmax + 5]. A line that starts with % is run by xsender and never sent to the machine: %wait waits until the machine stops, %name = value saves a value.");
}
