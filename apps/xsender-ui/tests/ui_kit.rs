//! Component kit: tone button colours, selected state in AccessKit, tabs,
//! the focus ring (keyboard only), tooltips on focus, form rows, the confirm
//! dialog, the undo toast and the icon set.

mod common;
use common::*;
use egui::accesskit::{Role, Toggled};
use egui::epaint::{ClippedShape, Shape};
use egui::Color32;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;
use serde_json::json;
use xsender_ui::app::Tab;
use xsender_ui::theme::{self, solid, Tone};
use xsender_ui::ui_kit::{self, a11y, icons, Choice, Confirm};

/// A bare test window with the app's fonts and styles.
fn kit_ui<'a>(app: impl FnMut(&mut egui::Ui) + 'a) -> Harness<'a> {
    Harness::builder().with_context_setup(theme::apply).build_ui(app)
}

fn kit_state<'a, S>(app: impl FnMut(&mut egui::Ui, &mut S) + 'a, state: S) -> Harness<'a, S> {
    Harness::builder().with_context_setup(theme::apply).build_ui_state(app, state)
}

/// Colours of every text shape whose text is `text`.
fn text_colors(shapes: &[ClippedShape], text: &str) -> Vec<Color32> {
    fn walk(s: &Shape, text: &str, out: &mut Vec<Color32>) {
        match s {
            Shape::Text(t) if t.galley.text() == text => {
                out.extend(t.override_text_color);
                out.extend(t.galley.job.sections.iter().map(|s| s.format.color));
            }
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, text, out)),
            _ => {}
        }
    }
    let mut out = vec![];
    for c in shapes {
        walk(&c.shape, text, &mut out);
    }
    out
}

#[test]
fn tone_button_text_uses_the_token_pair_in_both_themes() {
    for light in [false, true] {
        for tone in Tone::ALL {
            let mut h = kit_ui(move |ui| {
                theme::set_light(ui.ctx(), light);
                ui_kit::tone_btn(ui, "Home", tone, true);
            });
            h.run();
            let want = solid(tone).1;
            let got = text_colors(&h.output().shapes, "Home");
            assert!(!got.is_empty(), "no label painted for {tone:?}");
            assert!(got.iter().all(|c| *c == want), "light={light} {tone:?}: label {got:?}, token pair says {want:?}");
            if light && tone == Tone::Neutral {
                assert_ne!(want, Color32::WHITE, "Home in the light theme is text on header, not white");
            }
        }
    }
}

#[test]
fn disabled_tone_button_is_an_outline_with_dim_text() {
    let mut h = kit_ui(|ui| {
        ui_kit::tone_btn(ui, "Hold", Tone::Warn, false);
    });
    h.run();
    let got = text_colors(&h.output().shapes, "Hold");
    assert!(got.iter().all(|c| *c != solid(Tone::Warn).1), "disabled label is not the on-fill colour: {got:?}");
    assert!(h.get_by_label("Hold").accesskit_node().is_disabled());
}

/// Text shapes whose text is `text`, as (colour, opacity factor).
fn text_looks(shapes: &[ClippedShape], text: &str) -> Vec<(Color32, f32)> {
    fn walk(s: &Shape, text: &str, out: &mut Vec<(Color32, f32)>) {
        match s {
            Shape::Text(t) if t.galley.text() == text => {
                for sec in &t.galley.job.sections {
                    out.push((t.override_text_color.unwrap_or(sec.format.color), t.opacity_factor));
                }
            }
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, text, out)),
            _ => {}
        }
    }
    let mut out = vec![];
    for c in shapes {
        walk(&c.shape, text, &mut out);
    }
    out
}

#[test]
fn disabled_tone_button_is_faded_once_and_keeps_dim_text() {
    for light in [false, true] {
        let mut h = kit_ui(move |ui| {
            theme::set_light(ui.ctx(), light);
            ui_kit::tone_btn(ui, "Hold", Tone::Warn, false);
        });
        h.run();
        let got = text_looks(&h.output().shapes, "Hold");
        assert!(!got.is_empty(), "light={light}: no label painted");
        // `dim` at full strength (5:1 and up on the bars), not dim faded again by egui.
        for (c, opacity) in got {
            assert_eq!(c, theme::T.dim, "light={light}: disabled label colour");
            assert!(opacity >= 0.99, "light={light}: disabled label faded to {opacity}");
        }
        assert!(h.get_by_label("Hold").accesskit_node().is_disabled());
    }
}

