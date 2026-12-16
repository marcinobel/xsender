//! Window tests for plan stream S6 (`docs/ui-plan-2026-12-16.md`): Reset
//! preferences (A3), the firmware page (D4), the Settings and Info pages
//! (D6; the tab name waits for the owner), maintenance undo (D7), the power
//! dialogs (F6) and the About page (F7).

mod common;
use common::*;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use serde_json::{json, Value};
use xsender_core::state::ConnState;
use xsender_ui::app::{App, Tab};

type H = egui_kittest::Harness<'static, App>;

/// The one node named `label` inside the machine panel.
fn in_panel(h: &H, label: &str) -> egui::Rect {
    let panel = rect_of(h, "Machine panel");
    let all: Vec<egui::Rect> = h.query_all_by_label(label).map(|n| n.rect()).collect();
    let inside: Vec<egui::Rect> = all.iter().copied().filter(|r| panel.expand(0.5).contains_rect(*r)).collect();
    assert_eq!(inside.len(), 1, "one `{label}` wholly inside the machine panel {panel:?}; all of them: {all:?}");
    inside[0]
}

fn assert_inside_panel(h: &H, label: &str) {
    let panel = rect_of(h, "Machine panel");
    let r = in_panel(h, label);
    assert!(panel.contains_rect(r), "`{label}` {r:?} is inside the machine panel {panel:?}");
}

// ---------------------------------------------------------------- A3

fn reset_confirm() -> H {
    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    settings_page(&mut h, "General");
    reveal(&mut h, "Reset preferences…");
    h.get_by_label("Reset preferences…").click();
    h.run_steps(8);
    h
}

#[test]
fn reset_confirm_lists_kept_and_reset() {
    let mut h = reset_confirm();
    h.get_by_label("Reset the window's look, notifications and keyboard?");
    h.get_by_label("Goes back to the defaults:");
    for item in xsender_core::config::PREFERENCES_RESET {
        h.get_by_label(&format!("• {item}"));
    }
    h.get_by_label("Stays as it is:");
    for item in xsender_core::config::PREFERENCES_KEPT {
        h.get_by_label(&format!("• {item}"));
    }
    h.get_by_label("A copy of the preferences is saved in the xsender folder first.");
    assert!(calls(&h, "config_reset").is_empty(), "nothing before the answer");
    // Cancel sends nothing and closes.
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert!(calls(&h, "config_reset").is_empty());
    assert!(h.query_by_label("Yes, reset preferences").is_none());
    // Yes resets once, and says where the copy went.
    h.state().be.shared.lock().unwrap().slots.insert("canned:config_reset".into(), serde_json::to_value(test_config()).unwrap());
    reveal(&mut h, "Reset preferences…");
    h.get_by_label("Reset preferences…").click();
    h.run_steps(4);
    h.get_by_label("Yes, reset preferences").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "config_reset"), vec![json!({})]);
    let toasts: Vec<String> = h.state().be.shared.lock().unwrap().toasts.iter().map(|t| t.text.clone()).collect();
    assert!(toasts.contains(&"Preferences reset. The old ones are saved in the xsender folder (config-before-reset-…).".to_string()), "{toasts:?}");
}

#[test]
fn reset_confirm_in_view() {
    let h = reset_confirm();
    assert_inside_panel(&h, "Yes, reset preferences");
    assert_inside_panel(&h, "Reset the window's look, notifications and keyboard?");
}

// ---------------------------------------------------------------- D4

fn fw_rows() -> Value {
    json!([
        { "key": 0, "value": "10", "name": "Step pulse time", "unit": "µs", "kind": "decimal", "group": "Stepper", "changed": false, "help": "Length of each step pulse." },
        { "key": 33, "value": "5000", "name": "Spindle PWM frequency", "unit": "Hz", "kind": "decimal", "group": "Spindle", "min": "0", "max": "100000", "changed": false, "help": "How often the spindle PWM signal switches." },
        { "key": 112, "value": "1200", "name": "Z max rate", "unit": "mm/min", "kind": "decimal", "group": "Z-axis", "changed": true, "snapshot": "1500.000", "help": "Fastest Z move." },
        { "key": 130, "value": "300", "name": "X max travel", "unit": "mm", "kind": "decimal", "group": "X-axis", "changed": false, "help": "" },
        { "key": 20, "value": "1", "name": "Soft limits enable", "unit": "", "kind": "bool", "group": "Limits", "changed": false, "help": "Refuse moves past the travel." }
    ])
}

