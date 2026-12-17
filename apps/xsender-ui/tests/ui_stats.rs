//! Window tests: statistics, history, maintenance and about pages; the
//! notification list, pop-up settings and sound cues.

mod common;
use common::*;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use xsender_core::controller::Event;
use xsender_core::state::JobState;
use xsender_ui::app::Tab;
use xsender_ui::backend::apply_event;

fn page(name: &str) -> egui_kittest::Harness<'static, xsender_ui::app::App> {
    let mut h = harness(Tab::Info, status(&machine("Idle")));
    {
        let mut s = h.state().be.shared.lock().unwrap();
        s.slots.insert("canned:stats".into(), json!({ "jobs": 4, "completed": 3, "cancelled_or_failed": 1, "cutting_seconds": 7500.0, "average_seconds": 1875.0, "longest_seconds": 4000.0, "alarms": 2, "per_machine": [{ "machine": "tcp://router:23", "jobs": 4, "seconds": 7500.0 }] }));
        s.slots.insert("canned:machine_summary".into(), json!({ "axes": "XYZ", "travel_mm": [300.0, 300.0, 80.0], "soft_limits": true, "hard_limits": false, "homing": true, "home_corner": "back right", "report_inches": false }));
        s.slots.insert("canned:history".into(), json!([
            { "at": 1765000000, "kind": "job", "name": "sign.nc", "state": "completed", "seconds": 600.0, "machine": "m" },
            { "at": 1765000100, "kind": "alarm", "name": "ALARM:2 Soft limit", "state": "alarm", "seconds": 0.0, "machine": "m" }
        ]));
        s.slots.insert("canned:maintenance_list".into(), json!([
            { "task": { "name": "Grease rails", "description": "Lithium grease", "interval_hours": 10.0, "hours_since_reset": 12.0 }, "due": true },
            { "task": { "name": "Check belts", "description": "", "interval_hours": 50.0, "hours_since_reset": 5.0 }, "due": false }
        ]));
    }
    // Plan E5b: "Tools, Info and Settings page switches use `ui_kit::subnav`".
    h.get_by_role_and_label(Role::TabList, "Info pages").get_by_role_and_label(Role::Tab, name).click();
    h.run_steps(4);
    h
}

// Plan D6: "Info pages: Machine, Jobs (Statistics + History), Maintenance,
// About; \"Machine setup\" block moves to Info › Machine". The page is
// "Overview", not "Machine": the lead's commit 6de937f, "After the tab
// rename (D6b) two tabs were named Machine (the main tab and the Info
// page)". The owner did not name it; it waits for the owner.
#[test]
fn statistics_show_totals_split_per_machine_and_setup() {
    let h = page("Jobs");
    assert_eq!(h.get_all_by_label("2 h 05 min").count(), 2, "total and per machine");
    h.get_by_label("31 min 15 s");
    h.get_by_label("3 finished · 1 stopped or failed");
    h.get_by_label("tcp://router:23");
    let h = page("Overview");
    h.get_by_label("300 × 300 × 80 mm");
    h.get_by_label("back right");
}

#[test]
fn history_lists_jobs_and_alarms_and_clears_each_after_a_confirm() {
    let mut h = page("Jobs");
    h.get_by_label("sign.nc");
    h.get_by_label("ALARM:2 Soft limit");
    h.get_by_label("Clear alarms and errors").click();
    h.run_steps(2);
    h.get_by_label("Keep").click();
    h.run_steps(2);
    assert!(calls(&h, "history_clear").is_empty());
    h.get_by_label("Clear jobs").click();
    h.run_steps(2);
    h.get_by_label("Yes, clear").click();
    h.run_steps(2);
    assert_eq!(last(&h, "history_clear"), json!({ "kind": "job" }));
}

#[test]
fn maintenance_tasks_add_reset_change_and_delete() {
    let mut h = page("Maintenance");
    h.get_by_label("Due");
    h.get_by_label("12.0 of 10 h");
    h.get_by_label("Done: Grease rails").click();
    h.run_steps(2);
    assert_eq!(last(&h, "maintenance_reset"), json!({ "name": "Grease rails" }));
    h.get_by_label("Interval for Check belts").set_value_accesskit(80.0);
    h.run_steps(2);
    assert_eq!(last(&h, "maintenance_set")["tasks"][1]["interval_hours"], json!(80.0));
    h.get_by_label("Delete task Grease rails").click();
    h.run_steps(2);
    let t = last(&h, "maintenance_set")["tasks"].clone();
    assert_eq!(t.as_array().unwrap().len(), 1);
    assert_eq!(t[0]["name"], json!("Check belts"));
    let n = h.get_by_role_and_label(Role::TextInput, "New task");
    n.focus();
    n.type_text("Clean dust");
    h.run_steps(2);
    h.get_by_label("Add task").click();
    h.run_steps(2);
    let t = last(&h, "maintenance_set")["tasks"].clone();
    assert_eq!(t[2]["name"], json!("Clean dust"));
    assert_eq!(t[2]["interval_hours"], json!(50.0));
}

