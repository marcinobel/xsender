//! Window tests: jog pad, presets, step sizes, hold-to-jog, keyboard jogging.

mod common;
use common::*;
use egui::{Event, Key, Modifiers, PointerButton};
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use std::time::Duration;
use xsender_ui::app::Tab;

fn h() -> egui_kittest::Harness<'static, xsender_ui::app::App> {
    let mut m = machine("Idle");
    m.status.mpos = [-150.0, -150.0, -20.0];
    harness(Tab::Control, status(&m))
}

#[test]
fn pad_buttons_step_in_every_direction() {
    let mut h = h();
    // Default preset "normal": 5 mm XY, 2 mm Z, 3000 mm/min.
    for (label, want) in [
        ("Jog X plus", json!({ "x": 5.0 })),
        ("Jog Y minus", json!({ "y": -5.0 })),
        ("Jog X plus, Y plus", json!({ "x": 5.0, "y": 5.0 })),
        ("Jog X minus, Y minus", json!({ "x": -5.0, "y": -5.0 })),
        ("Jog Z plus", json!({ "z": 2.0 })),
        ("Jog Z minus", json!({ "z": -2.0 })),
    ] {
        h.get_by_label(label).click();
        h.run_steps(2);
        let mut j = last(&h, "jog");
        assert_eq!(j["feed"], json!(3000.0), "{label}");
        j.as_object_mut().unwrap().retain(|k, _| k != "feed" && k != "wait");
        assert_eq!(j, want, "{label}");
    }
    // Stop jog is only live while something jogs.
    assert!(h.get_by_label("Stop jog").accesskit_node().is_disabled(), "nothing to stop when idle");
    let mut m = machine("Jog");
    m.status.mpos = [-150.0, -150.0, -20.0];
    set_status(&mut h, status(&m));
    h.get_by_label("Stop jog").click();
    h.run_steps(2);
    last(&h, "jog_stop");
}

#[test]
fn presets_and_step_inputs_change_the_jog() {
    let mut h = h();
    // "Rapid" is also the rapid-override row label; the preset is the button.
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Rapid").click();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "jog": { "active": "rapid" } } }));
    h.get_by_label("Jog X plus").click();
    h.run_steps(2);
    assert_eq!(last(&h, "jog")["x"], json!(20.0));
    assert_eq!(last(&h, "jog")["feed"], json!(5000.0));
    h.get_by_label("Precise").click();
    h.run_steps(2);
    assert_eq!(h.state().jog_steps(), (0.5, 0.1, 500.0));
    // The step ladders set XY and Z on their own; the preset then reads Custom.
    assert!(h.query_by_label("Jog preset changed by hand").is_none());
    h.get_by_label("XY step 10 mm").click();
    h.run_steps(2);
    assert_eq!(h.state().jog_steps().0, 10.0);
    assert!(h.get_by_label("XY step 10 mm").accesskit_node().toggled() == Some(egui::accesskit::Toggled::True), "the chip shows it is on");
    h.get_by_label("Z step 0.01 mm").click();
    h.run_steps(2);
    assert!((h.state().jog_steps().1 - 0.01).abs() < 1e-9);
    h.get_by_label("Jog preset changed by hand");
    h.get_by_label("Jog X plus").click();
    h.run_steps(2);
    assert_eq!(last(&h, "jog")["x"], json!(10.0));
}

#[test]
fn step_and_feed_fields_do_not_change_on_drag() {
    let mut h = h();
    let before = h.state().jog_steps();
    let r = h.get_by_label("Custom XY step").rect();
    let (from, to) = (r.center(), r.center() + egui::vec2(120.0, 0.0));
    h.event(Event::PointerMoved(from));
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(1);
    h.event(Event::PointerMoved(to));
    h.run_steps(1);
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert_eq!(h.state().jog_steps(), before, "a drag over the step field is not a new step");
}

