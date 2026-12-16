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
use xsender_ui::viewport::View;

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
    for b in ["Set 0 X", "Zero all", "Home", "CW", "Work offset"] {
        assert!(disabled(&h, b), "{b} is disabled while a job runs");
    }
    // Plan 2026-12-16, B1: "a group that is off folds to one line" – the
    // Go to and Home groups are not offered while a job runs.
    for b in ["Home X", "Go to X0", "Go to…"] {
        assert!(h.query_by_label(b).is_none(), "{b} is folded away while a job runs");
    }
    // The one line they fold to says why.
    h.get_by_label_contains("Go to, Park and Home are off: a job is running");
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
    // The tool-change card and the top bar both offer Continue job, both
    // waiting.
    let row = get_within(&h, "Tool change card", "Continue job");
    assert!(row.accesskit_node().is_disabled());
    assert_eq!(h.get_all_by_label("Continue job").count(), 2);
    assert!(h.query_by_label("Resume").is_none());
    for (mods, key) in [(Modifiers::NONE, Key::Space), (Modifiers::CTRL, Key::Num8)] {
        chord(&mut h, mods, key);
    }
    for op in ["job_resume", "cycle_start", "toolchange_continue"] {
        assert!(calls(&h, op).is_empty(), "no {op} before the steps are done");
    }
    // Each refused key says why: Space never resumes, Ctrl+8 waits for the
    // steps.
    h.get_by_label_contains("Space only pauses");
    assert_eq!(h.get_all_by_label_contains("Finish the last tool-change step first").count(), 1);

    tc(&mut h, json!(["change", "set_z"]), json!(["change", "set_z"]));
    get_within(&h, "Tool change card", "Continue job").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "toolchange_continue"), vec![json!({})]);
    assert!(calls(&h, "job_resume").is_empty());
}

#[test]
fn tool_change_keys_continue_once_ready() {
    let m = paused(PauseReason::ToolChange { tool: 2, line: 9 });
    let mut h = loaded(Tab::Control, &m, fits());
    // With Pause (the default) the change alone is not enough: Z for the
    // new tool is not set yet (UX N-M1).
    tc(&mut h, json!(["change"]), json!(["change"]));
    chord(&mut h, Modifiers::CTRL, Key::Num8);
    assert!(calls(&h, "toolchange_continue").is_empty(), "Z not set: no continue");
    tc(&mut h, json!(["change"]), json!(["change", "set_z"]));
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
    // … and without focus, Space still never resumes (UX-04): it only
    // pauses, and says how to resume.
    h.key_press(Key::Space);
    h.run_steps(3);
    assert!(calls(&h, "job_resume").is_empty(), "a bare Space never resumes");
    h.get_by_label("Space only pauses. Resume with the Resume button or Ctrl+8.");
    // The hold toggle resumes, through the same resume function.
    chord(&mut h, Modifiers::CTRL, Key::Num8);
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
    // With nothing open and a job running, Escape is the stop key – pressed
    // twice (UX-18).
    set_status(&mut h, status(&running()));
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(calls(&h, "job_stop").is_empty(), "one Escape does not stop the job");
    h.get_by_label("Press Escape again to stop the job");
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert_eq!(calls(&h, "job_stop").len(), 1);
}

#[test]
fn escape_stops_only_with_a_second_press_within_a_second() {
    let mut h = loaded(Tab::Control, &running(), fits());
    h.key_press(Key::Escape);
    h.run_steps(3);
    std::thread::sleep(std::time::Duration::from_millis(1100));
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(calls(&h, "job_stop").is_empty(), "two presses more than a second apart do not stop");
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert_eq!(calls(&h, "job_stop").len(), 1, "the third press is the second within a second");
    // With no job, Escape does nothing at all.
    clear(&h);
    set_status(&mut h, with_file(&machine("Idle")));
    for _ in 0..2 {
        h.key_press(Key::Escape);
        h.run_steps(3);
    }
    assert!(calls(&h, "job_stop").is_empty());
}

