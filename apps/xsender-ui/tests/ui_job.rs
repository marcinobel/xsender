//! Window tests: program card (recent, reload, close, editor, facts, fit
//! check, test run, outline), pause and error panels, job summary, big
//! progress, override sliders, job settings and job shortcuts.

mod common;
use common::*;
use egui::accesskit::Role;
use egui::{Key, Modifiers};
use egui_kittest::kittest::{NodeT, Queryable};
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
fn program_menu_opens_recent_files_reloads_and_closes() {
    let mut h = job_harness(&machine("Idle"));
    h.state().be.shared.lock().unwrap().slots.insert("canned:recent_files".into(), json!(["/jobs/sign.nc", "/jobs/box.nc"]));
    // Reload, Close and the recent files are in the ⋯ menu.
    assert!(h.query_by_label("Reload").is_none());
    let before = calls(&h, "recent_files").len();
    h.get_by_label("More program actions").click();
    h.run_steps(3);
    assert_eq!(calls(&h, "recent_files").len(), before + 1, "opening the menu reads the recent files");
    h.get_by_label("box.nc").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "file_load"), vec![json!({ "path": "/jobs/box.nc" })]);
    assert!(h.query_by_label("sign.nc").is_none(), "the menu closes after a pick");
    h.get_by_label("More program actions").click();
    h.run_steps(2);
    h.get_by_label("Reload").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "file_reload"), vec![json!({})]);
    h.get_by_label("More program actions").click();
    h.run_steps(2);
    h.get_by_label("Close").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "file_unload"), vec![json!({})]);
}

#[test]
fn editor_finds_text_and_saves_the_program() {
    let mut h = job_harness(&machine("Idle"));
    h.get_by_label("More program actions").click();
    h.run_steps(2);
    h.get_by_label("Edit").click();
    h.run_steps(3);
    // Plan E5b: the editor is a `ui_kit::dialog`, so its title is also a
    // heading: ask for the window.
    h.get_by_role_and_label(Role::Window, "Edit program");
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
    assert_eq!(calls(&h, "file_save"), vec![json!({ "gcode": GCODE })]);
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
    h.get_by_label("1 problem blocks the run");
    h.get_by_label("· X goes 12 mm past the right end");
    // Test run: check mode in the controller.
    h.state().be.shared.lock().unwrap().slots.insert("canned:job_dry_run".into(), json!({ "ok": true, "blocking": [], "warnings": [], "check_mode": { "state": "completed", "errors": [{ "line": 3, "text": "error:20 Unsupported command" }], "lines_checked": 5 } }));
    // The details scroll under the pinned run row. UI plan B5: the
    // "Run options" fold holds Test run.
    reveal(&mut h, "Run options");
    h.get_by_label("Run options").click();
    h.run_steps(3);
    reveal(&mut h, "Test run");
    h.get_by_label("Test run").click();
    h.run_steps(2);
    assert_eq!(last(&h, "job_dry_run"), json!({ "check": true }));
    h.get_by_label("Test run: line 3 rejected – error:20 Unsupported command");
}

/// The fit check passes from now on (the harness starts with a blocking one).
fn fits(h: &mut egui_kittest::Harness<'static, xsender_ui::app::App>) {
    let ok = json!({ "ok": true, "blocking": [], "warnings": [] });
    {
        let mut s = h.state().be.shared.lock().unwrap();
        s.slots.insert("canned:job_dry_run".into(), ok.clone());
        s.slots.insert("dry_run".into(), ok);
    }
    h.run_steps(2);
}