fn firmware(m: &xsender_core::state::MachineState) -> H {
    let mut h = harness(Tab::Settings, status(m));
    h.state().be.shared.lock().unwrap().slots.insert("settings".into(), fw_rows());
    settings_page(&mut h, "Firmware");
    h
}

#[test]
fn firmware_units_inside_field() {
    let h = firmware(&machine("Idle"));
    for (name, unit) in [("Step pulse time", "µs"), ("Spindle PWM frequency", "Hz"), ("Z max rate", "mm/min"), ("X max travel", "mm")] {
        let input = h.get_by_role_and_label(Role::TextInput, name).rect();
        let u = in_panel(&h, unit);
        assert!((u.center().y - input.center().y).abs() <= 2.0, "{name}: the unit {u:?} sits on the field's line {input:?}");
        let gap = u.min.x - input.max.x;
        assert!((0.0..=8.0).contains(&gap), "{name}: the unit starts right after the number, inside the field (gap {gap})");
    }
    // The value column lines up.
    let xs: Vec<f32> = ["Step pulse time", "Spindle PWM frequency", "Z max rate", "X max travel"].iter().map(|n| h.get_by_role_and_label(Role::TextInput, n).rect().min.x).collect();
    assert!(xs.iter().all(|x| (x - xs[0]).abs() < 0.5), "value column: {xs:?}");
}

#[test]
fn firmware_row_has_explanation() {
    let mut h = firmware(&machine("Idle"));
    assert!(h.query_by_label("How often the spindle PWM signal switches.").is_none(), "folded at first");
    h.get_by_role_and_label(Role::Button, "About $33").click();
    h.run_steps(2);
    let help = in_panel(&h, "How often the spindle PWM signal switches.");
    assert!(help.min.y > h.get_by_role_and_label(Role::TextInput, "Spindle PWM frequency").rect().max.y, "under its row");
    h.get_by_role_and_label(Role::Button, "About $33").click();
    h.run_steps(2);
    assert!(h.query_by_label("How often the spindle PWM signal switches.").is_none(), "folds again");
    // A setting without help has nothing to unfold.
    assert!(h.query_by_label("About $130").is_none());
    h.get_by_label("About $20");
}

#[test]
fn backup_schedule_on_firmware_page() {
    let mut h = firmware(&machine("Idle"));
    h.get_by_label("Back up firmware settings");
    reveal(&mut h, "Weekly");
    h.get_by_label("Weekly").click();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "settings_backup": "weekly" } }));
    // Not on General any more.
    settings_page(&mut h, "General");
    assert!(h.query_by_label("Back up firmware settings").is_none());
    // A schedule is an xsender setting: it can be set while not connected.
    let mut off = machine("Idle");
    off.connection.state = ConnState::Disconnected;
    let h = firmware(&off);
    h.get_by_label("Not connected");
    h.get_by_label("Back up firmware settings");
}

fn restore_confirm() -> H {
    let mut h = firmware(&machine("Idle"));
    h.get_by_label("Restore firmware defaults…").click();
    h.run_steps(2);
    h
}

#[test]
fn restore_confirm_offers_export() {
    let h = firmware(&machine("Idle"));
    assert!(h.query_by_label("Export first…").is_none(), "only inside the confirm");
    let h = restore_confirm();
    h.get_by_label("Restore every firmware setting to its default?");
    h.get_by_label("xsender takes a snapshot first: afterwards each changed setting has a Reset button that puts its old value back.");
    let keep = h.get_by_label("Keep my settings").rect();
    let export = h.get_by_role_and_label(Role::Button, "Export first…").rect();
    let restore = h.get_by_label("Restore defaults").rect();
    // Reading order: Keep, Export first, then Restore on a line of its own.
    assert!((keep.center().y - export.center().y).abs() < 1.0 && keep.min.x < export.min.x, "Keep, then Export first: {keep:?} {export:?}");
    assert!(restore.min.y >= export.max.y, "Restore comes after, apart: {restore:?}");
}

