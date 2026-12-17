//! Window tests: firmware settings page (sections, search, changed only,
//! typed inputs, apply all, leave prompt, snapshot reset, firmware reset,
//! section tools, calibration helpers) and preference backups.

mod common;
use common::*;
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{json, Value};
use xsender_core::state::{ConnState, MachineState};
use xsender_ui::app::Tab;

fn rows() -> Value {
    json!([
        { "key": 6, "value": "0", "name": "Invert probe pin", "unit": "", "kind": "bool", "group": "Probing", "changed": false },
        { "key": 10, "value": "1", "name": "Status report options", "unit": "", "kind": "bitfield", "group": "General", "options": ["Position in machine coordinate", "Buffer state"], "changed": false },
        { "key": 23, "value": "1", "name": "Homing direction invert", "unit": "", "kind": "axis_mask", "group": "Homing", "changed": false },
        { "key": 33, "value": "5000", "name": "Spindle PWM frequency", "unit": "Hz", "kind": "decimal", "group": "Spindle", "min": "0", "max": "100000", "changed": false },
        { "key": 395, "value": "0", "name": "Default spindle", "unit": "", "kind": "radio_buttons", "group": "Spindle", "options": ["PWM", "Huanyang VFD"], "changed": false },
        { "key": 112, "value": "1200", "name": "Z max rate", "unit": "mm/min", "kind": "decimal", "group": "Z-axis", "min": "0", "max": "10000", "changed": true, "snapshot": "1500.000" },
        { "key": 130, "value": "300", "name": "X max travel", "unit": "mm", "kind": "decimal", "group": "X-axis", "changed": false },
        { "key": 300, "value": "xsender", "name": "Hostname", "unit": "", "kind": "string", "group": "Networking", "changed": false },
        { "key": 301, "value": "192.168.5.1", "name": "IP address", "unit": "", "kind": "ipv4", "group": "Networking", "changed": false },
        { "key": 330, "value": "secret", "name": "Admin password", "unit": "", "kind": "password", "group": "Networking", "changed": false },
        { "key": 456, "value": "0", "name": "Aux out 0 port", "unit": "", "kind": "integer", "group": "Aux outputs", "changed": false },
        { "key": 20, "value": "1", "name": "Soft limits enable", "unit": "", "kind": "bool", "group": "Limits", "changed": false }
    ])
}

fn page(m: &MachineState) -> egui_kittest::Harness<'static, xsender_ui::app::App> {
    let mut h = harness(Tab::Settings, status(m));
    h.state().be.shared.lock().unwrap().slots.insert("settings".into(), rows());
    settings_page(&mut h, "Firmware");
    h
}

fn group(h: &mut egui_kittest::Harness<'static, xsender_ui::app::App>, g: &str) {
    h.get_by_label(g).click();
    h.run_steps(2);
}

#[test]
fn not_connected_shows_a_warning() {
    let mut m = machine("Idle");
    m.connection.state = ConnState::Disconnected;
    let h = page(&m);
    h.get_by_label("Not connected");
    h.get_by_label("Connect to a machine to see and change its firmware settings.");
}

#[test]
fn sections_search_and_changed_only() {
    let mut h = page(&machine("Idle"));
    group(&mut h, "Spindle");
    h.get_by_role_and_label(Role::TextInput, "Spindle PWM frequency");
    assert!(h.query_by_role_and_label(Role::TextInput, "X max travel").is_none());
    group(&mut h, "All");
    let f = h.get_by_role_and_label(Role::TextInput, "Find a setting");
    f.focus();
    f.type_text("travel");
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, "X max travel");
    assert!(h.query_by_role_and_label(Role::TextInput, "Hostname").is_none());
    h.get_by_role_and_label(Role::TextInput, "Find a setting").focus();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.key_press(egui::Key::Backspace);
    h.run_steps(2);
    h.get_by_label("Only changed").click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, "Z max rate");
    assert!(h.query_by_role_and_label(Role::TextInput, "X max travel").is_none());
}