#[test]
fn run_outline_style_and_speed() {
    let mut h = job_harness(&machine("Idle"));
    fits(&mut h);
    h.get_by_label("Run").click();
    h.run_steps(2);
    assert_eq!(last(&h, "job_run"), json!({ "start_line": null }));
    // UI plan B5: the "Run options" fold holds the outline shape and speed.
    reveal(&mut h, "Run options");
    h.get_by_label("Run options").click();
    h.run_steps(3);
    reveal(&mut h, "Outline style: Square");
    h.get_by_label("Outline style: Square").click();
    h.run_steps(2);
    h.get_by_label("Detailed").click();
    h.run_steps(2);
    h.get_by_label("Outline speed").set_value_accesskit(500.0);
    h.run_steps(2);
    h.get_by_label("Outline").click();
    h.run_steps(2);
    assert_eq!(last(&h, "job_outline"), json!({ "style": "detailed", "feed": 500.0 }));
    // The outline moves the machine: not while it jogs or holds (UX-17).
    for state in ["Jog", "Hold:0"] {
        set_status(&mut h, with_file(&machine(state)));
        assert!(h.get_by_label("Outline").accesskit_node().is_disabled(), "{state}");
    }
}

/// A job paused by the program or the controller at `line`.
fn paused_by(reason: PauseReason) -> MachineState {
    let mut m = running(3);
    m.job.state = JobState::Paused;
    m.status.state = "Hold:0".into();
    m.job.pause_reason = Some(reason);
    m
}

#[test]
fn program_pause_explains_and_resumes_with_one_click() {
    let h = &mut job_harness(&paused_by(PauseReason::ProgramPause { line: 3 }));
    h.get_by_label("Program paused at line 3");
    // The banner explains; the run row has the one action set: Resume, Stop job.
    let panel = rect_of(h, "Program panel");
    assert!(h.query_all_by_label("Hold").all(|n| !panel.contains_rect(n.rect())), "no disabled Hold in the card while paused");
    get_within(h, "Program panel", "Resume").click();
    h.run_steps(2);
    assert_eq!(calls(h, "job_resume"), vec![json!({})]);
    assert!(calls(h, "cycle_start").is_empty(), "a paused job resumes through the job");
    // UI plan B3b: "Hold and Stop job only in the safety cluster".
    assert!(h.query_all_by_label("Stop job").all(|n| !panel.contains_rect(n.rect())), "no Stop job in the card");
    get_within(h, "Top bar", "Stop job").click();
    h.run_steps(2);
    assert_eq!(calls(h, "job_stop"), vec![json!({})]);
}

#[test]
fn error_pause_shows_the_rejected_line_and_skips_on_a_second_click() {
    let h = &mut job_harness(&paused_by(PauseReason::Error { code: 25, line: 4, text: "Repeated word".into() }));
    h.get_by_label("Line 4 was rejected");
    // The rejected line itself, and what skipping it means.
    h.get_by_label("Rejected line: G1 Y10");
    h.get_by_label("error 25: Repeated word");
    h.get_by_label("The next moves assume this line ran. Stop the job, or skip the line if you are sure.");
    // UI plan C4: the top bar's button reads "Skip line…" here, so no
    // Resume is left anywhere.
    assert_eq!(h.query_all_by_label("Resume").count(), 0, "the run row offers Stop job and Skip, not Resume");
    // Skipping takes two clicks.
    h.get_by_label("Skip this line and continue…").click();
    h.run_steps(2);
    assert!(calls(h, "job_resume").is_empty(), "not on the first click");
    h.get_by_label("Skip line 4? The next moves run without it.");
    h.get_by_label("Yes, skip it").click();
    h.run_steps(2);
    // Skipping is a plain job resume: the daemon goes on after the rejected
    // line. One call, nothing else.
    assert_eq!(calls(h, "job_resume"), vec![json!({})]);
    assert!(calls(h, "cycle_start").is_empty() && calls(h, "toolchange_continue").is_empty());
    // UI plan B3b: "Hold and Stop job only in the safety cluster".
    get_within(h, "Top bar", "Stop job").click();
    h.run_steps(2);
    assert_eq!(calls(h, "job_stop"), vec![json!({})]);
}

#[test]
fn tool_change_pause_points_to_the_tool_change_card() {
    let h = job_harness(&paused_by(PauseReason::ToolChange { tool: 2, line: 9 }));
    // A one-line summary in the program card; the steps are in the card over the view.
    let panel = rect_of(&h, "Program panel");
    assert!(h.query_all_by_label("Tool change · T2 · line 9").any(|n| panel.contains_rect(n.rect())));
    h.get_by_label("Follow the steps in the tool-change card.");
}

