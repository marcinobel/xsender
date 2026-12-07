//! Window tests: spindle and laser panel, spindle choice, coolant panel,
//! their settings and shortcuts.

mod common;
use common::*;
use egui::accesskit::Role;
use egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use serde_json::json;
use xsender_core::protocol::Firmware;
use xsender_core::state::MachineState;
use xsender_ui::app::Tab;

fn idle() -> MachineState {
    let mut m = machine("Idle");
    m.settings.insert(30, "24000".into());
    m.settings.insert(31, "0".into());
    m.settings.insert(32, "0".into());
    m
}

#[test]
fn spindle_speed_direction_stop_and_range() {
    let mut h = harness(Tab::Control, status(&idle()));
    h.get_by_label("Speed").set_value_accesskit(12000.0);
    h.run_steps(2);
    h.get_by_label("CW").click();
    h.run_steps(2);
    assert_eq!(last(&h, "spindle"), json!({ "state": "cw", "rpm": 12000.0 }));
    h.get_by_label("CCW").click();
    h.run_steps(2);
    assert_eq!(last(&h, "spindle"), json!({ "state": "ccw", "rpm": 12000.0 }));
    h.get_by_label("Stop spindle").click();
    h.run_steps(2);
    assert_eq!(last(&h, "spindle"), json!({ "state": "off" }));
    let mut m = idle();
    m.status.accessories.spindle_cw = true;
    m.status.spindle_rpm = 11950.0;
    set_status(&mut h, status(&m));
    h.get_by_label("11950 rpm now");
    // The range lives in the firmware ($30 max, $31 min).
    h.get_by_label("Maximum speed").set_value_accesskit(18000.0);
    h.run_steps(2);
    assert_eq!(last(&h, "settings_set"), json!({ "key": 30, "value": "18000" }));
    h.get_by_label("Minimum speed").set_value_accesskit(6000.0);
    h.run_steps(2);
    assert_eq!(last(&h, "settings_set"), json!({ "key": 31, "value": "6000" }));
}

#[test]
fn speed_slider_option() {
    let mut h = harness(Tab::Control, status(&idle()));
    patch_config(&mut h, json!({ "spindle_slider": true }));
    h.get_by_label("Spindle speed").set_value_accesskit(9000.0);
    h.run_steps(2);
    h.get_by_label("CW").click();
    h.run_steps(2);
    assert_eq!(last(&h, "spindle"), json!({ "state": "cw", "rpm": 9000.0 }));
}

#[test]
fn laser_mode_power_and_test_fire() {
    let mut h = harness(Tab::Control, status(&idle()));
    h.get_by_role_and_label(Role::Button, "Laser").click();
    h.run_steps(2);
    assert_eq!(last(&h, "laser_mode"), json!({ "enabled": true }));
    let mut m = idle();
    m.settings.insert(32, "1".into());
    m.settings.insert(30, "1000".into());
    set_status(&mut h, status(&m));
    h.get_by_label("Power").set_value_accesskit(40.0);
    h.run_steps(2);
    h.get_by_label("Laser on").click();
    h.run_steps(2);
    assert_eq!(last(&h, "spindle"), json!({ "state": "cw", "rpm": 40.0 }));
    h.get_by_label("Test fire for").set_value_accesskit(0.5);
    h.run_steps(2);
    h.get_by_label("Test fire").click();
    h.run_steps(2);
    assert_eq!(last(&h, "laser_test"), json!({ "power": 40.0, "seconds": 0.5 }));
    h.get_by_label("Maximum power");
    h.get_by_role_and_label(Role::Button, "Spindle").click();
    h.run_steps(2);
    assert_eq!(last(&h, "laser_mode"), json!({ "enabled": false }));
}

#[test]
fn active_spindle_choice_on_grblhal() {
    let mut m = idle();
    m.connection.firmware = Some(Firmware::GrblHal);
    let mut h = harness(Tab::Control, status(&idle()));
    h.state().be.shared.lock().unwrap().slots.insert("canned:spindles_list".into(), json!([{ "number": 0, "name": "PWM", "current": true }, { "number": 1, "name": "Huanyang VFD", "current": false }]));
    set_status(&mut h, status(&m));
    h.run_steps(2);
    assert_eq!(calls(&h, "spindles_list").len(), 1);
    h.get_by_label("Active spindle").click();
    h.run_steps(2);
    h.get_by_label("Huanyang VFD").click();
    h.run_steps(2);
    assert_eq!(last(&h, "spindle_select"), json!({ "number": 1 }));
}

#[test]
fn coolant_buttons_and_state() {
    let mut h = harness(Tab::Control, status(&idle()));
    h.get_by_label("Now: off");
    h.get_by_label("Mist").click();
    h.run_steps(2);
    assert_eq!(last(&h, "coolant"), json!({ "mist": true }));
    h.get_by_label("Flood").click();
    h.run_steps(2);
    assert_eq!(last(&h, "coolant"), json!({ "flood": true }));
    h.get_by_label("Coolant off").click();
    h.run_steps(2);
    assert_eq!(last(&h, "coolant"), json!({ "flood": false, "mist": false }));
    let mut m = idle();
    m.status.accessories.flood = true;
    set_status(&mut h, status(&m));
    h.get_by_label("Now: flood on");
}

#[test]
fn panels_can_be_hidden_and_settings_are_saved() {
    let mut h = harness(Tab::Control, status(&idle()));
    patch_config(&mut h, json!({ "show_spindle": false, "show_coolant": false }));
    assert!(h.query_by_label("CW").is_none());
    assert!(h.query_by_label("Coolant off").is_none());

    let mut h = harness(Tab::Settings, status(&idle()));
    h.get_by_role_and_label(Role::Button, "xsender").click();
    h.run_steps(2);
    h.get_by_label("Show the coolant panel").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "show_coolant": false } }));
    h.get_by_label("Wait after spindle start").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "spindle_dwell": true } }));
    h.get_by_label("Spindle wait seconds").set_value_accesskit(4.0);
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "spindle_delay_s": 4.0 } }));
    h.get_by_label("Laser offset X").set_value_accesskit(12.5);
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "laser_offset": [12.5, 0.0] } }));
}

#[test]
fn spindle_and_coolant_shortcuts() {
    let mut h = harness(Tab::Control, status(&idle()));
    patch_config(&mut h, json!({ "shortcuts": { "spindle_cw": "Ctrl+M", "spindle_off": "Ctrl+N", "coolant_flood": "Ctrl+F", "coolant_off": "Ctrl+G" } }));
    chord(&mut h, Modifiers::CTRL, Key::M);
    assert_eq!(last(&h, "spindle")["state"], json!("cw"));
    chord(&mut h, Modifiers::CTRL, Key::N);
    assert_eq!(last(&h, "spindle"), json!({ "state": "off" }));
    chord(&mut h, Modifiers::CTRL, Key::F);
    assert_eq!(last(&h, "coolant"), json!({ "flood": true }));
    chord(&mut h, Modifiers::CTRL, Key::G);
    assert_eq!(last(&h, "coolant"), json!({ "flood": false, "mist": false }));
}