#[test]
fn restore_takes_snapshot_first() {
    let mut h = restore_confirm();
    h.state().be.shared.lock().unwrap().slots.insert("canned:settings_snapshot".into(), json!({ "saved": 5 }));
    clear(&h);
    h.get_by_label("Restore defaults").click();
    h.run_steps(3);
    let ops: Vec<String> = recorded(&h).into_iter().map(|(o, _)| o).filter(|o| o.starts_with("settings_")).collect();
    assert_eq!(ops, vec!["settings_snapshot", "settings_restore_defaults"]);
    // Sent once only.
    h.run_steps(4);
    assert_eq!(calls(&h, "settings_restore_defaults").len(), 1);
}

#[test]
fn restore_not_sent_when_the_snapshot_fails() {
    // No answer to the snapshot: in the offline window that is a failed call.
    let mut h = restore_confirm();
    clear(&h);
    h.get_by_label("Restore defaults").click();
    h.run_steps(4);
    assert_eq!(calls(&h, "settings_snapshot").len(), 1);
    assert!(calls(&h, "settings_restore_defaults").is_empty(), "no snapshot, no restore");
    let toasts: Vec<(String, bool)> = h.state().be.shared.lock().unwrap().toasts.iter().map(|t| (t.text.clone(), t.error)).collect();
    assert!(toasts.contains(&("Firmware defaults not restored: the snapshot of the settings failed.".to_string(), true)), "{toasts:?}");
}

// ---------------------------------------------------------------- D6

#[test]
fn settings_picker_has_three_headings() {
    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    h.get_by_role_and_label(Role::ComboBox, "Settings page").click();
    h.run_steps(2);
    let y = |label: &str| -> f32 {
        let all: Vec<_> = h.get_all_by_label(label).collect();
        all.last().unwrap_or_else(|| panic!("no `{label}`")).rect().center().y
    };
    let order = ["MACHINE", "Safety", "Machine", "Tool change", "Spindle and coolant", "Firmware", "WORK", "Jogging", "Jobs and files", "Keyboard", "APP", "General", "Notifications"];
    let ys: Vec<f32> = order.iter().map(|l| y(l)).collect();
    for (i, w) in ys.windows(2).enumerate() {
        assert!(w[0] < w[1], "`{}` comes before `{}`: {ys:?}", order[i], order[i + 1]);
    }
    // Headings only group the pages: every page is still listed once.
    assert_eq!(xsender_ui::app::SETTINGS_PAGES.len(), 10);
    for p in xsender_ui::app::SETTINGS_PAGES {
        assert_eq!(order.iter().filter(|o| **o == p).count(), 1, "`{p}` listed once");
    }
}

fn info(page: &str) -> H {
    let mut h = harness(Tab::Info, status(&machine("Idle")));
    {
        let mut s = h.state().be.shared.lock().unwrap();
        s.slots.insert("canned:stats".into(), json!({ "jobs": 4, "completed": 3, "cancelled_or_failed": 1, "cutting_seconds": 7500.0, "average_seconds": 1875.0, "longest_seconds": 4000.0, "alarms": 2, "per_machine": [] }));
        s.slots.insert("canned:machine_summary".into(), json!({ "axes": "XYZ", "travel_mm": [300.0, 300.0, 80.0], "soft_limits": true, "hard_limits": false, "homing": true, "home_corner": "back right", "report_inches": false }));
        s.slots.insert("canned:history".into(), json!([
            { "at": 1765000000, "kind": "job", "name": "sign.nc", "state": "completed", "seconds": 600.0, "machine": "m" },
            { "at": 1765000100, "kind": "alarm", "name": "ALARM:2 Soft limit", "state": "alarm", "seconds": 0.0, "machine": "m" }
        ]));
        s.slots.insert("canned:maintenance_list".into(), maintenance_list());
    }
    // Plan E5b: "Tools, Info and Settings page switches use `ui_kit::subnav`".
    h.get_by_role_and_label(Role::TabList, "Info pages").get_by_role_and_label(Role::Tab, page).click();
    h.run_steps(4);
    h
}