#[test]
fn typed_inputs_hold_changes_until_applied() {
    let mut h = page(&machine("Idle"));
    h.get_by_label("Invert probe pin on or off").click_accesskit();
    h.run_steps(2);
    h.get_by_label("$10 Buffer state").click_accesskit();
    h.run_steps(2);
    h.get_by_label("$23 Y").click_accesskit();
    h.run_steps(2);
    group(&mut h, "Spindle");
    h.get_by_role_and_label(Role::ComboBox, "Default spindle").click();
    h.run_steps(2);
    h.get_by_label("Huanyang VFD").click();
    h.run_steps(2);
    // Numbers are checked against the firmware's limits.
    let pwm = h.get_by_role_and_label(Role::TextInput, "Spindle PWM frequency");
    pwm.focus();
    pwm.type_text("0000000");
    h.run_steps(2);
    h.get_by_label("must be 0 to 100000");
    assert!(calls(&h, "settings_set").is_empty() && calls(&h, "settings_set_many").is_empty(), "nothing sent yet");
    h.get_by_label("4 changes not applied");
    h.get_by_label("Apply all").click();
    h.run_steps(2);
    assert_eq!(last(&h, "settings_set_many"), json!({ "values": { "6": "1", "10": "3", "23": "3", "395": "1" } }));
}

#[test]
fn ip_and_password_inputs() {
    let mut h = page(&machine("Idle"));
    group(&mut h, "Networking");
    let ip = h.get_by_role_and_label(Role::TextInput, "IP address");
    ip.focus();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(Role::TextInput, "IP address").type_text("10.0.300");
    h.run_steps(2);
    h.get_by_label("not an IP address");
    assert!(h.query_by_label("secret").is_none(), "passwords are hidden");
}

#[test]
fn leaving_with_changes_asks_first() {
    let mut h = page(&machine("Idle"));
    h.get_by_label("Invert probe pin on or off").click_accesskit();
    h.run_steps(2);
    // The search waits while changes are not applied.
    assert!(h.get_by_role_and_label(Role::TextInput, "Search settings").accesskit_node().is_disabled());
    // So does the page picker: leaving asks first.
    settings_page(&mut h, "General");
    h.get_by_label("1 setting change is not applied");
    // Stay comes first and has the focus: Enter keeps the changes (UX-M12).
    assert!(h.get_by_label("Stay").is_focused());
    assert!(h.get_by_label("Stay").rect().min.x < h.get_by_label("Discard and leave").rect().min.x);
    h.get_by_label("Stay").click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::Tab, "Control").click();
    h.run_steps(2);
    h.get_by_label("1 setting change is not applied");
    h.get_by_label("Stay").click();
    h.run_steps(2);
    assert_eq!(h.state().tab(), Tab::Settings);
    h.get_by_role_and_label(Role::Tab, "Control").click();
    h.run_steps(2);
    h.get_by_label("Discard and leave").click();
    h.run_steps(2);
    assert_eq!(h.state().tab(), Tab::Control);
    assert!(calls(&h, "settings_set_many").is_empty());
}

#[test]
fn snapshot_reset_one_and_firmware_reset() {
    let mut h = page(&machine("Idle"));
    h.get_by_label("Reset $112 to the snapshot value 1500.000").click();
    h.run_steps(2);
    assert_eq!(last(&h, "settings_reset"), json!({ "key": 112 }));
    h.get_by_label("New snapshot").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "settings_snapshot").len(), 1);
    h.get_by_label("Restore firmware defaults…").click();
    h.run_steps(2);
    h.get_by_label("Keep my settings").click();
    h.run_steps(2);
    assert!(calls(&h, "settings_restore_defaults").is_empty());
    h.get_by_label("Restore firmware defaults…").click();
    h.run_steps(2);
    // Plan D4: "automatic snapshot before restore or import".
    h.state().be.shared.lock().unwrap().slots.insert("canned:settings_snapshot".into(), json!({ "saved": 12 }));
    h.get_by_label("Restore defaults").click();
    h.run_steps(3);
    assert_eq!(calls(&h, "settings_snapshot").len(), 2);
    assert_eq!(calls(&h, "settings_restore_defaults").len(), 1);
}