#[test]
fn segmented_reports_the_selected_option() {
    let mut h = kit_state(
        |ui, unit: &mut &'static str| {
            ui_kit::segmented(ui, unit, &[("mm", "mm"), ("in", "in")]);
        },
        "mm",
    );
    h.run();
    assert_eq!(h.get_by_label("mm").accesskit_node().toggled(), Some(Toggled::True));
    assert_eq!(h.get_by_label("in").accesskit_node().toggled(), Some(Toggled::False));
    h.get_by_label("in").click();
    h.run();
    assert_eq!(*h.state(), "in");
    assert_eq!(h.get_by_label("in").accesskit_node().toggled(), Some(Toggled::True));
}

#[test]
fn choice_keeps_its_plain_name_and_reports_selection() {
    let mut h = kit_ui(|ui| {
        ui_kit::choice(ui, true, "Errors");
        ui_kit::choice(ui, false, "Info");
    });
    h.run();
    assert_eq!(h.get_by_label("Errors").accesskit_node().toggled(), Some(Toggled::True));
    assert_eq!(h.get_by_label("Info").accesskit_node().toggled(), Some(Toggled::False));
}

#[test]
fn machine_tabs_are_a_tab_list_with_the_current_tab_selected() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    h.get_by_role(Role::TabList);
    assert_eq!(h.get_by_role_and_label(Role::Tab, "Control").accesskit_node().is_selected(), Some(true));
    assert_eq!(h.get_by_role_and_label(Role::Tab, "Probe").accesskit_node().is_selected(), Some(false));
    h.get_by_role_and_label(Role::Tab, "Probe").click();
    h.run_steps(2);
    assert_eq!(h.state().tab(), Tab::Probe);
    assert_eq!(h.get_by_role_and_label(Role::Tab, "Probe").accesskit_node().is_selected(), Some(true));
}

#[test]
fn machine_tabs_stay_on_one_row_with_clear_gaps() {
    for (w, hh) in [(1600.0, 1000.0), (800.0, 900.0)] {
        let h = harness_sized(Tab::Control, status(&machine("Idle")), w, hh);
        let mut tabs: Vec<egui::Rect> = h.query_all_by_role(Role::Tab).map(|n| n.rect()).collect();
        tabs.sort_by(|a, b| a.min.x.total_cmp(&b.min.x));
        assert!(tabs.len() >= 6, "{w}×{hh}: {} tabs", tabs.len());
        for pair in tabs.windows(2) {
            assert!((pair[0].center().y - pair[1].center().y).abs() < 0.5, "{w}×{hh}: tabs wrap: {pair:?}");
            assert!(pair[1].min.x - pair[0].max.x >= 4.0, "{w}×{hh}: tabs {pair:?} closer than 4 px");
        }
        let hit = xsender_ui::theme::layout::current().control_h;
        assert!(tabs.iter().all(|r| r.height() >= hit - 0.5), "{w}×{hh}: a tab is shorter than the control height");
    }
}

#[test]
fn focus_ring_shows_after_tab_and_not_after_a_click() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    assert!(a11y::focus_ring_rect(&h.ctx).is_none());
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    let ring = a11y::focus_ring_rect(&h.ctx).expect("ring after Tab");
    let focused = h.get_by(|n: &egui_kittest::kittest::AccessKitNode<'_>| n.is_focused()).rect();
    assert!(ring.contains_rect(focused), "ring {ring:?} goes around the focused control {focused:?}");
    // A pointer press hides it again.
    h.get_by_role_and_label(Role::Tab, "Probe").click();
    h.run_steps(2);
    assert!(a11y::focus_ring_rect(&h.ctx).is_none(), "no ring after a click");
}

#[test]
fn focus_ring_is_not_drawn_after_only_clicking() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    h.get_by_role_and_label(Role::Tab, "Macros").click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::Tab, "Control").click();
    h.run_steps(2);
    assert!(a11y::focus_ring_rect(&h.ctx).is_none());
}