#[test]
fn holding_a_button_jogs_until_release() {
    let mut h = h();
    let pos = h.get_by_label("Jog X plus").rect().center();
    h.event(Event::PointerMoved(pos));
    h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(2);
    std::thread::sleep(Duration::from_millis(350));
    h.run_steps(2);
    assert_eq!(last(&h, "jog_continuous"), json!({ "x": 1.0, "feed": 3000.0 }));
    std::thread::sleep(Duration::from_millis(250));
    h.run_steps(2);
    assert!(!calls(&h, "jog_keepalive").is_empty(), "keepalive while held");
    h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    last(&h, "jog_stop");
    assert!(calls(&h, "jog").is_empty(), "a hold is not also a step");
}

#[test]
fn keyboard_tap_steps_and_hold_jogs_continuously() {
    let mut h = h();
    chord(&mut h, Modifiers::SHIFT, Key::ArrowRight);
    assert_eq!(last(&h, "jog")["x"], json!(5.0));
    chord(&mut h, Modifiers::SHIFT, Key::PageDown);
    assert_eq!(last(&h, "jog")["z"], json!(-2.0));
    clear(&h);
    h.key_down_modifiers(Modifiers::SHIFT, Key::ArrowUp);
    h.run_steps(2);
    std::thread::sleep(Duration::from_millis(350));
    h.run_steps(2);
    assert_eq!(last(&h, "jog_continuous"), json!({ "y": 1.0, "feed": 3000.0 }));
    h.key_up_modifiers(Modifiers::SHIFT, Key::ArrowUp);
    h.run_steps(2);
    last(&h, "jog_stop");
    assert!(calls(&h, "jog").is_empty());
}

#[test]
fn keyboard_diagonals_and_presets_are_bindable() {
    let mut h = h();
    patch_config(&mut h, json!({ "shortcuts": { "jog_xp_ym": "Shift+3", "jog_stop": "Shift+0" } }));
    chord(&mut h, Modifiers::SHIFT, Key::Num3);
    let j = last(&h, "jog");
    assert_eq!((j["x"].clone(), j["y"].clone()), (json!(5.0), json!(-5.0)));
    chord(&mut h, Modifiers::SHIFT, Key::Num0);
    last(&h, "jog_stop");
    // Shift+V/C/X pick a preset, Shift+Z cycles.
    chord(&mut h, Modifiers::SHIFT, Key::V);
    assert_eq!(h.state().jog_steps().0, 20.0);
    chord(&mut h, Modifiers::SHIFT, Key::X);
    assert_eq!(h.state().jog_steps().0, 0.5);
    chord(&mut h, Modifiers::SHIFT, Key::Z);
    assert_eq!(h.state().jog_steps().0, 20.0, "precise → rapid");
}

#[test]
fn inch_mode_converts_jog_steps() {
    let mut h = h();
    patch_config(&mut h, json!({ "units": "inch" }));
    // The XY step reads in inches but is sent in mm.
    h.get_by_label("Jog X plus").click();
    h.run_steps(2);
    assert_eq!(last(&h, "jog")["x"], json!(5.0));
    h.get_by_role_and_label(egui::accesskit::Role::Button, "in");
}

#[test]
fn continuous_jog_stops_when_the_pointer_leaves_the_key() {
    let mut h = h();
    let key = h.get_by_label("Jog X plus").rect();
    let pos = key.center();
    h.event(Event::PointerMoved(pos));
    h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(2);
    std::thread::sleep(Duration::from_millis(350));
    h.run_steps(2);
    last(&h, "jog_continuous");
    // The pill names the jog while it runs.
    h.get_by_label("Jogging X+");
    // Still pressed, but off the key: the jog stops and nothing steps.
    h.event(Event::PointerMoved(key.center() + egui::vec2(0.0, key.height() * 3.0)));
    h.run_steps(2);
    last(&h, "jog_stop");
    assert!(calls(&h, "jog").is_empty());
    assert!(h.query_by_label("Jogging X+").is_none());
}