#[test]
fn section_tools_test_spindle_outputs_limits_and_axes() {
    let mut m = machine("Idle");
    m.status.pins = "X".into();
    let mut h = page(&m);
    group(&mut h, "Spindle");
    h.get_by_label("Test CW").click();
    h.run_steps(2);
    assert_eq!(last(&h, "spindle")["state"], json!("cw"));
    h.get_by_label("Test stop").click();
    h.run_steps(2);
    assert_eq!(last(&h, "spindle"), json!({ "state": "off" }));
    let mut lm = m.clone();
    lm.settings.insert(32, "1".into());
    set_status(&mut h, status(&lm));
    h.get_by_label("Test laser").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "laser_test").len(), 1);
    set_status(&mut h, status(&m));
    group(&mut h, "Aux outputs");
    h.get_by_role_and_label(Role::TextInput, "Aux out 0 port");
    h.get_by_label("Limits").click();
    h.run_steps(2);
    h.get_by_label("X pressed");
    h.get_by_label("Y free");
    group(&mut h, "X-axis");
    // A stray drag does not change how far the test jog moves (UX N-L5).
    drag_field(&mut h, "move");
    h.get_by_label("Test jog X+").click();
    h.run_steps(2);
    assert_eq!(last(&h, "jog"), json!({ "feed": 500.0, "x": 10.0 }));
}

#[test]
fn coolant_section_tests_the_outputs() {
    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    h.state().be.shared.lock().unwrap().slots.insert("settings".into(), json!([{ "key": 72, "value": "0", "name": "Coolant invert", "kind": "bitfield", "group": "Coolant", "options": ["Flood", "Mist"], "changed": false }]));
    settings_page(&mut h, "Firmware");
    group(&mut h, "Coolant");
    h.get_by_label("Test flood").click();
    h.run_steps(2);
    assert_eq!(last(&h, "coolant"), json!({ "flood": true }));
    h.get_by_label("Outputs off").click();
    h.run_steps(2);
    assert_eq!(last(&h, "coolant"), json!({ "flood": false, "mist": false }));
}

/// A machine in the middle of its travel: the calibration moves check the
/// room to the travel limit first ("room to the travel limit checked
/// before the move", plan item D2), and at machine zero X+ has none.
fn mid_travel() -> MachineState {
    let mut m = machine("Idle");
    m.status.mpos = [-150.0, -150.0, -50.0];
    m
}

#[test]
fn movement_tuning_helper() {
    // Plan item D2: "Calibration as in-panel numbered steps (no floating
    // windows); each move one-shot with Redo; direction chosen" – the move
    // reads "Move X+ 100 mm" and the field "Measured distance".
    let mut h = page(&mid_travel());
    group(&mut h, "X-axis");
    h.get_by_label("Movement tuning…").click();
    h.run_steps(2);
    h.get_by_label("Helper jog X+").click();
    h.run_steps(2);
    assert_eq!(last(&h, "jog"), json!({ "feed": 1000.0, "x": 1.0 }));
    // A helper move counts once its jog answered, and waits for a status
    // report newer than the last jog's answer (fix card F2).
    h.state().be.shared.lock().unwrap().slots.insert("canned:jog".into(), json!({ "moved": true, "clamped_to_limits": false }));
    let mut later = mid_travel();
    later.status.seq = 1;
    set_status(&mut h, status(&later));
    h.get_by_label("Move X+ 100 mm").click();
    h.run_steps(2);
    assert_eq!(last(&h, "jog"), json!({ "feed": 1000.0, "x": 100.0 }));
    h.get_by_label("Measured distance").set_value_accesskit(99.5);
    h.run_steps(2);
    h.state().be.shared.lock().unwrap().slots.insert("canned:calibrate_steps".into(), json!({ "current": 250.0, "new": 251.256, "applied": false }));
    h.get_by_label("Work it out").click();
    h.run_steps(2);
    assert_eq!(last(&h, "calibrate_steps"), json!({ "axis": "X", "commanded_mm": 100.0, "measured_mm": 99.5 }));
    h.get_by_label("Steps per mm: now 250.0, should be 251.256");
    h.state().be.shared.lock().unwrap().slots.insert("canned:calibrate_steps".into(), json!({ "current": 250.0, "new": 251.256, "applied": true }));
    h.get_by_label("Save new steps per mm").click();
    h.run_steps(2);
    assert_eq!(last(&h, "calibrate_steps")["apply"], json!(true));
    h.get_by_label("Saved in the firmware.");
}