#[test]
fn hold_key_works_while_typing_and_with_shortcuts_off() {
    let mut h = loaded(Tab::Control, &running(), fits());
    let field = h.get_by_role_and_label(Role::TextInput, "Console command");
    field.focus();
    field.type_text("G0");
    h.run_steps(2);
    // Hold with a modifier always works while typing (everyday keys wait:
    // `everyday_shortcuts_wait_while_typing`).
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

/// Shift+Q (zero X), Shift+A (go to X0), Shift+B (3D view) and Shift+Right
/// (jog X+): everyday keys. On an idle machine nothing else refuses them,
/// so only the rule under test can.
fn everyday_keys(h: &mut Harness<'static, App>) {
    for key in [Key::Q, Key::A, Key::B, Key::ArrowRight] {
        chord(h, Modifiers::SHIFT, key);
    }
}

fn everyday_keys_did_nothing(h: &Harness<'static, App>, why: &str) {
    for op in ["zero", "goto_zero", "jog"] {
        assert!(calls(h, op).is_empty(), "{why}: no {op}");
    }
    assert_eq!(h.state().viewport().current, View::Top, "{why}: the view stays");
}

fn everyday_keys_ran(h: &Harness<'static, App>) {
    assert_eq!(calls(h, "zero"), vec![json!({ "axes": "X" })]);
    assert_eq!(calls(h, "goto_zero"), vec![json!({ "axes": "X" })]);
    assert_eq!(calls(h, "jog").len(), 1);
    assert_eq!(h.state().viewport().current, View::Iso);
}

#[test]
fn everyday_shortcuts_wait_while_typing() {
    let mut h = loaded(Tab::Control, &machine("Idle"), fits());
    h.state_mut().run_action("view_top", &None, None);
    let field = h.get_by_role_and_label(Role::TextInput, "Console command");
    field.focus();
    field.type_text("G0");
    h.run_steps(2);
    everyday_keys(&mut h);
    everyday_keys_did_nothing(&h, "typing");
    assert_eq!(h.get_by_role_and_label(Role::TextInput, "Console command").value().as_deref(), Some("G0"), "the line is kept");
    // Just out of the text box, the machine keys still wait: text typed on
    // after the box let go ("G0 F500") is not a shortcut (UX-M10).
    h.key_press(Key::Escape);
    h.run_steps(3);
    for key in [Key::Q, Key::A] {
        chord(&mut h, Modifiers::SHIFT, key);
    }
    for op in ["zero", "goto_zero"] {
        assert!(calls(&h, op).is_empty(), "just after typing: no {op}");
    }
    // The skipped shortcuts say so – once for the cooldown, not per key
    // (UX N-L8).
    let skipped = h.state().be.shared.lock().unwrap().toasts.iter().filter(|t| t.text.starts_with("Shortcut skipped")).count();
    assert_eq!(skipped, 1, "one quiet note per cooldown");
    clear(&h);
    // Positive control: a moment later the same keys run.
    std::thread::sleep(TYPED_GRACE_PAST);
    everyday_keys(&mut h);
    everyday_keys_ran(&h);
}

/// A little longer than the wait after typing (`keys::TYPED_GRACE`, 1.5 s).
const TYPED_GRACE_PAST: std::time::Duration = std::time::Duration::from_millis(1600);

#[test]
fn safety_keys_work_before_the_settings_load() {
    let mut h = loaded(Tab::Control, &machine("Idle"), fits());
    h.state_mut().run_action("view_top", &None, None);
    let cfg = {
        let mut s = h.state().be.shared.lock().unwrap();
        s.slots.remove("canned:config_get");
        s.slots.remove("config").unwrap()
    };
    h.run_steps(2);
    chord(&mut h, Modifiers::CTRL, Key::X);
    assert_eq!(calls(&h, "soft_reset"), vec![json!({})]);
    // Everyday shortcuts wait for the settings …
    everyday_keys(&mut h);
    everyday_keys_did_nothing(&h, "settings not loaded");
    // … and run once they are in (positive control).
    h.state().be.shared.lock().unwrap().slots.insert("config".into(), cfg);
    h.run_steps(2);
    everyday_keys(&mut h);
    everyday_keys_ran(&h);
}

#[test]
fn space_and_escape_while_typing_leave_the_job_alone() {
    for (name, m) in [("running", running()), ("paused", paused(PauseReason::User))] {
        let mut h = loaded(Tab::Control, &m, fits());
        let field = h.get_by_role_and_label(Role::TextInput, "Console command");
        field.focus();
        field.type_text("G0 X10");
        h.run_steps(2);
        // A space in the line, as the keyboard gives it: the key and its text.
        h.key_press(Key::Space);
        h.get_by_role_and_label(Role::TextInput, "Console command").type_text(" ");
        h.run_steps(3);
        assert_eq!(h.get_by_role_and_label(Role::TextInput, "Console command").value().as_deref(), Some("G0 X10 "), "{name}: the space is text");
        // Escape leaves the line; it is not the first of the two stop presses.
        h.key_press(Key::Escape);
        h.run_steps(3);
        for op in ["job_pause", "job_resume", "job_stop", "cycle_start", "feed_hold"] {
            assert!(calls(&h, op).is_empty(), "{name}: no {op} from typing");
        }
        assert!(h.query_by_label("Press Escape again to stop the job").is_none(), "{name}: the Escape belonged to the text box");
        assert!(h.query_by_label_contains("Space only pauses").is_none(), "{name}: the Space belonged to the text box");
        // Positive control: out of the line, Space is the pause key.
        h.key_press(Key::Space);
        h.run_steps(3);
        if name == "running" {
            assert_eq!(calls(&h, "job_pause"), vec![json!({})], "Space pauses the running job");
        } else {
            h.get_by_label_contains("Space only pauses");
            assert!(calls(&h, "job_resume").is_empty());
        }
    }
}

#[test]
fn zero_all_asks_first_and_undo_restores_every_axis() {
    let mut m = machine("Idle");
    m.status.wpos = [-12.4, 3.0, 1.5];
    // As the controller reports it: work = machine − offset.
    m.status.mpos = [10.0, 20.0, 5.0];
    m.status.wco = [22.4, 17.0, 3.5];
    let mut h = harness(Tab::Control, status(&m));
    h.get_by_label("Zero all").click();
    h.run_steps(2);
    assert!(calls(&h, "zero").is_empty(), "nothing until confirmed");
    h.get_by_label("Yes, set zero").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "zero"), vec![json!({})]);
    // The daemon zeroes X, Y and Z: each offset becomes the machine position.
    let mut zeroed = m.clone();
    zeroed.status.wco = m.status.mpos;
    zeroed.status.wpos = [0.0; 3];
    set_status(&mut h, status(&zeroed));
    h.get_by_label("X, Y and Z zeroed (was −12.400, 3.000, 1.500)");
    h.get_by_label("Undo").click();
    h.run_steps(2);
    // All three old offsets come back, in one call.
    assert_eq!(calls(&h, "set_position"), vec![json!({ "x": -12.4, "y": 3.0, "z": 1.5 })]);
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
fn run_key_runs_a_program_that_fits() {
    // Positive control for the refusal above: a clean fit check runs.
    let mut h = loaded(Tab::Control, &machine("Idle"), fits());
    chord(&mut h, Modifiers::SHIFT, Key::Enter);
    assert_eq!(calls(&h, "job_run"), vec![json!({ "start_line": null })]);
    // Warnings alone do not stop the run.
    let dry = json!({ "ok": true, "blocking": [], "warnings": [{ "id": "no_spindle", "message": "The program cuts but never turns the spindle on" }] });
    let mut h = loaded(Tab::Control, &machine("Idle"), dry);
    assert!(!disabled(&h, "Run"));
    chord(&mut h, Modifiers::SHIFT, Key::Enter);
    assert_eq!(calls(&h, "job_run"), vec![json!({ "start_line": null })]);
    // Typing in the console, Shift+Enter is not the run key.
    let mut h = loaded(Tab::Control, &machine("Idle"), fits());
    let field = h.get_by_role_and_label(Role::TextInput, "Console command");
    field.focus();
    field.type_text("$G");
    h.run_steps(2);
    chord(&mut h, Modifiers::SHIFT, Key::Enter);
    assert!(calls(&h, "job_run").is_empty(), "no run while typing");
}

