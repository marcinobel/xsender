//! Window tests: safety gating – zero and motion controls wait for a free
//! machine, every resume path makes one call, keys never fight the focused
//! control or an open menu, zero changes can be undone, and Run waits for a
//! clean fit check.

mod common;
use common::*;
use egui::accesskit::Role;
use egui::{Key, Modifiers};
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;
use serde_json::{json, Value};
use xsender_core::state::{JobState, MachineState, PauseReason};
use xsender_ui::app::{App, Tab};

const GCODE: &str = "G21 G90\nG54\nM3 S12000\nG0 X1 Y1\nG1 X10 F300\nM30";

fn running() -> MachineState {
    let mut m = machine("Run");
    m.job.state = JobState::Running;
    m.job.name = Some("part.nc".into());
    m.job.total_lines = 6;
    m.job.current_line = 3;
    m
}

fn paused(reason: PauseReason) -> MachineState {
    let mut m = running();
    m.job.state = JobState::Paused;
    m.status.state = "Idle".into();
    m.job.pause_reason = Some(reason);
    m
}

fn with_file(m: &MachineState) -> Value {
    let mut s = status(m);
    s["file"] = json!({ "name": "part.nc", "path": "/tmp/part.nc", "revision": 7, "info": { "total_lines": 6 } });
    s
}

/// A window with a program loaded; `dry` is the fit check the daemon gives.
fn loaded(tab: Tab, m: &MachineState, dry: Value) -> Harness<'static, App> {
    let mut h = harness(tab, status(m));
    {
        let mut s = h.state().be.shared.lock().unwrap();
        s.slots.insert("canned:file_text".into(), json!({ "text": GCODE, "revision": 7 }));
        s.slots.insert("canned:job_dry_run".into(), dry);
    }
    set_status(&mut h, with_file(m));
    h.run_steps(2);
    h
}

fn fits() -> Value {
    json!({ "ok": true, "blocking": [], "warnings": [] })
}

fn disabled(h: &Harness<'static, App>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

/// The tool-change helper's state as the daemon reports it.
fn tc(h: &mut Harness<'static, App>, steps: Value, done: Value) {
    {
        let mut s = h.state().be.shared.lock().unwrap();
        let t = json!({ "active": true, "tool": 2, "line": 9, "steps": steps, "done": done });
        s.slots.insert("canned:toolchange_status".into(), t.clone());
        s.slots.insert("tc".into(), t);
    }
    h.run_steps(3);
}

#[test]
fn a_running_job_disables_zero_motion_spindle_offsets_and_probe() {
    let mut h = loaded(Tab::Control, &running(), fits());
    for b in ["Set X zero", "Zero all", "Home", "Home X", "Go to X0", "Go to…", "CW", "Work offset"] {
        assert!(disabled(&h, b), "{b} is disabled while a job runs");
    }
    // Stopping the spindle never waits.
    assert!(!disabled(&h, "Stop spindle"));
    // The zero key is refused too, and says why.
    chord(&mut h, Modifiers::SHIFT, Key::Q);
    assert!(calls(&h, "zero").is_empty());
    h.get_by_label_contains("Wait until the machine stops moving");

    let mut p = loaded(Tab::Probe, &running(), fits());
    assert!(disabled(&p, "Probe…"));
    // The disabled reason shows on hover.
    p.get_by_label("Probe…").hover();
    p.run_steps(40);
    p.get_by_label("A job is running");
}

#[test]
fn program_files_wait_for_the_job() {
    let mut h = loaded(Tab::Control, &running(), fits());
    h.state().be.shared.lock().unwrap().slots.insert("canned:recent_files".into(), json!(["/jobs/box.nc"]));
    assert!(disabled(&h, "Open…"), "Open… is disabled while a job runs");
    // Close, Reload and the recent files wait too (in the ⋯ menu).
    h.get_by_label("More program actions").click();
    h.run_steps(3);
    for b in ["Close", "Reload", "box.nc"] {
        assert!(disabled(&h, b), "{b} is disabled while a job runs");
    }
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(calls(&h, "job_stop").is_empty(), "Escape closed the menu, nothing else");
    // The close-file key is refused with a reason.
    chord(&mut h, Modifiers::SHIFT, Key::K);
    assert!(calls(&h, "file_unload").is_empty());
    h.get_by_label_contains("Stop the job before loading another program");
    // The program can still be read, not saved.
    h.get_by_label("More program actions").click();
    h.run_steps(2);
    h.get_by_label("Edit").click();
    h.run_steps(3);
    h.get_by_label("Read-only while a job runs.");
    assert!(disabled(&h, "Save"));
}

#[test]
fn tool_change_continues_only_when_ready() {
    let m = paused(PauseReason::ToolChange { tool: 2, line: 9 });
    let mut h = loaded(Tab::Control, &m, fits());
    tc(&mut h, json!(["change", "set_z"]), json!(["change"]));
    // The run row and the top bar both offer Continue job, both waiting.
    let row = get_within(&h, "Program panel", "Continue job");
    assert!(row.accesskit_node().is_disabled());
    assert_eq!(h.get_all_by_label("Continue job").count(), 2);
    assert!(h.query_by_label("Resume").is_none());
    for (mods, key) in [(Modifiers::NONE, Key::Space), (Modifiers::CTRL, Key::Num8)] {
        chord(&mut h, mods, key);
    }
    for op in ["job_resume", "cycle_start", "toolchange_continue"] {
        assert!(calls(&h, op).is_empty(), "no {op} before the steps are done");
    }
    // Each refused key says why.
    assert_eq!(h.get_all_by_label_contains("Finish the last tool-change step first").count(), 2);

    tc(&mut h, json!(["change", "set_z"]), json!(["change", "set_z"]));
    get_within(&h, "Program panel", "Continue job").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "toolchange_continue"), vec![json!({})]);
    assert!(calls(&h, "job_resume").is_empty());
}