#[test]
fn xy_squaring_helper() {
    // Plan item D2: "room to the travel limit checked before the move" –
    // the machine starts mid-travel, so the corners have room.
    let mut h = page(&mid_travel());
    group(&mut h, "X-axis");
    h.get_by_label("XY squaring…").click();
    h.run_steps(2);
    h.get_by_label("Mark point 1 now.");
    // A corner counts once its jog answered; the next waits for a newer
    // status report (fix card F2).
    h.state().be.shared.lock().unwrap().slots.insert("canned:jog".into(), json!({ "moved": true, "clamped_to_limits": false }));
    h.get_by_label("Move to point 2").click();
    h.run_steps(2);
    assert_eq!(last(&h, "jog"), json!({ "x": 100.0, "y": 0.0, "feed": 1500.0 }));
    let mut later = mid_travel();
    later.status.seq = 1;
    set_status(&mut h, status(&later));
    h.get_by_label("Move to point 3").click();
    h.run_steps(2);
    assert_eq!(last(&h, "jog"), json!({ "x": 0.0, "y": 100.0, "feed": 1500.0 }));
    h.get_by_label("Diagonal 1 → 3").set_value_accesskit(141.6);
    h.run_steps(2);
    h.state().be.shared.lock().unwrap().slots.insert("canned:squaring_calc".into(), json!({ "skew_degrees": 0.1, "y_gantry_offset_mm_over_height": 0.17, "square": true, "advice": "Within 0.5 mm: square enough for most work." }));
    h.get_by_label("Check squareness").click();
    h.run_steps(2);
    assert_eq!(last(&h, "squaring_calc")["diagonal_a"], json!(141.6));
    h.get_by_label("Off by 0.100° (0.17 mm over the height)");
}

#[test]
fn backup_schedule_and_preference_reset() {
    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    // Plan D4: "\"Back up firmware settings\" moved here from General".
    settings_page(&mut h, "Firmware");
    h.get_by_label("Weekly").scroll_to_me();
    h.run_steps(3);
    h.get_by_label("Weekly").click();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "settings_backup": "weekly" } }));
    settings_page(&mut h, "General");
    h.get_by_label("Export preferences…");
    h.get_by_label("Import preferences…");
    h.get_by_label("Reset preferences…").click_accesskit();
    h.run_steps(2);
    h.get_by_label("Yes, reset preferences").click_accesskit();
    h.run_steps(2);
    assert_eq!(calls(&h, "config_reset").len(), 1);
}

#[test]
fn firmware_rows_and_section_tools_fit_the_card() {
    let mut h = page(&machine("Idle"));
    for g in ["All", "Spindle", "X-axis", "Z-axis", "Networking", "Limits", "Homing"] {
        group(&mut h, g);
        let clipped = clipped_controls(&h);
        assert!(clipped.is_empty(), "{g}: controls past the card edge: {clipped:#?}");
    }
}

fn type_search(h: &mut egui_kittest::Harness<'static, xsender_ui::app::App>, text: &str) {
    let f = h.get_by_role_and_label(Role::TextInput, "Search settings");
    f.focus();
    f.type_text(text);
    h.run_steps(3);
}

#[test]
fn search_filters_rows_across_pages() {
    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    type_search(&mut h, "safe height");
    h.get_by_label("Safe height");
    h.get_by_label("MACHINE");
    // Rows of other pages and other rows of the same page are hidden.
    for gone in ["Units", "Reconnect to the last machine on start", "Keep motors powered when idle", "Block runs that leave the machine travel", "Play sounds"] {
        assert!(h.query_by_label(gone).is_none(), "{gone} should be filtered out");
    }
    h.get_by_role_and_label(Role::SpinButton, "Safe height").set_value_accesskit(8.0);
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "safe_height": 8.0 } }));
    // Clearing the search brings the page back.
    h.get_by_label("Clear search").click();
    h.run_steps(3);
    h.get_by_label("Block runs that leave the machine travel");
}

#[test]
fn search_without_matches_says_so_and_links_the_firmware_finder() {
    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    h.state().be.shared.lock().unwrap().slots.insert("settings".into(), rows());
    type_search(&mut h, "max travel");
    h.get_by_label("No settings match \u{201c}max travel\u{201d}.");
    h.get_by_label("Search the firmware settings").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::TextInput, "X max travel");
    assert!(h.query_by_role_and_label(Role::TextInput, "Hostname").is_none());
}