#[test]
fn console_asks_before_sending_motion_during_a_job() {
    let mut h = loaded(Tab::Control, &running(), fits());
    // The state word comes from the pill's derived state ("Running", not
    // "running" while paused).
    h.get_by_label_contains("A job is active (Running");
    h.get_by_label_contains("): commands run between job lines.");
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

/// Types `line` into the console and presses Send.
fn send_line(h: &mut Harness<'static, App>, line: &str) {
    let field = h.get_by_role_and_label(Role::TextInput, "Console command");
    field.focus();
    field.type_text(line);
    h.run_steps(2);
    h.get_by_label("Send").click();
    h.run_steps(2);
}

#[test]
fn console_lines_that_change_the_machine_ask_during_a_job() {
    // (line, asks first)
    let lines = [
        ("G0 X10", true),
        ("g0 x10", true),
        ("G1 X5 F100", true),
        ("G91", true),
        ("G28", true),
        ("M3 S1000", true),
        ("$H", true),
        ("$J=G91 X1 F100", true),
        ("$X", true),
        ("x100", true),
        ("$G", false),
        ("$$", false),
        ("?", false),
        ("$#", false),
    ];
    for m in [running(), paused(PauseReason::User)] {
        let state = format!("{:?}", m.job.state);
        let mut h = loaded(Tab::Control, &m, fits());
        for (line, asks) in lines {
            clear(&h);
            send_line(&mut h, line);
            if !asks {
                assert_eq!(calls(&h, "console_send"), vec![json!({ "line": line })], "{state}: {line} goes straight through");
                continue;
            }
            assert!(calls(&h, "console_send").is_empty(), "{state}: {line} waits for an answer");
            h.get_by_label(&format!("Send {line} now?"));
            // Cancel sends nothing and closes the question …
            h.get_by_label("Don't send").click();
            h.run_steps(2);
            assert!(calls(&h, "console_send").is_empty(), "{state}: {line} cancelled");
            assert!(h.query_by_label(&format!("Send {line} now?")).is_none());
            // … Send anyway sends it as typed, once.
            send_line(&mut h, line);
            h.get_by_label("Send anyway").click();
            h.run_steps(2);
            assert_eq!(calls(&h, "console_send"), vec![json!({ "line": line })], "{state}: {line} sent after the answer");
        }
    }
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


fn tool_change_paused() -> MachineState {
    paused(PauseReason::ToolChange { tool: 2, line: 9 })
}

fn jog_request() -> Value {
    json!({ "id": 3, "op": "jog", "summary": "jog X+10", "args": { "x": 10.0 }, "age_s": 1.0, "state": "pending" })
}

/// Clicks Stop now (and Stop job when a job is active) in the safety
/// cluster while the dialog `title` is open, and checks each call went out.
fn stops_work_over(h: &mut Harness<'static, App>, bar: &str, title: &str, job: bool) {
    assert!(h.get_all_by_label(title).count() >= 1, "the dialog {title:?} is open");
    clear(h);
    live_button(h, bar, "Stop now");
    if job {
        live_button(h, bar, "Stop job");
        get_within(h, bar, "Stop job").click();
        h.run_steps(2);
        assert_eq!(calls(h, "job_stop"), vec![json!({})], "{title}: Stop job under the dialog (UX-02)");
    }
    get_within(h, bar, "Stop now").click();
    h.run_steps(2);
    assert_eq!(calls(h, "soft_reset"), vec![json!({})], "{title}: Stop now under the dialog (UX-02)");
}

#[test]
fn stop_job_and_stop_now_stay_clickable_with_every_dialog_open() {
    for (w, hh, bar) in [(1600.0, 1000.0, "Top bar"), (800.0, 900.0, "Safety actions")] {
        // Agent approval during a job.
        let mut st = with_file(&running());
        st["approvals"] = json!([jog_request()]);
        let mut h = harness_sized(Tab::Control, st, w, hh);
        stops_work_over(&mut h, bar, "Agent wants to move the machine", true);

        // Zero all, at a tool change: only Z may change there (UX-H3).
        let mut h = harness_sized(Tab::Control, with_file(&tool_change_paused()), w, hh);
        // After the change, where Z may be set.
        tc(&mut h, json!(["change"]), json!(["change"]));
        h.state_mut().run_action("zero_all", &Some(tool_change_paused()), None);
        h.run_steps(2);
        stops_work_over(&mut h, bar, "Set work zero for Z here?", true);

        // Disconnect during a job.
        let mut h = harness_sized(Tab::Control, with_file(&running()), w, hh);
        h.get_by_label_contains("127.0.0.1:23").click();
        h.run_steps(2);
        h.get_by_label("Disconnect").click();
        h.run_steps(3);
        stops_work_over(&mut h, bar, "Disconnect while a job runs?", true);

        // Sleep (Info tab), with nothing running.
        let mut h = harness_sized(Tab::Info, status(&machine("Idle")), w, hh);
        h.get_by_label("Sleep").click_accesskit();
        h.run_steps(2);
        stops_work_over(&mut h, bar, "Put the controller to sleep?", false);
    }
    // Run from line N (the "Start at line N?" question), and unsaved
    // firmware settings, at the wide size.
    // The last job stopped at line 13: the card offers a restart at line 3
    // (UI plan C2: "After Stop job: 'Run from line N…' in the summary,
    // reusing the confirm").
    let mut h = loaded(Tab::Control, &running(), fits());
    let mut stopped = running();
    stopped.job.state = JobState::Stopped;
    stopped.status.state = "Idle".into();
    stopped.job.current_line = 13;
    set_status(&mut h, with_file(&stopped));
    h.get_by_label("Run from line 3…").click();
    h.run_steps(2);
    assert!(calls(&h, "job_run").is_empty());
    stops_work_over(&mut h, "Top bar", "Run from line 3?", false);

    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    h.state().be.shared.lock().unwrap().slots.insert("settings".into(), json!([{ "key": 6, "value": "0", "name": "Invert probe pin", "unit": "", "kind": "bool", "group": "Probing" }]));
    settings_page(&mut h, "Firmware");
    h.get_by_label("Invert probe pin on or off").click_accesskit();
    h.run_steps(2);
    h.get_by_role_and_label(Role::Tab, "Control").click();
    h.run_steps(2);
    stops_work_over(&mut h, "Top bar", "1 setting change is not applied", false);
}

#[test]
fn hold_toggle_resumes_only_through_the_normal_checks() {
    // A dialog is open: Ctrl+8 does not resume through it (M2).
    let m = paused(PauseReason::User);
    let mut st = with_file(&m);
    st["approvals"] = json!([jog_request()]);
    let mut h = harness(Tab::Control, st);
    chord(&mut h, Modifiers::CTRL, Key::Num8);
    assert!(calls(&h, "job_resume").is_empty(), "no resume through a dialog");
    // Typing in the console: Ctrl+8 does not resume either …
    let mut h = loaded(Tab::Control, &m, fits());
    let field = h.get_by_role_and_label(Role::TextInput, "Console command");
    field.focus();
    field.type_text("G0");
    h.run_steps(2);
    chord(&mut h, Modifiers::CTRL, Key::Num8);
    assert!(calls(&h, "job_resume").is_empty(), "no resume while typing");
    // … nor with shortcuts off.
    let mut h = loaded(Tab::Control, &m, fits());
    patch_config(&mut h, json!({ "shortcuts_enabled": false }));
    chord(&mut h, Modifiers::CTRL, Key::Num8);
    assert!(calls(&h, "job_resume").is_empty(), "no resume with shortcuts off");
    // The hold half still works in all of these.
    let mut st = with_file(&running());
    st["approvals"] = json!([jog_request()]);
    let mut h = harness(Tab::Control, st);
    chord(&mut h, Modifiers::CTRL, Key::Num8);
    assert_eq!(calls(&h, "feed_hold").len(), 1, "Ctrl+8 holds through a dialog");
}

#[test]
fn space_pauses_a_running_job_even_with_a_focused_slider() {
    let mut h = loaded(Tab::Control, &running(), fits());
    reveal(&mut h, "Feed override");
    h.get_by_label("Feed override").focus();
    h.run_steps(2);
    h.key_press(Key::Space);
    h.run_steps(3);
    assert_eq!(calls(&h, "job_pause").len(), 1, "Space pauses over a focused control (M9)");
    // In a text box Space is a space.
    let field = h.get_by_role_and_label(Role::TextInput, "Console command");
    field.focus();
    h.run_steps(1);
    h.key_press(Key::Space);
    h.run_steps(3);
    assert_eq!(calls(&h, "job_pause").len(), 1, "no pause while typing");
}

#[test]
fn console_asks_before_an_axis_word_during_a_paused_job() {
    let mut h = loaded(Tab::Control, &paused(PauseReason::User), fits());
    for line in ["X100", "N10 G0 X5"] {
        let field = h.get_by_role_and_label(Role::TextInput, "Console command");
        field.focus();
        field.type_text(line);
        h.run_steps(2);
        h.get_by_label("Send").click();
        h.run_steps(2);
        assert!(calls(&h, "console_send").is_empty(), "{line} waits for Send anyway (M10)");
        h.get_by_label(&format!("Send {line} now?"));
        h.get_by_label("Don't send").click();
        h.run_steps(2);
    }
}

#[test]
fn run_says_why_it_is_off_without_hover() {
    let dry = json!({ "ok": false, "blocking": [{ "id": "out_of_bounds_x", "message": "X goes 12 mm past the right end" }], "warnings": [] });
    let h = loaded(Tab::Control, &machine("Idle"), dry);
    assert!(disabled(&h, "Run"));
    // Touch and gloves have no hover: the first reason is a visible line.
    // UI plan C3: the fit-check message is "shown once", in its own list.
    let line = h.get_by_label("· X goes 12 mm past the right end").rect();
    assert!(rect_of(&h, "Program panel").contains_rect(line), "{line:?} in the program card");
}

#[test]
fn after_a_limit_alarm_the_program_card_follows_the_banner() {
    let mut m = machine("Alarm");
    m.alarm = Some(xsender_core::state::AlarmInfo { code: 1, title: "Hard limit".into(), help: String::new() });
    let dry = json!({ "ok": false, "blocking": [{ "id": "alarm", "message": "The machine is in alarm" }], "warnings": [] });
    let h = loaded(Tab::Control, &m, dry);
    // The banner's one next step (unlock and jog away); the card does not
    // offer a different one.
    h.get_by_label("Unlock and jog away");
    assert!(h.query_by_label("Home now").is_none(), "no second, different next step");
    // One sentence, so it never breaks between two labels (VD M-2), and
    // without the daemon's generic "Home or unlock first" (UX N-L4).
    let line = h.get_by_label("· The machine is in alarm – see the alarm banner").rect();
    assert!(rect_of(&h, "Program panel").contains_rect(line), "{line:?} in the program card");
}

#[test]
fn a_stopped_job_is_a_plain_end_not_a_pause() {
    let mut m = running();
    m.job.state = JobState::Stopped;
    m.status.state = "Idle".into();
    let h = loaded(Tab::Control, &m, fits());
    h.get_by_label_contains("Stopped · line 3/6");
    // No time left and no Big progress after the end.
    assert!(h.query_all_by_label_contains(" · left ").next().is_none(), "no stale time left");
    assert!(h.query_by_label("Big progress").is_none(), "no dead control");
}

#[test]
fn a_bound_cycle_start_key_resumes_through_the_same_checks() {
    // `cycle_start` has no key by default, but one can be bound. On a
    // paused job it would resume the daemon past every check (H-2): it now
    // goes through the same resume as Ctrl+8 and the Resume button.
    let bind = json!({ "shortcuts": { "cycle_start": "F5" } });
    // A rejected line: the key asks before skipping, it does not resume.
    let m = paused(PauseReason::Error { code: 25, line: 4, text: "Repeated word".into() });
    let mut h = loaded(Tab::Control, &m, fits());
    patch_config(&mut h, bind.clone());
    chord(&mut h, Modifiers::NONE, Key::F5);
    for op in ["cycle_start", "job_resume"] {
        assert!(calls(&h, op).is_empty(), "error pause: no {op}");
    }
    h.get_by_label_contains("Skip line 4?");
    // A tool change with a step left: Continue stays shut.
    let mut h = loaded(Tab::Control, &tool_change_paused(), fits());
    patch_config(&mut h, bind.clone());
    tc(&mut h, json!(["change", "set_z"]), json!(["change"]));
    chord(&mut h, Modifiers::NONE, Key::F5);
    for op in ["cycle_start", "job_resume", "toolchange_continue"] {
        assert!(calls(&h, op).is_empty(), "tool change: no {op}");
    }
    // A rejected line while the planner still runs its queued moves (the
    // controller reads Run): no raw cycle start, no resume, no skip (H-1).
    let mut m = paused(PauseReason::Error { code: 25, line: 4, text: "Repeated word".into() });
    m.status.state = "Run".into();
    let mut h = loaded(Tab::Control, &m, fits());
    patch_config(&mut h, bind.clone());
    chord(&mut h, Modifiers::NONE, Key::F5);
    for op in ["cycle_start", "job_resume"] {
        assert!(calls(&h, op).is_empty(), "error pause while Run: no {op}");
    }
    assert!(h.query_by_label_contains("Skip line 4?").is_none(), "error pause while Run: no skip question");
    // A tool change whose snapshot still reads Jog (just after a jog), Z
    // not set: nothing goes on.
    let mut m = tool_change_paused();
    m.status.state = "Jog".into();
    let mut h = loaded(Tab::Control, &m, fits());
    patch_config(&mut h, bind.clone());
    tc(&mut h, json!(["change", "set_z"]), json!(["change"]));
    chord(&mut h, Modifiers::NONE, Key::F5);
    for op in ["cycle_start", "job_resume", "toolchange_continue"] {
        assert!(calls(&h, op).is_empty(), "tool change while Jog: no {op}");
    }
    // A stopping job: nothing goes on either.
    let mut m = paused(PauseReason::User);
    m.job.state = JobState::Stopping;
    m.status.state = "Hold:0".into();
    let mut h = loaded(Tab::Control, &m, fits());
    patch_config(&mut h, bind.clone());
    chord(&mut h, Modifiers::NONE, Key::F5);
    for op in ["cycle_start", "job_resume"] {
        assert!(calls(&h, op).is_empty(), "stopping job: no {op}");
    }
    // No machine snapshot at all: the key does not guess.
    let mut h = harness(Tab::Control, Value::Null);
    patch_config(&mut h, bind.clone());
    chord(&mut h, Modifiers::NONE, Key::F5);
    assert!(calls(&h, "cycle_start").is_empty(), "no snapshot: no cycle_start");
    // A feed hold with no job: the key is a plain cycle start.
    let mut h = harness(Tab::Control, status(&machine("Hold:0")));
    patch_config(&mut h, bind);
    chord(&mut h, Modifiers::NONE, Key::F5);
    assert_eq!(calls(&h, "cycle_start"), vec![json!({})]);
}

#[test]
fn a_bound_cycle_start_key_waits_for_a_stop_without_a_job() {
    // Between rest and reset the state can read Idle for a moment.
    for state in ["Hold:0", "Idle"] {
        let mut m = machine(state);
        m.stopping = true;
        let mut h = harness(Tab::Control, status(&m));
        patch_config(&mut h, json!({ "shortcuts": { "cycle_start": "F5" } }));
        chord(&mut h, Modifiers::NONE, Key::F5);
        assert!(calls(&h, "cycle_start").is_empty(), "{state}: nothing is sent");
        assert!(h.query_by_label_contains("The machine is stopping").is_some(), "{state}: it says why");
    }
}

#[test]
fn a_bound_cycle_start_key_refuses_without_a_connection() {
    // A last snapshot that reads Disconnected is no machine to start:
    // the key says so instead of sending cycle_start (code L4, H35).
    let mut m = machine("Idle");
    m.connection.state = xsender_core::state::ConnState::Disconnected;
    let mut h = harness(Tab::Control, status(&m));
    patch_config(&mut h, json!({ "shortcuts": { "cycle_start": "F5" } }));
    chord(&mut h, Modifiers::NONE, Key::F5);
    assert!(calls(&h, "cycle_start").is_empty(), "disconnected: no cycle_start");
    h.get_by_label_contains("Connect a machine first");
}

#[test]
fn a_zero_question_that_closes_by_itself_says_why() {
    // The machine starts moving while "Set work zero…?" is open: the
    // question goes, with the reason, not silently (code L2).
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    h.get_by_label("Zero all").click();
    h.run_steps(2);
    h.get_by_label("Set work zero for all axes here?");
    set_status(&mut h, status(&machine("Jog")));
    h.run_steps(2);
    assert!(h.query_by_label("Set work zero for all axes here?").is_none());
    h.get_by_label_contains("Wait until the machine stops moving");
    assert!(calls(&h, "zero").is_empty());
}

#[test]
fn firmware_writes_wait_for_a_paused_job() {
    // A paused job's controller reads Idle, but writing steps or rates
    // would change every move left in the job (M-1).
    let mut m = paused(PauseReason::User);
    for (k, v) in [(130, "460"), (131, "460"), (132, "100")] {
        m.settings.insert(k, v.into());
    }
    let mut h = harness(Tab::Settings, with_file(&m));
    patch_config(&mut h, json!({ "machine_profile": "twotrees_ttc450_ultra" }));
    settings_page(&mut h, "Machine");
    h.run_steps(2);
    assert!(disabled(&h, "Write these firmware values…"));
    h.get_by_label("Write these firmware values…").click();
    h.run_steps(2);
    assert!(h.query_by_label("Write now").is_none());
    h.get_by_label_contains("Writing firmware values is off");
    // The rotary page's save writes steps per degree ($103).
    let mut m = paused(PauseReason::User);
    m.connection.axes = Some("XYZA".into());
    m.status.a = Some(0.0);
    let mut h = harness(Tab::Tools, with_file(&m));
    patch_config(&mut h, json!({ "rotary": { "show_tab": true } }));
    h.get_by_label("Rotary").click();
    h.run_steps(3);
    h.get_by_label("Setup").click();
    h.run_steps(2);
    assert!(disabled(&h, "Save rotary settings"));
    h.get_by_label("Save rotary settings").click();
    h.run_steps(2);
    assert!(calls(&h, "rotary_settings").is_empty());
}

#[test]
fn hold_is_there_while_jogging_at_a_tool_change() {
    // A jog at a tool change (or an M0 pause) still needs its feed hold:
    // the slot shows Hold while the controller moves, and Ctrl+8 holds
    // (UX-M3).
    let mut m = tool_change_paused();
    m.status.state = "Jog".into();
    let mut h = loaded(Tab::Control, &m, fits());
    tc(&mut h, json!(["change"]), json!([]));
    let bar = rect_of(&h, "Top bar");
    assert!(h.query_all_by_label("Continue job").all(|n| !bar.contains_rect(n.rect())), "no Continue job in the top bar while it jogs");
    get_within(&h, "Top bar", "Hold").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "feed_hold"), vec![json!({})]);
    chord(&mut h, Modifiers::CTRL, Key::Num8);
    assert_eq!(calls(&h, "feed_hold").len(), 2, "Ctrl+8 holds the jog");
    assert!(calls(&h, "toolchange_continue").is_empty() && calls(&h, "cycle_start").is_empty());
    // Stopped: Continue job is back in the same slot.
    set_status(&mut h, with_file(&tool_change_paused()));
    get_within(&h, "Top bar", "Continue job");
}