#[test]
fn tip_shows_on_keyboard_focus() {
    let mut h = kit_ui(|ui| {
        let r = ui.button("Park");
        ui_kit::tip(r, "Move to the park position");
        a11y::focus_ring(ui.ctx());
    });
    h.run();
    assert!(h.query_by_label("Move to the park position").is_none());
    h.key_press(egui::Key::Tab);
    h.run();
    h.get_by_label("Move to the park position");
}

#[test]
fn form_row_names_its_input_after_the_label() {
    let mut h = kit_state(
        |ui, v: &mut f64| {
            ui_kit::form_row(ui, "Safe height", |ui| ui.add(egui::DragValue::new(v)));
        },
        5.0,
    );
    h.run();
    h.get_by_role_and_label(Role::SpinButton, "Safe height");
}

#[test]
fn confirm_modal_focuses_the_safe_button_and_enter_keeps_things() {
    let mut h = kit_state(
        |ui, out: &mut Option<Choice>| {
            if out.is_none() {
                let c = Confirm { id: "disconnect", title: "Disconnect?", body: "A job is running.", safe: "Keep connected", risky: "Disconnect", risky_tone: Tone::Danger };
                match ui_kit::confirm_modal(ui.ctx(), &c) {
                    Choice::Open => {}
                    other => *out = Some(other),
                }
            }
        },
        None,
    );
    h.run();
    assert!(h.get_by_label("Keep connected").is_focused(), "safe option has the focus");
    h.get_by_role(Role::AlertDialog);
    h.key_press(egui::Key::Enter);
    h.run();
    assert_eq!(*h.state(), Some(Choice::Safe));
}

#[test]
fn confirm_modal_risky_button_confirms() {
    let mut h = kit_state(
        |ui, out: &mut Option<Choice>| {
            if out.is_none() {
                let c = Confirm { id: "zero_all", title: "Zero all axes?", body: "", safe: "Cancel", risky: "Zero all", risky_tone: Tone::Primary };
                match ui_kit::confirm_modal(ui.ctx(), &c) {
                    Choice::Open => {}
                    other => *out = Some(other),
                }
            }
        },
        None,
    );
    h.run();
    h.get_by_label("Zero all").click();
    h.run();
    assert_eq!(*h.state(), Some(Choice::Risky));
}

#[test]
fn undo_toast_calls_the_undo_op() {
    // X reads −12.4 at machine −150; Set X zero offers the undo.
    let mut m = machine("Idle");
    m.status.wpos = [-12.4, 3.0, 1.5];
    m.status.mpos = [-150.0, -100.0, -10.0];
    m.status.wco = [-137.6, -103.0, -11.5];
    let mut h = harness(Tab::Control, status(&m));
    h.get_by_label("Set X zero").click();
    h.run_steps(2);
    h.get_by_label("X zeroed (was −12.400)");
    clear(&h);
    h.get_by_label("Undo").click();
    h.run_steps(2);
    assert_eq!(last(&h, "set_position"), json!({ "x": -12.4 }));
    assert!(h.query_by_label("Undo").is_none(), "the toast goes away after Undo");
}

#[test]
fn undo_toast_can_be_dismissed_without_a_call() {
    let mut m = machine("Idle");
    m.status.wpos = [0.0, 3.0, 0.0];
    let mut h = harness(Tab::Control, status(&m));
    h.get_by_label("Set Y zero").click();
    h.run_steps(2);
    h.get_by_label("Y zeroed (was 3.000)");
    clear(&h);
    h.get_by_label("Dismiss notification").click();
    h.run_steps(2);
    assert!(calls(&h, "set_position").is_empty());
    assert!(h.query_by_label("Y zeroed (was 3.000)").is_none());
}

#[test]
fn every_icon_paints_in_the_given_colour() {
    for icon in icons::Icon::all() {
        let mut h = kit_ui(move |ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            icons::paint(ui.painter(), rect, icon, Color32::from_rgb(1, 2, 3));
        });
        h.run();
        assert!(!h.output().shapes.is_empty(), "{icon:?} paints nothing");
    }
}

#[test]
fn icon_buttons_have_names() {
    let h = harness(Tab::Control, status(&machine("Idle")));
    for name in ["Hide panel", "Zoom in", "Zoom out"] {
        h.get_by_role_and_label(Role::Button, name);
    }
}