#[test]
fn run_row_has_one_action_set_per_state() {
    let mut h = job_harness(&running(10));
    // UI plan B3b: "Hold and Stop job only in the safety cluster"; the
    // top bar's Hold is the feed hold (UX-07).
    let card = rect_of(&h, "Program panel");
    for b in ["Hold", "Stop job"] {
        assert!(h.query_all_by_label(b).all(|n| !card.contains_rect(n.rect())), "no {b} in the card");
    }
    get_within(&h, "Top bar", "Hold").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "feed_hold").len(), 1);
    assert!(calls(&h, "job_pause").is_empty(), "Hold is the feed hold");
    assert!(h.query_by_label("Pause after this move").is_none(), "no soft pause without a pause routine");
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Button, "Run").is_none(), "no Run while running");
    get_within(&h, "Top bar", "Stop job");
    let mut idle = machine("Idle");
    idle.job.state = JobState::Loaded;
    set_status(&mut h, with_file(&idle));
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Run");
    let panel = rect_of(&h, "Program panel");
    let in_card = |label: &str| h.query_all_by_label(label).any(|n| panel.contains_rect(n.rect()));
    assert!(!in_card("Hold") && !in_card("Pause") && h.query_by_label("Stop job").is_none(), "only Run at rest");
}

#[test]
fn soft_pause_has_its_own_name_and_a_held_job_offers_resume() {
    let mut h = job_harness(&running(10));
    patch_config(&mut h, json!({ "automations": { "on_pause": "G0 Z20" } }));
    // With a pause routine, the soft pause is a separate, named action.
    get_within(&h, "Program panel", "Pause after this move").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "job_pause").len(), 1);
    // After a feed hold the job still runs: the card offers Resume (cycle
    // start), like the top bar – and Big progress does too (UX-13).
    let mut held = running(10);
    held.status.state = "Hold:0".into();
    set_status(&mut h, with_file(&held));
    get_within(&h, "Program panel", "Resume").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "cycle_start").len(), 1);
    h.get_by_label("Big progress").click();
    h.run_steps(2);
    get_within(&h, "Distance view", "Resume").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "cycle_start").len(), 2);
}

#[test]
fn every_resume_path_asks_before_skipping_a_rejected_line() {
    let mut m = running(4);
    m.job.state = JobState::Paused;
    m.status.state = "Idle".into();
    m.job.pause_reason = Some(PauseReason::Error { code: 25, line: 4, text: "Repeated word".into() });
    let mut h = job_harness(&m);
    patch_config(&mut h, json!({ "shortcuts": { "hold_toggle": "Ctrl+8" } }));
    let ask = "Skip line 4? The next moves run without it.";
    // Top bar Resume, Ctrl+8 and Big progress open the question; none
    // resumes (H1). A bare Space does not even ask.
    h.key_press(Key::Space);
    h.run_steps(3);
    assert!(h.query_by_label(ask).is_none(), "Space never resumes");
    // UI plan C4: the top-bar button reads "Skip line…" for a rejected-line
    // pause, same action.
    get_within(&h, "Top bar", "Skip line…").click();
    h.run_steps(2);
    h.get_by_label(ask);
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    chord(&mut h, Modifiers::CTRL, Key::Num8);
    h.get_by_label(ask);
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    h.get_by_label("Big progress").click();
    h.run_steps(2);
    get_within(&h, "Distance view", "Resume").click();
    h.run_steps(2);
    assert!(calls(&h, "job_resume").is_empty(), "no resume without the second step");
    // The second step resumes, once.
    h.get_all_by_label("Yes, skip it").next().unwrap().click();
    h.run_steps(2);
    assert_eq!(calls(&h, "job_resume").len(), 1);
}

