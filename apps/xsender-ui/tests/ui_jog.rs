//! Window tests: jog pad, presets, step sizes, hold-to-jog, keyboard jogging.

mod common;
use common::*;
use egui::{Event, Key, Modifiers, PointerButton};
use egui_kittest::kittest::Queryable;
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
        ("X+", json!({ "x": 5.0 })),
        ("Y−", json!({ "y": -5.0 })),
        ("↗", json!({ "x": 5.0, "y": 5.0 })),
        ("↙", json!({ "x": -5.0, "y": -5.0 })),
        ("Z+", json!({ "z": 2.0 })),
        ("Z−", json!({ "z": -2.0 })),
    ] {
        h.get_by_label(label).click();
        h.run_steps(2);
        let mut j = last(&h, "jog");
        assert_eq!(j["feed"], json!(3000.0), "{label}");
        j.as_object_mut().unwrap().retain(|k, _| k != "feed" && k != "wait");
        assert_eq!(j, want, "{label}");
    }
    h.get_by_label("Stop").click();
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
    h.get_by_label("X+").click();
    h.run_steps(2);
    assert_eq!(last(&h, "jog")["x"], json!(20.0));
    assert_eq!(last(&h, "jog")["feed"], json!(5000.0));
    h.get_by_label("Precise").click();
    h.run_steps(2);
    assert_eq!(h.state().jog_steps(), (0.5, 0.1, 500.0));
    // + and − change the XY step tenfold.
    h.get_by_label("Bigger XY step").click();
    h.run_steps(2);
    assert_eq!(h.state().jog_steps().0, 5.0);
    h.get_by_label("Smaller Z step").click();
    h.run_steps(2);
    assert!((h.state().jog_steps().1 - 0.01).abs() < 1e-9);
}

#[test]
fn holding_a_button_jogs_until_release() {
    let mut h = h();
    let pos = h.get_by_label("X+").rect().center();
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
    h.get_by_label("X+").click();
    h.run_steps(2);
    assert_eq!(last(&h, "jog")["x"], json!(5.0));
    h.get_by_role_and_label(egui::accesskit::Role::Button, "in");
}