#[test]
fn info_jobs_page_has_summary_and_list() {
    let h = info("Jobs");
    for p in ["Statistics", "History"] {
        assert!(h.query_by_role_and_label(Role::Button, p).is_none(), "no `{p}` page any more");
    }
    let summary = h.get_by_label("3 finished · 1 stopped or failed").rect();
    h.get_by_label("31 min 15 s");
    let job = h.get_by_label("sign.nc").rect();
    h.get_by_label("ALARM:2 Soft limit");
    assert!(summary.max.y < job.min.y, "summary on top, list below");
    // The machine's setup is not a job statistic.
    assert!(h.query_by_label("back right").is_none());
}

#[test]
fn info_machine_page_shows_the_machine_setup() {
    let h = info("Overview");
    h.get_by_label("300 × 300 × 80 mm");
    h.get_by_label("back right");
    // Under the controller's own details.
    assert!(h.get_by_label("Firmware").rect().max.y < h.get_by_label("Home corner").rect().min.y);
}

// ---------------------------------------------------------------- D7

fn maintenance_list() -> Value {
    json!([
        { "task": { "name": "Grease rails", "description": "Lithium grease", "interval_hours": 10.0, "hours_since_reset": 12.0 }, "due": true },
        { "task": { "name": "Check belts", "description": "", "interval_hours": 50.0, "hours_since_reset": 5.0 }, "due": false }
    ])
}

fn tasks() -> Value {
    Value::Array(maintenance_list().as_array().unwrap().iter().map(|t| t["task"].clone()).collect())
}

#[test]
fn maintenance_delete_can_be_undone() {
    let mut h = info("Maintenance");
    h.get_by_label("Delete task Grease rails").click();
    h.run_steps(2);
    assert_eq!(last(&h, "maintenance_set")["tasks"], json!([tasks()[1]]));
    h.get_by_label("Task deleted: Grease rails");
    clear(&h);
    h.get_by_role_and_label(Role::Button, "Undo").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "maintenance_set"), vec![json!({ "tasks": tasks() })], "the list as it was, in its order");
    assert!(h.query_by_label("Task deleted: Grease rails").is_none(), "the undo is used up");
}

#[test]
fn maintenance_done_can_be_undone() {
    let mut h = info("Maintenance");
    h.get_by_label("Done: Grease rails").click();
    h.run_steps(2);
    assert_eq!(last(&h, "maintenance_reset"), json!({ "name": "Grease rails" }));
    h.get_by_label("Marked done: Grease rails");
    clear(&h);
    h.get_by_role_and_label(Role::Button, "Undo").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "maintenance_set"), vec![json!({ "tasks": tasks() })], "12.0 h counted again");
    assert!(calls(&h, "maintenance_reset").is_empty());
}

#[test]
fn maintenance_delete_on_the_task_row() {
    let h = info("Maintenance");
    for name in ["Grease rails", "Check belts"] {
        let done = h.get_by_label(&format!("Done: {name}")).rect();
        let delete = h.get_by_label(&format!("Delete task {name}")).rect();
        assert!((done.center().y - delete.center().y).abs() <= 1.0, "{name}: Delete {delete:?} on Done's row {done:?}");
    }
}

// ---------------------------------------------------------------- F6, F7

#[test]
fn power_dialogs_name_what_the_safe_choice_keeps() {
    let mut m = machine("Idle");
    m.connection.firmware = Some(xsender_core::protocol::Firmware::GrblHal);
    let mut h = harness(Tab::Info, status(&m));
    for (b, safe, op) in [("Reboot", "Don't restart", "reboot"), ("Sleep", "Stay awake", "sleep")] {
        h.get_by_label(b).click_accesskit();
        h.run_steps(2);
        assert!(h.query_by_label("Keep running").is_none(), "{b}");
        h.get_by_label(safe).click();
        h.run_steps(2);
        assert!(calls(&h, op).is_empty(), "{safe} sends nothing");
    }
}

#[test]
fn about_text_wraps() {
    let h = info("About");
    assert_inside_panel(&h, "Use `xsender mcp` (MCP) or `xsender <op>` (command line).");
    assert_inside_panel(&h, "Saves one ZIP file with a plain report, firmware settings, recent alarms, the console and the loaded program. Send it to whoever helps you.");
}
