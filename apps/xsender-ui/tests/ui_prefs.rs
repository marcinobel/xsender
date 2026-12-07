//! Window tests: the "xsender" settings page.

mod common;
use common::*;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use xsender_ui::app::Tab;

fn page() -> egui_kittest::Harness<'static, xsender_ui::app::App> {
    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    // The wordmark also reads "xsender"; the page tab is the button.
    h.get_by_role_and_label(egui::accesskit::Role::Button, "xsender").click();
    h.run_steps(2);
    h
}

#[test]
fn display_and_safety_options_are_saved() {
    let mut h = page();
    h.get_by_label("inch").click();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "units": "inch" } }));
    for (label, key) in [
        ("Ask before setting work zero", "confirm_zero"),
        ("Let M2/M30 switch back to G54 at job end", "revert_wcs_at_end"),
        ("Reconnect to the last machine on start", "auto_reconnect"),
        ("Write controller traffic to a log file", "trace_log"),
    ] {
        h.get_by_label(label).click_accesskit();
        h.run_steps(2);
        assert_eq!(last(&h, "config_set"), json!({ "patch": { key: true } }), "{label}");
    }
    h.get_by_label("Stop jogs at the machine travel").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "jog": { "clamp_to_limits": false } } }));
    h.get_by_label("grblHAL").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "fallback_firmware": "grbl_hal" } }));
}

#[test]
fn numbers_decimals_safe_height_and_presets_are_saved() {
    let mut h = page();
    let drags: Vec<_> = h.get_all_by_role(egui::accesskit::Role::SpinButton).collect();
    // Decimals, safe height, hold delay, then 3 presets × 4 values.
    assert!(drags.len() >= 15, "{}", drags.len());
    drop(drags);
    let set = |h: &mut egui_kittest::Harness<'static, xsender_ui::app::App>, i: usize, v: f64| {
        h.get_all_by_role(egui::accesskit::Role::SpinButton).nth(i).unwrap().set_value_accesskit(v);
        h.run_steps(2);
    };
    set(&mut h, 0, 2.0);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "dro_decimals": 2 } }));
    set(&mut h, 1, 10.0);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "safe_height": 10.0 } }));
    set(&mut h, 2, 400.0);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "jog_hold_ms": 400 } }));
    // Rapid XY step.
    set(&mut h, 3, 25.0);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "jog": { "rapid": { "xy": 25.0 } } } }));
    // Precise feed (last cell).
    set(&mut h, 14, 300.0);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "jog": { "precise": { "feed": 300.0 } } } }));
}