#[test]
fn turning_off_the_travel_check_asks_first() {
    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    let rule = "Block runs that leave the machine travel";
    h.get_by_label("Before a run starts, the program is checked against the machine's travel. A program that goes past it does not start.");
    h.get_by_label(rule).click();
    h.run_steps(2);
    assert!(calls(&h, "policy_set").is_empty(), "nothing changes before the confirm");
    h.get_by_label("Runs may crash into the frame. Turn off?");
    h.get_by_label("Keep on").click();
    h.run_steps(2);
    assert!(calls(&h, "policy_set").is_empty());
    assert!(h.query_by_label("Runs may crash into the frame. Turn off?").is_none());
    h.get_by_label(rule).click();
    h.run_steps(2);
    h.get_by_label("Turn off").click();
    h.run_steps(2);
    assert_eq!(last(&h, "policy_set")["policy"]["block_out_of_bounds"], json!(false));
    // Turning a rule back on needs no confirm.
    let mut st = status(&machine("Idle"));
    st["policy"]["block_out_of_bounds"] = json!(false);
    set_status(&mut h, st);
    clear(&h);
    h.get_by_label(rule).click();
    h.run_steps(2);
    assert_eq!(last(&h, "policy_set")["policy"]["block_out_of_bounds"], json!(true));
}

#[test]
fn rules_that_are_off_show_in_the_status_bar() {
    let mut st = status(&machine("Idle"));
    st["policy"]["block_out_of_bounds"] = json!(false);
    let mut h = harness(Tab::Control, st);
    patch_config(&mut h, json!({ "jog": { "clamp_to_limits": false } }));
    h.get_by_label("Safety rules off: travel check, jog limits. Open Safety settings").click();
    h.run_steps(3);
    assert_eq!(h.state().tab(), Tab::Settings);
    h.get_by_label("Block runs that leave the machine travel");
}

#[test]
fn wide_card_lists_the_pages_down_the_side() {
    // The stacked layout's machine card is wide enough for the side list.
    let mut h = harness_sized(Tab::Settings, status(&machine("Idle")), 800.0, 900.0);
    assert!(h.query_by_role_and_label(Role::ComboBox, "Settings page").is_none());
    h.get_by_label("Notifications").click();
    h.run_steps(3);
    h.get_by_label("Play sounds");
}

#[test]
fn firmware_writes_and_section_tests_wait_for_a_quiet_machine() {
    // A job runs (UX-11, M11): nothing that writes the firmware or moves the
    // machine is offered.
    let mut m = machine("Run");
    m.job.state = xsender_core::state::JobState::Running;
    let mut h = page(&m);
    for b in ["Reset $112 to the snapshot value 1500.000", "Restore firmware defaults…"] {
        assert!(h.get_by_label(b).accesskit_node().is_disabled(), "{b} waits for the job");
    }
    h.get_by_label("Invert probe pin on or off").click_accesskit();
    h.run_steps(2);
    assert!(h.get_by_label("Apply all").accesskit_node().is_disabled(), "Apply all waits for the job");
    clear(&h);
    h.get_by_label("Apply all").click();
    h.run_steps(2);
    assert!(calls(&h, "settings_set_many").is_empty());
    group(&mut h, "Spindle");
    assert!(h.get_by_label("Test CW").accesskit_node().is_disabled());
    group(&mut h, "X-axis");
    for b in ["Test jog X+", "Movement tuning…", "XY squaring…"] {
        assert!(h.get_by_label(b).accesskit_node().is_disabled(), "{b} waits for the job");
    }
}

#[test]
fn helper_moves_wait_while_the_machine_is_busy() {
    // Plan item D2: the move reads "Move X+ 100 mm" ("direction chosen"),
    // and it checks the room first, so the machine starts mid-travel.
    let mut h = page(&mid_travel());
    group(&mut h, "X-axis");
    h.get_by_label("Movement tuning…").click();
    h.run_steps(2);
    // An agent homes the machine while the helper is open: its moves wait.
    let mut homing = mid_travel();
    homing.status.state = "Home".into();
    set_status(&mut h, status(&homing));
    for b in ["Helper jog X+", "Move X+ 100 mm"] {
        assert!(h.get_by_label(b).accesskit_node().is_disabled(), "{b} waits while the machine moves");
    }
    clear(&h);
    h.get_by_label("Move X+ 100 mm").click();
    h.run_steps(2);
    assert!(calls(&h, "jog").is_empty());
}