#[test]
fn stop_spindle_during_a_running_job_asks_first() {
    // M5 mid-cut with the feed still moving can break the bit (L-10).
    let mut m = running();
    m.status.accessories.spindle_cw = true;
    m.status.spindle_rpm = 12000.0;
    let mut h = loaded(Tab::Control, &m, fits());
    reveal(&mut h, "Stop spindle");
    h.get_by_label("Stop spindle").click();
    h.run_steps(2);
    assert!(calls(&h, "spindle").is_empty(), "asks first");
    h.get_by_label("Stop the spindle while the job runs?");
    assert!(h.get_by_label("Keep it on").is_focused(), "the safe choice has the focus");
    // Stop job and Stop now still work over the question.
    live_button(&h, "Top bar", "Stop now");
    // The dialog's Stop spindle (the panel has one too).
    let panel = rect_of(&h, "Machine panel");
    let risky = h.query_all_by_role_and_label(Role::Button, "Stop spindle").find(|n| !panel.contains_rect(n.rect())).expect("the dialog's Stop spindle");
    risky.click();
    h.run_steps(2);
    assert_eq!(calls(&h, "spindle"), vec![json!({ "state": "off" })]);
    // Paused or idle: at once.
    let mut h = loaded(Tab::Control, &paused(PauseReason::User), fits());
    reveal(&mut h, "Stop spindle");
    h.get_by_label("Stop spindle").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "spindle"), vec![json!({ "state": "off" })]);
}

