//! Window tests: probe tab, plate switcher, bits, settings, preview, confirm,
//! circuit test, probe shortcuts, firmware probe-pin setting.

mod common;
use common::*;
use egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use serde_json::json;
use std::time::Duration;
use xsender_ui::app::Tab;

fn probe_tab() -> egui_kittest::Harness<'static, xsender_ui::app::App> {
    let mut h = harness(Tab::Probe, status(&machine("Idle")));
    let plan = json!({ "plate": "standard", "lines": ["G91 G21"], "path": [[0,0,0],[0,0,-15],[0,0,-13],[0,0,-16],[0,0,-14],[-15,0,-14],[-15,0,-21],[-7,0,-21]] });
    {
        let mut s = h.state().be.shared.lock().unwrap();
        s.slots.insert("canned:probe_plan".into(), plan.clone());
        s.slots.insert("probe_plan".into(), plan);
    }
    h.run_steps(2);
    h
}

#[test]
fn routines_corners_and_bits_go_into_the_probe_call() {
    let mut h = probe_tab();
    h.get_by_label("XYZ").click();
    h.run_steps(2);
    h.get_by_label("Plate corner").click();
    h.run_steps(2);
    h.get_by_label("back right").click();
    h.run_steps(2);
    h.get_by_label("1/2 in").click();
    h.run_steps(2);
    // The routine runs only after the checklist.
    h.get_by_label("Probe…").click_accesskit();
    h.run_steps(2);
    assert!(calls(&h, "probe").is_empty());
    h.get_by_label_contains("Place the plate on the back right corner of the stock.");
    h.get_by_label("Start probing").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "probe"), json!({ "kind": "xyz", "corner": "back_right", "bit_diameter": 12.7 }));
    // The plan for the preview used the same choices.
    assert_eq!(last(&h, "probe_plan"), json!({ "kind": "xyz", "corner": "back_right", "bit_diameter": 12.7 }));
    // Cancel closes the checklist without probing.
    h.get_by_label("Probe…").click_accesskit();
    h.run_steps(2);
    h.get_by_label("Cancel").click_accesskit();
    h.run_steps(2);
    assert_eq!(calls(&h, "probe").len(), 1);
}

#[test]
fn plate_switcher_limits_routines_and_shows_plate_sizes() {
    let mut h = probe_tab();
    h.get_by_label("Z puck").click();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "probe": { "plate": "z_only" } } }));
    patch_config(&mut h, json!({ "probe": { "plate": "z_only" } }));
    h.get_by_label("Puck height");
    // XYZ is greyed out for a puck: clicking it keeps the Z routine.
    h.get_by_label("XYZ").click();
    h.run_steps(2);
    assert!(h.query_by_label("Plate corner").is_none());
    h.get_by_label("3D probe").click();
    h.run_steps(2);
    patch_config(&mut h, json!({ "probe": { "plate": "probe3d" } }));
    h.get_by_label("XY").click();
    h.run_steps(2);
    h.get_by_label("Tip diameter");
    h.get_by_label("Z offset");
    h.get_by_label("Touch plate").click();
    h.run_steps(2);
    patch_config(&mut h, json!({ "probe": { "plate": "standard" } }));
    h.get_by_label("Z thickness");
    h.get_by_label("XY wall");
}

#[test]
fn probe_settings_are_saved() {
    let mut h = probe_tab();
    h.get_by_label("Probe settings").click();
    h.run_steps(2);
    for (label, key) in [("Fast find feed", "fast_feed"), ("Final Z lift", "final_retract"), ("Move speed (0 = rapid)", "travel_feed")] {
        h.get_by_label(label);
        let _ = key;
    }
    let spins: Vec<_> = h.get_all_by_role(egui::accesskit::Role::SpinButton).collect();
    let n = spins.len();
    drop(spins);
    // Settings grid is last: 8 values; "Final Z lift" is the 6th.
    h.get_all_by_role(egui::accesskit::Role::SpinButton).nth(n - 8 + 5).unwrap().set_value_accesskit(9.0);
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "probe": { "final_retract": 9.0 } } }));
}

#[test]
fn preview_animates_through_the_moves() {
    let mut h = probe_tab();
    h.run_steps(3);
    let a = h.state().probe_preview_step();
    assert!(a >= 1);
    std::thread::sleep(Duration::from_millis(800));
    h.run_steps(2);
    let b = h.state().probe_preview_step();
    assert_ne!(a, b, "the dot moves on");
}

#[test]
fn circuit_test_reports_and_pin_state_shows() {
    let mut h = probe_tab();
    h.get_by_label("Probe input: off");
    h.state().be.shared.lock().unwrap().slots.insert("canned:probe_test".into(), json!({ "triggered": true, "pins": "P" }));
    h.get_by_label("Test circuit").click_accesskit();
    h.run_steps(2);
    h.get_by_label("Circuit closed – the plate works");
    let mut m = machine("Idle");
    m.status.pins = "P".into();
    set_status(&mut h, status(&m));
    h.get_by_label("Probe input: on");
}

#[test]
fn probe_shortcuts_open_and_start() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    patch_config(&mut h, json!({ "shortcuts": { "probe_start": "Ctrl+P", "probe_confirm": "Ctrl+Enter" } }));
    chord(&mut h, Modifiers::CTRL, Key::P);
    assert_eq!(h.state().tab(), Tab::Probe);
    h.get_by_label("Start probing");
    chord(&mut h, Modifiers::CTRL, Key::Enter);
    assert_eq!(last(&h, "probe"), json!({ "kind": "z" }));
}

#[test]
fn probe_pin_invert_is_a_firmware_checkbox() {
    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    h.state().be.shared.lock().unwrap().slots.insert(
        "settings".into(),
        json!([{ "key": 6, "value": "0", "name": "Invert probe pin", "unit": "", "kind": "bool", "group": "Probing" },
               { "key": 130, "value": "300", "name": "X max travel", "unit": "mm", "kind": "decimal", "group": "Limits" }]),
    );
    h.get_by_label("Firmware").click();
    h.run_steps(2);
    h.get_by_label("Invert probe pin on or off").click_accesskit();
    h.run_steps(2);
    h.get_by_label("Apply all").click();
    h.run_steps(2);
    assert_eq!(last(&h, "settings_set_many"), json!({ "values": { "6": "1" } }));
}