#[test]
fn resume_waits_in_alarm_and_with_the_door_open() {
    let mut m = running(4);
    m.job.state = JobState::Paused;
    m.job.pause_reason = Some(PauseReason::User);
    m.status.state = "Alarm".into();
    let mut h = job_harness(&m);
    assert!(get_within(&h, "Program panel", "Resume").accesskit_node().is_disabled(), "no Resume in alarm (L5)");
    assert!(get_within(&h, "Top bar", "Resume").accesskit_node().is_disabled());
    m.status.state = "Door".into();
    m.status.substate = Some(1);
    set_status(&mut h, with_file(&m));
    assert!(get_within(&h, "Top bar", "Resume").accesskit_node().is_disabled(), "door still open");
    m.status.substate = Some(0);
    set_status(&mut h, with_file(&m));
    get_within(&h, "Top bar", "Resume").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "job_resume").len(), 1, "door closed: Resume works");
}

#[test]
fn empty_card_offers_open_and_recent_files() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    h.state().be.shared.lock().unwrap().slots.insert("canned:recent_files".into(), json!(["/jobs/a.nc", "/jobs/b.nc", "/jobs/c.nc", "/jobs/d.nc"]));
    h.state().be.shared.lock().unwrap().slots.insert("recent".into(), json!(["/jobs/a.nc", "/jobs/b.nc", "/jobs/c.nc", "/jobs/d.nc"]));
    h.run_steps(2);
    h.get_by_label("No program loaded");
    h.get_by_label("Open G-code file…");
    // The three newest files.
    h.get_by_label("c.nc").click();
    h.run_steps(2);
    assert_eq!(last(&h, "file_load"), json!({ "path": "/jobs/c.nc" }));
    assert!(h.query_by_label("d.nc").is_none());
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
    // The fit is checked again once the job ended.
    assert_eq!(calls(&h, "job_dry_run").len(), 2);
    fits(&mut h);
    // UI plan C2: "After Stop job: 'Run from line N…' in the summary,
    // reusing the confirm". Starting part-way asks first and says what the
    // program set before.
    h.get_by_label("Run from line 30…").click();
    h.run_steps(2);
    assert!(calls(&h, "job_run").is_empty());
    h.get_by_label_contains("Before line 30 the program set: units mm (G21)");
    h.get_by_label("Start at line 30").click();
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
    // UI plan C2: "after finish: 'Job finished · run time'".
    h.get_by_label("Job finished · 00:01:01");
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
    // ±1 % sits behind "Fine".
    assert!(h.query_by_label("Feed +1 %").is_none());
    reveal(&mut h, "Fine");
    h.get_by_label("Fine").click();
    h.run_steps(2);
    h.get_by_label("Feed +1 %").click();
    h.run_steps(2);
    assert_eq!(last(&h, "override"), json!({ "target": "feed", "action": "plus1" }));
    h.get_by_label("Spindle back to 100 %").click();
    h.run_steps(2);
    assert_eq!(last(&h, "override"), json!({ "target": "spindle", "action": "reset" }));
    h.get_by_label("25").click();
    h.run_steps(2);
    assert_eq!(last(&h, "override"), json!({ "target": "rapid", "action": "25" }));
}

#[test]
fn override_value_follows_the_drag() {
    use egui::{Event, Modifiers, PointerButton};
    let mut h = job_harness(&running(10));
    reveal(&mut h, "Feed override");
    let r = h.get_by_label("Feed override").rect();
    let (from, to) = (r.center(), egui::pos2(r.max.x + 40.0, r.center().y));
    h.event(Event::PointerMoved(from));
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(1);
    h.event(Event::PointerMoved(to));
    h.run_steps(2);
    // While dragging, the value shows where it will land; nothing is sent yet.
    h.get_by_label("200 %");
    assert!(calls(&h, "override").is_empty());
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert_eq!(last(&h, "override"), json!({ "target": "feed", "value": 200 }));
}

#[test]
fn job_settings_check_on_load_and_automations() {
    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    settings_page(&mut h, "Jobs and files");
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
