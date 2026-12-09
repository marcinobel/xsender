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

/// Scrolls the Machine card until the control named `label` is in view (the
/// spindle and coolant panels sit below the jog pad and overrides).
fn show(h: &mut egui_kittest::Harness<'static, xsender_ui::app::App>, label: &str) {
    reveal(h, label);
}

#[test]
fn spindle_speed_direction_stop_and_range() {
    let mut h = harness(Tab::Control, status(&idle()));
    show(&mut h, "Stop spindle");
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
    // The range lives in the firmware ($30 max, $31 min): shown here, edited there.
    h.get_by_label("0–24000 rpm");
    assert!(calls(&h, "settings_set").is_empty());
    h.get_by_label("Edit in Firmware").click();
    h.run_steps(2);
    assert_eq!(h.state().tab(), Tab::Settings);
    // Filtered to the two range settings.
    assert_eq!(h.get_by_role_and_label(Role::TextInput, "Find a setting").value().as_deref(), Some("spindle speed"));
}

#[test]
fn speed_slider_option() {
    let mut h = harness(Tab::Control, status(&idle()));
    patch_config(&mut h, json!({ "spindle_slider": true }));
    show(&mut h, "Stop spindle");
    h.get_by_label("Spindle speed").set_value_accesskit(9000.0);
    h.run_steps(2);
    h.get_by_label("CW").click();
    h.run_steps(2);
    assert_eq!(last(&h, "spindle"), json!({ "state": "cw", "rpm": 9000.0 }));
}

#[test]
fn laser_mode_power_and_test_fire() {
    let mut h = harness(Tab::Control, status(&idle()));
    show(&mut h, "Stop spindle");
    h.get_by_role_and_label(Role::Button, "Laser").click();
    h.run_steps(2);
    assert_eq!(last(&h, "laser_mode"), json!({ "enabled": true }));
    let mut m = idle();
    m.settings.insert(32, "1".into());
    m.settings.insert(30, "1000".into());
    set_status(&mut h, status(&m));
    show(&mut h, "Laser off");
    h.get_by_label("Power").set_value_accesskit(40.0);
    h.run_steps(2);
    // A stray drag does not change how hard the laser fires (UX N-L5).
    drag_field(&mut h, "Power");
    h.get_by_label("Laser on").click();
    h.run_steps(2);
    assert_eq!(last(&h, "spindle"), json!({ "state": "cw", "rpm": 40.0 }));
    h.get_by_label("Test fire for").set_value_accesskit(0.5);
    h.run_steps(2);
    h.get_by_label("Test fire").click();
    h.run_steps(2);
    assert_eq!(last(&h, "laser_test"), json!({ "power": 40.0, "seconds": 0.5 }));
    h.get_by_label("0–1000");
    h.get_by_label("Laser off").click();
    h.run_steps(2);
    assert_eq!(last(&h, "spindle"), json!({ "state": "off" }));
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
    show(&mut h, "Active spindle");
    h.get_by_label("Active spindle").click();
    h.run_steps(2);
    h.get_by_label("Huanyang VFD").click();
    h.run_steps(2);
    assert_eq!(last(&h, "spindle_select"), json!({ "number": 1 }));
}

#[test]
fn active_spindle_choice_waits_for_the_job() {
    // Switching the spindle output mid-job would change what the running
    // program drives (M6).
    let mut m = idle();
    m.connection.firmware = Some(Firmware::GrblHal);
    let mut h = harness(Tab::Control, status(&idle()));
    h.state().be.shared.lock().unwrap().slots.insert("canned:spindles_list".into(), json!([{ "number": 0, "name": "PWM", "current": true }, { "number": 1, "name": "Huanyang VFD", "current": false }]));
    set_status(&mut h, status(&m));
    h.run_steps(2);
    // The list was read at rest; then a job starts.
    m.status.state = "Run".into();
    m.job.state = xsender_core::state::JobState::Running;
    set_status(&mut h, status(&m));
    show(&mut h, "Active spindle");
    h.get_by_label("Active spindle").click();
    h.run_steps(2);
    assert!(h.query_by_label("Huanyang VFD").is_none(), "the list does not open during a job");
    assert!(calls(&h, "spindle_select").is_empty());
}

#[test]
fn coolant_buttons_and_state() {
    let mut h = harness(Tab::Control, status(&idle()));
    show(&mut h, "Coolant off");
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
    settings_page(&mut h, "Spindle and coolant");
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