#[test]
fn a_short_press_that_leaves_the_key_is_not_a_step() {
    let mut h = h();
    let key = h.get_by_label("Jog Y plus").rect();
    h.event(Event::PointerMoved(key.center()));
    h.event(Event::PointerButton { pos: key.center(), button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(1);
    let away = key.center() + egui::vec2(0.0, key.height() * 3.0);
    h.event(Event::PointerMoved(away));
    h.event(Event::PointerButton { pos: away, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert!(calls(&h, "jog").is_empty() && calls(&h, "jog_continuous").is_empty(), "{:?}", recorded(&h));
}

#[test]
fn losing_window_focus_stops_a_continuous_jog() {
    let mut h = h();
    let pos = h.get_by_label("Jog Z plus").rect().center();
    h.event(Event::PointerMoved(pos));
    h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(2);
    std::thread::sleep(Duration::from_millis(350));
    h.run_steps(2);
    last(&h, "jog_continuous");
    // What the window backend sends when another app takes focus.
    h.input_mut().focused = false;
    h.event(Event::WindowFocused(false));
    h.run_steps(2);
    last(&h, "jog_stop");
}

#[test]
fn touch_preset_sets_a_longer_hold_delay() {
    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    settings_page(&mut h, "Jogging");
    h.run_steps(2);
    h.get_by_label("Touch preset").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "jog_hold_ms": 600 } }));
}

/// The node named `label` that sits left of `control` on its row (the
/// closest by centre line).
fn row_label_of(h: &egui_kittest::Harness<'static, xsender_ui::app::App>, label: &str, control: egui::Rect) -> egui::Rect {
    h.query_all_by_label(label)
        .map(|n| n.rect())
        .filter(|r| r.max.x <= control.min.x && control.min.x - r.max.x < 120.0)
        .min_by(|a, b| (a.center().y - control.center().y).abs().total_cmp(&(b.center().y - control.center().y).abs()))
        .unwrap_or_else(|| panic!("no `{label}` left of {control:?}"))
}

#[test]
fn jog_row_labels_sit_level_with_their_controls() {
    let h = h();
    for (label, control) in [("XY", "XY step 0.01 mm"), ("Z", "Z step 0.01 mm"), ("Custom", "Custom XY step"), ("Feed", "Jog feed")] {
        let c = h.get_by_label(control).rect();
        let l = row_label_of(&h, label, c);
        assert!((l.center().y - c.center().y).abs() <= 1.0, "{label} {l:?} is not level with {control} {c:?}");
    }
}

#[test]
fn jog_feed_shows_whole_or_tenth_units() {
    let mut h = h();
    // mm: whole mm/min.
    let v = h.get_by_label("Jog feed").accesskit_node().numeric_value();
    assert_eq!(v, Some(3000.0));
    // inch: 3000 mm/min is 118.1 in/min, not 118.11023622047244.
    patch_config(&mut h, json!({ "units": "inch" }));
    let v = h.get_by_label("Jog feed").accesskit_node().numeric_value();
    assert_eq!(v, Some(118.1));
}

#[test]
fn a_mouse_tap_on_a_jog_key_sends_one_step() {
    // A real tap: the press and the release in separate frames, as a mouse
    // or touch screen gives them (the accessibility click has no press).
    let mut h = h();
    let pos = h.get_by_label("Jog X plus").rect().center();
    h.event(Event::PointerMoved(pos));
    h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(1);
    h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(3);
    assert_eq!(calls(&h, "jog").len(), 1, "one tap, one step (H5)");
    // A press and release in one frame (a fast tap at a low frame rate) is
    // still one step.
    clear(&h);
    h.get_by_label("Jog X plus").click();
    h.run_steps(3);
    assert_eq!(calls(&h, "jog").len(), 1);
}