#[test]
fn about_shows_version_and_diagnostics() {
    let h = page("About");
    h.get_by_label(env!("CARGO_PKG_VERSION"));
    h.get_by_label("MIT OR Apache-2.0");
    h.get_by_label("Save diagnostics…");
}

#[test]
fn notices_are_kept_listed_by_kind_and_cleared() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    {
        let mut s = h.state().be.shared.lock().unwrap();
        apply_event(&mut s, Event::Alarm { code: 1, title: "Hard limit".into(), help: String::new() });
        apply_event(&mut s, Event::Message { text: "Maintenance due: Grease rails".into() });
        apply_event(&mut s, Event::Job { state: JobState::Completed, message: None });
    }
    h.run_steps(2);
    h.get_by_label("Notifications, 3 unread").click();
    h.run_steps(2);
    assert_eq!(h.get_all_by_label("Alarm 1: Hard limit").count(), 2, "pop-up and list");
    h.get_by_role_and_label(Role::Button, "Success").click();
    h.run_steps(2);
    assert_eq!(h.get_all_by_label("Alarm 1: Hard limit").count(), 1, "only the pop-up");
    assert_eq!(h.get_all_by_label("Job finished").count(), 2);
    h.get_by_role_and_label(Role::Button, "Errors").click();
    h.run_steps(2);
    assert_eq!(h.get_all_by_label("Alarm 1: Hard limit").count(), 2);
    assert_eq!(h.get_all_by_label("Job finished").count(), 1);
    h.get_by_label("Clear all").click();
    h.run_steps(2);
    h.get_by_label("Nothing here.");
    h.get_by_label("Notifications, none unread");
}

#[test]
fn popups_follow_the_chosen_mode() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    patch_config(&mut h, json!({ "toast_mode": "off" }));
    h.state().be.shared.lock().unwrap().toast("Hello", false);
    h.run_steps(2);
    assert!(h.state().be.shared.lock().unwrap().toasts.is_empty(), "off: no pop-ups");
    assert_eq!(h.state().be.shared.lock().unwrap().notices.len(), 1, "but the list keeps it");
    patch_config(&mut h, json!({ "toast_mode": "until_closed", "toast_seconds": 1.0 }));
    h.state().be.shared.lock().unwrap().toast("Stay", false);
    std::thread::sleep(std::time::Duration::from_millis(1200));
    h.run_steps(2);
    h.get_by_label("Stay");
    patch_config(&mut h, json!({ "toast_mode": "timed" }));
    h.run_steps(2);
    assert!(h.query_by_label("Stay").is_none(), "timed: gone after 1 s");
}

#[test]
fn sound_cues_play_for_events_and_respect_the_settings() {
    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    let feed = |h: &mut egui_kittest::Harness<'static, xsender_ui::app::App>| {
        {
            let mut s = h.state().be.shared.lock().unwrap();
            apply_event(&mut s, Event::Job { state: JobState::Completed, message: None });
            apply_event(&mut s, Event::Alarm { code: 2, title: "Soft limit".into(), help: String::new() });
            apply_event(&mut s, Event::Job { state: JobState::Paused, message: Some("tool change: insert tool 2 (line 40)".into()) });
            apply_event(&mut s, Event::Probe { mpos: [0.0; 3], ok: true });
        }
        h.run_steps(2);
        std::mem::take(&mut h.state().be.shared.lock().unwrap().played)
    };
    assert_eq!(feed(&mut h), vec!["job_done", "alarm", "tool_change", "probe_ok"]);
    h.get_by_label("Tool change: tool 2 (line 40)");
    patch_config(&mut h, json!({ "sounds_off": ["alarm"] }));
    assert_eq!(feed(&mut h), vec!["job_done", "tool_change", "probe_ok"]);
    patch_config(&mut h, json!({ "sounds_on": false }));
    assert!(feed(&mut h).is_empty());
    // Settings page: switch a cue off and test one.
    patch_config(&mut h, json!({ "sounds_on": true, "sounds_off": [] }));
    settings_page(&mut h, "Notifications");
    h.run_steps(2);
    h.get_by_label("Probe touched").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "sounds_off": ["probe_ok"] } }));
    h.get_by_label("Test sound: Job finished").click_accesskit();
    h.run_steps(2);
    assert_eq!(h.state().be.shared.lock().unwrap().played, vec!["job_done"]);
    h.get_by_label("Keep until closed").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "toast_mode": "until_closed" } }));
}