#[test]
fn tool_change_keys_continue_once_ready() {
    let m = paused(PauseReason::ToolChange { tool: 2, line: 9 });
    let mut h = loaded(Tab::Control, &m, fits());
    tc(&mut h, json!(["change"]), json!(["change"]));
    chord(&mut h, Modifiers::CTRL, Key::Num8);
    assert_eq!(calls(&h, "toolchange_continue").len(), 1);
    assert!(calls(&h, "job_resume").is_empty() && calls(&h, "cycle_start").is_empty());
}

#[test]
fn hold_toggle_resumes_a_paused_job_with_one_call() {
    let mut m = paused(PauseReason::User);
    m.status.state = "Hold:0".into();
    let mut h = loaded(Tab::Control, &m, fits());
    chord(&mut h, Modifiers::CTRL, Key::Num8);
    assert_eq!(calls(&h, "job_resume").len(), 1);
    assert!(calls(&h, "cycle_start").is_empty(), "a paused job resumes through the job only");
    assert!(calls(&h, "feed_hold").is_empty());
}

#[test]
fn space_on_a_focused_button_presses_the_button_not_the_shortcut() {
    let mut h = loaded(Tab::Control, &paused(PauseReason::User), fits());
    h.get_by_label("Zoom in").focus();
    h.run_steps(2);
    h.key_press(Key::Space);
    h.run_steps(3);
    assert!(calls(&h, "job_resume").is_empty(), "Space belongs to the focused button");
    // Escape leaves the button (and does not stop the job) …
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(calls(&h, "job_stop").is_empty());
    // … and without focus, Space is the pause/resume key.
    h.key_press(Key::Space);
    h.run_steps(3);
    assert_eq!(calls(&h, "job_resume").len(), 1);
}

#[test]
fn escape_closes_an_open_menu_without_stopping_the_job() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    h.get_by_label("Work offset").click();
    h.run_steps(2);
    h.get_by_label("G55");
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(calls(&h, "job_stop").is_empty(), "Escape closed the menu");
    // With nothing open, Escape is the stop key.
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert_eq!(calls(&h, "job_stop").len(), 1);
}

#[test]
fn hold_key_works_while_typing_and_with_shortcuts_off() {
    let mut h = loaded(Tab::Control, &running(), fits());
    let field = h.get_by_role_and_label(Role::TextInput, "Console command");
    field.focus();
    field.type_text("G0");
    h.run_steps(2);
    // An everyday shortcut is text while typing …
    chord(&mut h, Modifiers::SHIFT, Key::Q);
    assert!(calls(&h, "zero").is_empty());
    // … but Hold with a modifier always works.
    chord(&mut h, Modifiers::CTRL, Key::Num8);
    assert_eq!(calls(&h, "feed_hold").len(), 1);
    // Where Ctrl is the command key (Windows, Linux), Ctrl+X is "cut" in
    // the text box, not Stop now.
    let ctrl_as_command = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
    chord(&mut h, ctrl_as_command, Key::X);
    assert!(calls(&h, "soft_reset").is_empty(), "cut stays with the text box");
    // A Stop now chord with a modifier works while typing, also with every
    // shortcut switched off.
    patch_config(&mut h, json!({ "shortcuts_enabled": false }));
    chord(&mut h, Modifiers::CTRL, Key::X);
    assert_eq!(calls(&h, "soft_reset").len(), 1);
}

#[test]
fn safety_keys_work_before_the_settings_load() {
    let mut h = harness(Tab::Control, status(&running()));
    {
        let mut s = h.state().be.shared.lock().unwrap();
        s.slots.remove("config");
        s.slots.remove("canned:config_get");
    }
    h.run_steps(2);
    chord(&mut h, Modifiers::CTRL, Key::X);
    assert_eq!(calls(&h, "soft_reset").len(), 1);
    // Everyday shortcuts wait for the settings.
    chord(&mut h, Modifiers::SHIFT, Key::B);
    chord(&mut h, Modifiers::SHIFT, Key::A);
    assert!(calls(&h, "goto_zero").is_empty());
}