#[test]
fn the_distance_view_never_covers_the_tool_change_steps() {
    let mut cfg = test_config();
    cfg.big_progress = true;
    let mut h = harness_with_config(Tab::Control, with_file(&running()), 1600.0, 1000.0, cfg);
    h.run_steps(2);
    rect_of(&h, "Distance view");
    set_status(&mut h, with_file(&tool_change_paused()));
    tc(&mut h, json!(["change"]), json!([]));
    rect_of(&h, "Tool change card");
    assert!(h.query_by_label("Distance view").is_none(), "the steps come first (UX-M9)");
}

#[test]
fn the_console_keeps_the_keyboard_after_any_enter() {
    let mut h = loaded(Tab::Control, &machine("Idle"), fits());
    let field = h.get_by_role_and_label(Role::TextInput, "Console command");
    field.focus();
    h.run_steps(2);
    // An empty line: nothing is sent, and the line keeps the keyboard.
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(h.get_by_role_and_label(Role::TextInput, "Console command").is_focused(), "Enter on an empty line keeps the focus (UX-M10)");
    // So "G0 F500" typed next is text, not Shift+F (go to XY zero).
    h.get_by_role_and_label(Role::TextInput, "Console command").type_text("G0 F500");
    h.run_steps(2);
    chord(&mut h, Modifiers::SHIFT, Key::F);
    assert!(calls(&h, "goto_zero").is_empty());
    assert_eq!(h.get_by_role_and_label(Role::TextInput, "Console command").value().as_deref(), Some("G0 F500"));
}

#[test]
fn a_dialog_dropped_by_its_gate_focuses_the_safe_button_next_time() {
    // The zero question goes when the machine starts moving; asked again
    // later, Cancel has the focus again (L-3).
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    h.get_by_label("Zero all").click();
    h.run_steps(2);
    assert!(h.get_by_label("Cancel").is_focused());
    set_status(&mut h, status(&machine("Jog")));
    assert!(h.query_by_label("Set work zero for all axes here?").is_none());
    set_status(&mut h, status(&machine("Idle")));
    h.get_by_label("Zero all").click();
    h.run_steps(2);
    h.get_by_label("Set work zero for all axes here?");
    assert!(h.get_by_label("Cancel").is_focused(), "Enter must not set zero");
}
