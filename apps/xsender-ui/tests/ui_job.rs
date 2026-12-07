//! Window tests: program card (recent, reload, close, editor, facts, fit
//! check, test run, outline), pause and error panels, job summary, big
//! progress, override sliders, job settings and job shortcuts.

mod common;
use common::*;
use egui::accesskit::Role;
use egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use serde_json::{json, Value};
use xsender_core::state::{JobState, MachineState, PauseReason};
use xsender_ui::app::Tab;

const GCODE: &str = "G21 G90\nG0 X1 Y1\nG1 X10 F300\nG1 Y10\nM30";

fn with_file(m: &MachineState) -> Value {
    let mut s = status(m);
    s["file"] = json!({
        "name": "part.nc", "path": "/tmp/part.nc", "revision": 7,
        "info": { "total_lines": 100, "estimated_seconds": 95.0, "tools": [1, 2],
                  "feed_range": [300.0, 1200.0], "spindle_range": [8000.0, 12000.0],
                  "bounds": { "min": [0.0, 0.0, -3.0], "max": [10.0, 10.0, 5.0] },
                  "invalid_lines": [], "unsupported": [] }
    });
    s
}

fn job_harness(m: &MachineState) -> egui_kittest::Harness<'static, xsender_ui::app::App> {
    // The file arrives after the canned replies are in place.
    let mut h = harness(Tab::Control, status(m));
    {
        let mut s = h.state().be.shared.lock().unwrap();
        s.slots.insert("canned:file_text".into(), json!({ "text": GCODE, "revision": 7 }));
        s.slots.insert("canned:job_dry_run".into(), json!({ "ok": false, "blocking": [{ "message": "X goes 12 mm past the right end" }], "warnings": [] }));
    }
    set_status(&mut h, with_file(m));
    h.run_steps(2);
    h
}

fn running(line: usize) -> MachineState {
    let mut m = machine("Run");
    m.job.state = JobState::Running;
    m.job.name = Some("part.nc".into());
    m.job.total_lines = 100;
    m.job.current_line = line;
    m.job.elapsed_seconds = 61.0;
    m.job.remaining_seconds = Some(60.0);
    m
}

#[test]
fn header_recent_reload_close_and_editor() {
    let mut h = job_harness(&machine("Idle"));
    h.state().be.shared.lock().unwrap().slots.insert("canned:recent_files".into(), json!(["/jobs/sign.nc", "/jobs/box.nc"]));
    h.get_by_label("Recent").click();
    h.run_steps(3);
    assert_eq!(calls(&h, "recent_files").len(), 1);
    h.get_by_label("box.nc").click();
    h.run_steps(2);
    assert_eq!(last(&h, "file_load"), json!({ "path": "/jobs/box.nc" }));
    h.get_by_label("Reload").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "file_reload").len(), 1);

    // The editor shows the program, finds text and saves.
    h.get_by_label("Edit").click();
    h.run_steps(3);
    h.get_by_label("Edit program");
    let f = h.get_by_role_and_label(Role::TextInput, "Find");
    f.focus();
    f.type_text("y1");
    h.run_steps(2);
    h.get_by_label("2 matches · line 2");
    h.get_by_label("Find next").click();
    h.run_steps(2);
    h.get_by_label("2 matches · line 4");
    h.get_by_label("Save").click();
    h.run_steps(2);
    assert_eq!(last(&h, "file_save"), json!({ "gcode": GCODE }));

    h.get_by_label("Close").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "file_unload").len(), 1);
}

#[test]
fn facts_fit_check_on_load_and_test_run() {
    let mut h = job_harness(&machine("Idle"));
    for t in ["Lines", "00:01:35", "T1 T2", "300–1200 mm/min", "8000–12000 rpm", "-3.00 → 5.00  (8.00)"] {
        h.get_by_label(t);
    }
    assert_eq!(h.get_all_by_label("0.00 → 10.00  (10.00)").count(), 2, "X and Y");
    // Bad lines found while reading the file are flagged.
    let mut s = with_file(&machine("Idle"));
    s["file"]["info"]["invalid_lines"] = json!([{ "line": 4, "text": "G1 X1 X2" }]);
    s["file"]["info"]["unsupported"] = json!([{ "line": 5, "text": "G81" }]);
    set_status(&mut h, s);
    h.get_by_label("2 lines need a look (see Info)");
    // A new file is checked against the machine without a click.
    assert_eq!(calls(&h, "job_dry_run")[0], json!({}));
    h.get_by_label("1 problems block the run");
    h.get_by_label("· X goes 12 mm past the right end");
    // Test run: check mode in the controller.
    h.state().be.shared.lock().unwrap().slots.insert("canned:job_dry_run".into(), json!({ "ok": true, "blocking": [], "warnings": [], "check_mode": { "state": "completed", "errors": [{ "line": 3, "text": "error:20 Unsupported command" }], "lines_checked": 5 } }));
    h.get_by_label("Test run").click();
    h.run_steps(2);
    assert_eq!(last(&h, "job_dry_run"), json!({ "check": true }));
    h.get_by_label("Test run: line 3 rejected – error:20 Unsupported command");
}

