//! Window tests: xsender's own settings, now split over the Settings pages
//! (General, Safety, Machine, Jogging, Spindle and coolant, Tool change, Jobs
//! and files, Notifications, Keyboard).

mod common;
use common::*;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use xsender_ui::app::Tab;

type H = egui_kittest::Harness<'static, xsender_ui::app::App>;

fn page(p: &str) -> H {
    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    settings_page(&mut h, p);
    h
}

/// Every label of the old "xsender" page, the old Safety page and the Info
/// tab's motor setting, with the page it lives on now.
const MOVED: &[(&str, &str)] = &[
    ("Safety", "Ask me before an agent moves the machine"),
    ("Safety", "Require homing before a run"),
    ("Safety", "Block runs that leave the machine travel"),
    ("Safety", "Stop jogs at the machine travel"),
    ("Safety", "Ask before setting work zero"),
    ("Machine", "Safe height"),
    ("Machine", "Show the Rotary page in Tools"),
    ("Machine", "Keep motors powered when idle"),
    ("General", "Decimals"),
    ("General", "Look"),
    ("General", "Size"),
    ("General", "Density"),
    ("General", "3D background"),
    ("General", "Layout"),
    ("General", "Ask before closing the window"),
    ("General", "Keep the screen awake while a job runs"),
    ("General", "Reduce motion"),
    ("General", "Screen reader: announce progress every"),
    ("General", "Reconnect to the last machine on start"),
    ("General", "If the board does not say, assume"),
    ("General", "Write controller traffic to a log file"),
    // Plan D4: "\"Back up firmware settings\" moved here from General".
    ("Firmware", "Back up firmware settings"),
    ("General", "Export preferences…"),
    ("General", "Import preferences…"),
    ("General", "Reset preferences…"),
    ("Jogging", "Hold to jog continuously after"),
    ("Jogging", "Touch preset"),
    ("Spindle and coolant", "Show the spindle or laser panel"),
    ("Spindle and coolant", "Show the coolant panel"),
    ("Spindle and coolant", "Set spindle speed with a slider"),
    ("Spindle and coolant", "Wait after spindle start"),
    ("Spindle and coolant", "Laser offset from the spindle"),
    ("Spindle and coolant", "Laser on during outline"),
    ("Tool change", "Also send M6 to the controller as it is"),
    ("Tool change", "Flexible re-zero"),
    ("Jobs and files", "Watch folder"),
    ("Jobs and files", "Test every file in check mode when it loads"),
    ("Jobs and files", "Let M2/M30 switch back to G54 at job end"),
    ("Jobs and files", "Job automations"),
    ("Notifications", "Pop-up messages"),
    ("Notifications", "Show messages for"),
    ("Notifications", "Play sounds"),
    ("Keyboard", "Shortcuts on"),
];

#[test]
fn every_old_settings_label_is_on_its_new_page() {
    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    for (p, label) in MOVED {
        settings_page(&mut h, p);
        assert!(h.query_by_label(label).is_some(), "`{label}` not found on Settings › {p}");
    }
}

#[test]
fn general_options_are_saved() {
    let mut h = page("General");
    assert!(h.query_by_label("inch").is_none() && h.query_by_label("Units").is_none(), "mm only");
    for (label, key) in [("Reconnect to the last machine on start", "auto_reconnect"), ("Write controller traffic to a log file", "trace_log")] {
        h.get_by_label(label).click_accesskit();
        h.run_steps(2);
        assert_eq!(last(&h, "config_set"), json!({ "patch": { key: true } }), "{label}");
    }
    h.get_by_label("grblHAL").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "fallback_firmware": "grbl_hal" } }));
    h.get_by_role_and_label(Role::SpinButton, "Decimals").set_value_accesskit(2.0);
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "dro_decimals": 2 } }));

    let mut h = page("Jobs and files");
    h.get_by_label("Let M2/M30 switch back to G54 at job end").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "revert_wcs_at_end": true } }));
}

#[test]
fn safety_rules_turn_on_at_once_and_off_after_a_confirm() {
    let mut h = page("Safety");
    // Off by default: turning it on needs no confirm.
    h.get_by_label("Ask before setting work zero").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "confirm_zero": true } }));
    // On by default: turning it off asks first.
    clear(&h);
    h.get_by_label("Stop jogs at the machine travel").click_accesskit();
    h.run_steps(2);
    assert!(calls(&h, "config_set").is_empty(), "nothing saved before the confirm");
    h.get_by_label("Jogs may run into the end stops. Turn off?");
    h.get_by_label("Turn off").click();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "jog": { "clamp_to_limits": false } } }));
}

#[test]
fn machine_safe_height_and_jog_presets_are_saved() {
    let mut h = page("Machine");
    h.get_by_role_and_label(Role::SpinButton, "Safe height").set_value_accesskit(10.0);
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "safe_height": 10.0 } }));

    let mut h = page("Jogging");
    h.get_by_role_and_label(Role::SpinButton, "Hold to jog continuously after").set_value_accesskit(400.0);
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "jog_hold_ms": 400 } }));
    h.get_by_label("Rapid XY step").set_value_accesskit(25.0);
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "jog": { "rapid": { "xy": 25.0 } } } }));
    h.get_by_label("Precise feed").set_value_accesskit(300.0);
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "jog": { "precise": { "feed": 300.0 } } } }));
}

#[test]
fn settings_pages_fit_the_card() {
    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    for p in xsender_ui::app::SETTINGS_PAGES {
        settings_page(&mut h, p);
        let clipped = clipped_controls(&h);
        assert!(clipped.is_empty(), "{p}: controls past the card edge: {clipped:#?}");
    }
}
