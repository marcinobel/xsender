//! Window tests: position read-out, zeroing, go-to, homing, corners, offsets.

mod common;
use common::*;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use xsender_ui::app::Tab;

fn at(wpos: [f64; 3], mpos: [f64; 3]) -> xsender_core::MachineState {
    let mut m = machine("Idle");
    m.status.wpos = wpos;
    m.status.mpos = mpos;
    m.modal = Some("G0 G54 G17 G21 G90 G94 M5 M9 T0 F0 S0".into());
    m
}

#[test]
fn dro_shows_work_and_machine_position_with_chosen_decimals() {
    let mut h = harness(Tab::Control, status(&at([12.3456, -4.5, 3.0], [-150.0, -120.25, -40.0])));
    h.get_by_label_contains("12.346");
    // In the DRO and in the status bar.
    assert_eq!(h.get_all_by_label_contains("-120.250").count(), 2);
    patch_config(&mut h, json!({ "dro_decimals": 1 }));
    h.get_by_label_contains("12.3");
    assert!(h.query_by_label_contains("12.346").is_none());
}

#[test]
fn units_badge_switches_and_converts_display() {
    let mut h = harness(Tab::Control, status(&at([25.4, 50.8, 0.0], [-100.0, -100.0, -10.0])));
    h.get_by_role_and_label(egui::accesskit::Role::Button, "mm").click();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "units": "inch" } }));
    patch_config(&mut h, json!({ "units": "inch" }));
    h.get_by_label_contains("1.000");
    h.get_by_label_contains("2.000");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "in");
}

#[test]
fn a_axis_row_and_jog_buttons_appear_with_a_fourth_axis() {
    let mut h = harness(Tab::Control, status(&at([0.0; 3], [0.0; 3])));
    assert!(h.query_by_label("Zero A").is_none());
    assert!(h.query_by_label("A+").is_none());
    let mut m = at([0.0; 3], [0.0; 3]);
    m.status.a = Some(90.0);
    set_status(&mut h, status(&m));
    h.get_by_label("Zero A").click();
    h.run_steps(2);
    assert_eq!(last(&h, "zero"), json!({ "axes": "A" }));
    h.get_by_label("A+").click();
    h.run_steps(2);
    let j = last(&h, "jog");
    // Normal preset: 10° per A step.
    assert_eq!(j["a"], json!(10.0), "{j}");
}

#[test]
fn typed_value_sets_the_current_position() {
    let mut h = harness(Tab::Control, status(&at([12.3456, 0.0, 0.0], [-150.0, -100.0, -10.0])));
    h.get_by_label_contains("12.346").click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.get_all_by_value("12.346").next().unwrap().type_text("5");
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(last(&h, "set_position"), json!({ "x": 5.0 }));
}

#[test]
fn zero_asks_first_when_that_option_is_on() {
    let mut h = harness(Tab::Control, status(&at([1.0, 2.0, 3.0], [-1.0, -2.0, -3.0])));
    patch_config(&mut h, json!({ "confirm_zero": true }));
    h.get_by_label("Zero X").click();
    h.run_steps(2);
    assert!(calls(&h, "zero").is_empty(), "no zero before the person agrees");
    h.get_by_label("Set work zero for X here?");
    h.get_by_label("Yes, set zero").click();
    h.run_steps(2);
    assert_eq!(last(&h, "zero"), json!({ "axes": "X" }));
    // Default (option off): zero at once.
    patch_config(&mut h, json!({ "confirm_zero": false }));
    h.get_by_label("Zero all").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "zero").len(), 2);
}

#[test]
fn goto_dialog_sends_absolute_and_relative_moves() {
    let mut h = harness(Tab::Control, status(&at([0.0; 3], [-100.0; 3])));
    h.get_by_label("Go to…").click();
    h.run_steps(2);
    for (ax, v) in [("Go to X", "10"), ("Go to Y", "-2.5")] {
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, ax).focus();
        h.run_steps(1);
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, ax).type_text(v);
        h.run_steps(1);
    }
    h.get_by_label("Go").click();
    h.run_steps(2);
    assert_eq!(last(&h, "goto"), json!({ "relative": false, "x": 10.0, "y": -2.5 }));
    h.get_by_label("Relative to here").click();
    h.run_steps(1);
    h.get_by_label("Go").click();
    h.run_steps(2);
    assert_eq!(last(&h, "goto")["relative"], json!(true));
}

#[test]
fn home_mode_homes_single_axes_and_corners_rapid() {
    let mut h = harness(Tab::Control, status(&at([0.0; 3], [-100.0; 3])));
    h.get_by_label("Home axes").click();
    h.run_steps(2);
    h.get_by_label("Home Y").click();
    h.run_steps(2);
    assert_eq!(last(&h, "home"), json!({ "axes": "Y" }));
    h.get_by_label("Back left").click();
    h.run_steps(2);
    assert_eq!(last(&h, "goto_corner"), json!({ "corner": "back_left" }));
    h.get_by_label("Park").click();
    h.run_steps(2);
    last(&h, "park");
    h.get_by_label("Go to XY zero").click();
    h.run_steps(2);
    assert_eq!(last(&h, "goto_zero"), json!({ "axes": "XY" }));
}

#[test]
fn work_offset_menu_selects_g55() {
    let mut h = harness(Tab::Control, status(&at([0.0; 3], [-100.0; 3])));
    h.get_by_label("Work offset").click();
    h.run_steps(2);
    h.get_by_label("G55").click();
    h.run_steps(2);
    assert_eq!(last(&h, "wcs_select"), json!({ "wcs": 2 }));
}