#[test]
fn zero_x_can_be_undone_and_zero_all_asks_first() {
    let mut m = machine("Idle");
    m.status.wpos = [-12.4, 3.0, 1.5];
    let mut h = harness(Tab::Control, status(&m));
    h.get_by_label("Set X zero").click();
    h.run_steps(2);
    assert_eq!(last(&h, "zero"), json!({ "axes": "X" }));
    h.get_by_label("X zeroed (was −12.400)");
    h.get_by_label("Undo").click();
    h.run_steps(2);
    assert_eq!(last(&h, "set_position"), json!({ "x": -12.4 }));

    h.get_by_label("Zero all").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "zero").len(), 1, "nothing until confirmed");
    h.get_by_label("Yes, set zero").click();
    h.run_steps(2);
    assert_eq!(last(&h, "zero"), json!({}));
    h.get_by_label("X, Y and Z zeroed (was −12.400, 3.000, 1.500)");
}

#[test]
fn a_blocking_fit_check_disables_run_and_says_why() {
    let dry = json!({ "ok": false, "blocking": [{ "id": "out_of_bounds_x", "message": "X goes 12 mm past the right end" }], "warnings": [] });
    let mut h = loaded(Tab::Control, &machine("Idle"), dry);
    h.get_by_label("1 problem blocks the run");
    assert!(disabled(&h, "Run"));
    h.get_by_label("Run").hover();
    h.run_steps(40);
    // The tooltip is the first blocking message itself (the list row has a "· ").
    h.get_by_label("X goes 12 mm past the right end");
    h.get_by_label("Run").click();
    h.run_steps(2);
    chord(&mut h, Modifiers::SHIFT, Key::Enter);
    assert!(calls(&h, "job_run").is_empty());
    // The blocking row offers its fix.
    h.get_by_label("Open Safety settings").click();
    h.run_steps(2);
    assert_eq!(h.state().tab(), Tab::Settings);
}

#[test]
fn console_asks_before_sending_motion_during_a_job() {
    let mut h = loaded(Tab::Control, &running(), fits());
    h.get_by_label("A job is running: commands run between job lines.");
    let field = h.get_by_role_and_label(Role::TextInput, "Console command");
    field.focus();
    field.type_text("G0 X10");
    h.run_steps(2);
    h.get_by_label("Send").click();
    h.run_steps(2);
    assert!(calls(&h, "console_send").is_empty());
    h.get_by_label("Send G0 X10 now?");
    h.get_by_label("Send anyway").click();
    h.run_steps(2);
    assert_eq!(last(&h, "console_send"), json!({ "line": "G0 X10" }));
    // Status queries go straight through.
    let field = h.get_by_role_and_label(Role::TextInput, "Console command");
    field.focus();
    field.type_text("$G");
    h.run_steps(2);
    h.get_by_label("Send").click();
    h.run_steps(2);
    assert_eq!(last(&h, "console_send"), json!({ "line": "$G" }));
}

#[test]
fn console_send_needs_a_connection() {
    let mut m = machine("Idle");
    m.connection.state = xsender_core::state::ConnState::Disconnected;
    let h = harness(Tab::Control, status(&m));
    assert!(disabled(&h, "Send"));
}

#[test]
fn a_rotary_file_runs_with_rotary_off_only_after_a_confirm() {
    let mut m = machine("Idle");
    m.connection.axes = Some("XYZA".into());
    m.status.a = Some(0.0);
    let mut h = harness(Tab::Control, status(&m));
    h.state().be.shared.lock().unwrap().slots.insert("canned:job_dry_run".into(), fits());
    let mut st = status(&m);
    st["file"] = json!({ "name": "cyl.nc", "revision": 3, "info": { "total_lines": 4, "a_used": true, "y_used": false } });
    set_status(&mut h, st);
    h.run_steps(3);
    assert!(disabled(&h, "Run"), "rotary file with rotary mode off");
    h.get_by_label("Run without rotary…").click();
    h.run_steps(2);
    assert!(disabled(&h, "Run"), "not before the confirm");
    h.get_by_label("Yes, run without rotary").click();
    h.run_steps(2);
    assert!(!disabled(&h, "Run"));
    h.get_by_label("Run").click();
    h.run_steps(2);
    assert_eq!(last(&h, "job_run"), json!({ "start_line": null }));
}

#[test]
fn a_four_axis_file_cannot_run_on_a_y_port_rotary() {
    let m = machine("Idle");
    let mut h = harness(Tab::Control, status(&m));
    h.state().be.shared.lock().unwrap().slots.insert("canned:job_dry_run".into(), fits());
    patch_config(&mut h, json!({ "rotary": { "enabled": true, "port": "y_port" } }));
    let mut st = status(&m);
    st["file"] = json!({ "name": "wrap.nc", "revision": 4, "info": { "total_lines": 4, "a_used": true, "y_used": true } });
    set_status(&mut h, st);
    h.run_steps(3);
    h.get_by_label("4-axis file loaded");
    assert!(disabled(&h, "Run"));
    assert!(h.query_by_label("Run without rotary…").is_none());
}