#[test]
fn run_outline_style_and_speed() {
    let mut h = job_harness(&machine("Idle"));
    h.get_by_label("Run").click();
    h.run_steps(2);
    assert_eq!(last(&h, "job_run"), json!({ "start_line": null }));
    h.get_by_label("Outline style: Square").click();
    h.run_steps(2);
    h.get_by_label("Detailed").click();
    h.run_steps(2);
    h.get_by_label("Outline speed").set_value_accesskit(500.0);
    h.run_steps(2);
    h.get_by_label("Outline").click();
    h.run_steps(2);
    assert_eq!(last(&h, "job_outline"), json!({ "style": "detailed", "feed": 500.0 }));
}

#[test]
fn pause_panels_explain_m0_errors_and_tool_changes() {
    let mut m = running(3);
    m.job.state = JobState::Paused;
    m.status.state = "Hold:0".into();
    m.job.pause_reason = Some(PauseReason::ProgramPause { line: 3 });
    let mut h = job_harness(&m);
    h.get_by_label("Program paused at line 3");
    h.get_by_label("Continue").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "job_resume").len(), 1);

    m.job.pause_reason = Some(PauseReason::Error { code: 25, line: 7, text: "Repeated word".into() });
    set_status(&mut h, with_file(&m));
    h.get_by_label("Line 7 was rejected");
    h.get_by_label("error 25: Repeated word. Stop the job, or continue to skip it.");
    h.get_by_label("Stop job").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "job_stop").len(), 1);

    m.job.pause_reason = Some(PauseReason::ToolChange { tool: 2, line: 9 });
    set_status(&mut h, with_file(&m));
    h.get_by_label("Tool change: T2");
}

#[test]
fn summary_at_job_end_and_restart_near_the_stop_line() {
    let mut h = job_harness(&running(40));
    let mut m = running(40);
    m.job.state = JobState::Stopped;
    m.status.state = "Idle".into();
    set_status(&mut h, with_file(&m));
    h.get_by_label("Job stopped");
    h.get_by_label("part.nc · run time 00:01:01 · 40 lines");
    h.get_by_label("Line 30").click();
    h.run_steps(2);
    h.get_by_label("Run").click();
    h.run_steps(2);
    assert_eq!(last(&h, "job_run"), json!({ "start_line": 30 }));
    h.get_by_label("Dismiss").click();
    h.run_steps(2);
    assert!(h.query_by_label("Job stopped").is_none());

    // A finished job says so.
    set_status(&mut h, with_file(&running(100)));
    let mut m = running(100);
    m.job.state = JobState::Completed;
    m.status.state = "Idle".into();
    set_status(&mut h, with_file(&m));
    h.get_by_label("Job finished");
}

#[test]
fn big_progress_shows_percent_and_time_left() {
    let mut h = job_harness(&running(50));
    h.get_by_label("Running · line 50/100");
    h.get_by_label("Big progress").click();
    h.run_steps(2);
    h.get_by_label("50%");
    h.get_by_label("00:01:00 left · 00:01:01 run");
}

#[test]
fn override_sliders_and_one_percent_steps() {
    let mut h = job_harness(&running(10));
    h.get_by_label("Feed override").set_value_accesskit(150.0);
    h.run_steps(3);
    assert_eq!(last(&h, "override"), json!({ "target": "feed", "value": 150 }));
    h.get_by_label("Spindle override").set_value_accesskit(80.0);
    h.run_steps(3);
    assert_eq!(last(&h, "override"), json!({ "target": "spindle", "value": 80 }));
    h.get_all_by_label("+1").next().unwrap().click();
    h.run_steps(2);
    assert_eq!(last(&h, "override"), json!({ "target": "feed", "action": "plus1" }));
    h.get_by_label("25").click();
    h.run_steps(2);
    assert_eq!(last(&h, "override"), json!({ "target": "rapid", "action": "25" }));
}

#[test]
fn job_settings_check_on_load_and_automations() {
    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    h.get_by_role_and_label(Role::Button, "xsender").click();
    h.run_steps(2);
    h.get_by_label("Test every file in check mode when it loads").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "check_on_load": true } }));
    h.get_by_label("Job automations").click_accesskit();
    h.run_steps(2);
    let field = h.get_by_role_and_label(Role::TextInput, "At pause");
    field.focus();
    field.type_text("G53 G0 Z-5");
    h.run_steps(2);
    // Escape leaves the box and saves; it does not stop a job.
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "automations": { "on_pause": "G53 G0 Z-5" } } }));
    assert!(calls(&h, "job_stop").is_empty());
}

#[test]
fn hold_toggle_clear_error_and_override_shortcuts() {
    let mut h = harness(Tab::Control, status(&machine("Run")));
    patch_config(&mut h, json!({ "shortcuts": { "clear_error": "Ctrl+E", "feed_plus_1": "Ctrl+Plus", "rapid_50": "Ctrl+5" } }));
    chord(&mut h, Modifiers::CTRL, Key::Num8);
    assert_eq!(calls(&h, "feed_hold").len(), 1);
    set_status(&mut h, status(&machine("Hold:0")));
    chord(&mut h, Modifiers::CTRL, Key::Num8);
    assert_eq!(calls(&h, "cycle_start").len(), 1);
    chord(&mut h, Modifiers::CTRL, Key::Plus);
    assert_eq!(last(&h, "override"), json!({ "target": "feed", "action": "plus1" }));
    chord(&mut h, Modifiers::CTRL, Key::Num5);
    assert_eq!(last(&h, "override"), json!({ "target": "rapid", "action": "50" }));
    set_status(&mut h, status(&machine("Alarm")));
    chord(&mut h, Modifiers::CTRL, Key::E);
    assert_eq!(calls(&h, "unlock").len(), 1);
}
