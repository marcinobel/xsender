//! Window tests: the tool change helper, its settings and the firmware
//! acknowledge shortcut.

mod common;
use common::*;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{json, Value};
use xsender_core::state::{JobState, PauseReason};
use xsender_ui::app::Tab;

fn paused(steps: Value, done: Value) -> egui_kittest::Harness<'static, xsender_ui::app::App> {
    let mut m = machine("Idle");
    m.job.state = JobState::Paused;
    m.job.total_lines = 20;
    m.job.pause_reason = Some(PauseReason::ToolChange { tool: 2, line: 9 });
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    h.state().be.shared.lock().unwrap().slots.insert("canned:file_text".into(), json!({ "text": "T2 M6\nG0 X1\n", "revision": 7 }));
    let mut st = status(&m);
    st["file"] = json!({ "name": "two-tools.nc", "revision": 7, "info": { "total_lines": 20 } });
    set_status(&mut h, st);
    canned(&mut h, steps, done);
    h
}

/// A tool change with a strategy named by the helper, on a program that
/// sets `modes` ("G21 G90", "G20 G90", …) before its M6 on line 3.
fn paused_with(strategy: &str, modes: &str, done: Value, spindle_on: bool) -> egui_kittest::Harness<'static, xsender_ui::app::App> {
    paused_sized(strategy, modes, json!(["change"]), done, spindle_on, (1600.0, 1000.0))
}

/// The machine at the tool change of `paused_with` (T2, line 3).
fn at_tool_change(state: &str) -> xsender_core::state::MachineState {
    let mut m = machine(state);
    m.job.state = JobState::Paused;
    m.job.total_lines = 4;
    m.job.pause_reason = Some(PauseReason::ToolChange { tool: 2, line: 3 });
    m
}

/// Puts `m` in front of the window with `paused_with`'s program.
fn show(h: &mut egui_kittest::Harness<'static, xsender_ui::app::App>, m: &xsender_core::state::MachineState) {
    let mut st = status(m);
    st["file"] = json!({ "name": "two-tools.nc", "revision": 7, "info": { "total_lines": 4 } });
    set_status(h, st);
}

/// `paused_with` with the helper's steps and a window size of its own.
fn paused_sized(strategy: &str, modes: &str, steps: Value, done: Value, spindle_on: bool, (w, hh): (f32, f32)) -> egui_kittest::Harness<'static, xsender_ui::app::App> {
    let mut m = machine("Idle");
    m.job.state = JobState::Paused;
    m.job.total_lines = 4;
    m.job.pause_reason = Some(PauseReason::ToolChange { tool: 2, line: 3 });
    if spindle_on {
        m.status.accessories.spindle_cw = true;
        m.status.spindle_rpm = 12000.0;
    }
    let mut h = harness_sized(Tab::Control, status(&machine("Idle")), w, hh);
    let text = format!("{modes}\nM3 S12000\nT2 M6\nG0 X1\n");
    h.state().be.shared.lock().unwrap().slots.insert("canned:file_text".into(), json!({ "text": text, "revision": 7 }));
    let mut st = status(&m);
    st["file"] = json!({ "name": "two-tools.nc", "revision": 7, "info": { "total_lines": 4 } });
    set_status(&mut h, st);
    {
        let mut s = h.state().be.shared.lock().unwrap();
        let t = json!({ "active": true, "tool": 2, "line": 3, "count": 1, "strategy": strategy, "steps": steps, "done": done });
        s.slots.insert("canned:toolchange_status".into(), t.clone());
        s.slots.insert("tc".into(), t);
    }
    h.run_steps(4);
    h
}

/// Plan A1 "One probe-start step for every probe button": a probe button
/// opens "Before probing"; this answers it with the two-step start without
/// a circuit test.
fn start_untested(h: &mut egui_kittest::Harness<'static, xsender_ui::app::App>) {
    h.get_by_label("Start without testing…").click_accesskit();
    h.run_steps(2);
    h.get_by_label("Yes, start probing").click_accesskit();
    h.run_steps(2);
}

fn canned(h: &mut egui_kittest::Harness<'static, xsender_ui::app::App>, steps: Value, done: Value) {
    {
        let mut s = h.state().be.shared.lock().unwrap();
        let t = json!({ "active": true, "tool": 2, "line": 9, "steps": steps, "done": done });
        s.slots.insert("canned:toolchange_status".into(), t.clone());
        s.slots.insert("tc".into(), t);
    }
    h.run_steps(3);
}

#[test]
fn helper_walks_through_the_steps_and_guards_continue() {
    let mut h = paused(json!(["probe_initial", "manual_location", "change", "probe_new"]), json!([]));
    // A focused card over the view, and a one-line summary in the program card.
    get_within(&h, "Tool change card", "Tool change · T2 · line 9");
    let panel = rect_of(&h, "Program panel");
    assert!(h.query_all_by_label("Tool change · T2 · line 9").any(|n| panel.contains_rect(n.rect())));
    h.get_by_label("Step 1 of 4: Measure the old tool");
    h.get_by_label("0 of 4 steps done");
    h.get_by_label("Finish the steps above before the job goes on.");
    get_within(&h, "Tool change card", "Continue job").click();
    h.run_steps(2);
    assert!(calls(&h, "toolchange_continue").is_empty(), "continue waits for the steps");
    // The card has the job's actions; the program card keeps only its
    // one-line summary (no second Continue job or Stop job there).
    assert!(get_within(&h, "Tool change card", "Continue job").accesskit_node().is_disabled());
    assert!(h.query_by_label("Resume").is_none());
    let panel = rect_of(&h, "Program panel");
    for b in ["Continue job", "Stop job"] {
        assert!(!h.query_all_by_label(b).any(|n| panel.contains_rect(n.rect())), "no {b} in the program card");
    }
    h.get_by_label("Measure the old tool").click();
    h.run_steps(2);
    start_untested(&mut h);
    assert_eq!(last(&h, "toolchange_step"), json!({ "step": "probe_initial" }));
    canned(&mut h, json!(["probe_initial", "manual_location", "change", "probe_new"]), json!(["probe_initial", "manual_location"]));
    h.get_by_label("The spindle is off. Put in tool T2, then press I changed the tool.");
    h.get_by_label("2 of 4 steps done");
    // The step before can be done again.
    h.get_by_label("Redo previous step").click();
    h.run_steps(2);
    assert_eq!(last(&h, "toolchange_step"), json!({ "step": "manual_location" }));
    h.get_by_label("I changed the tool").click();
    h.run_steps(2);
    assert_eq!(last(&h, "toolchange_step"), json!({ "step": "change" }));
    canned(&mut h, json!(["probe_initial", "manual_location", "change", "probe_new"]), json!(["probe_initial", "manual_location", "change"]));
    h.get_by_label("Measure the new tool").click();
    h.run_steps(2);
    start_untested(&mut h);
    assert_eq!(last(&h, "toolchange_step"), json!({ "step": "probe_new" }));
    canned(&mut h, json!(["probe_initial", "manual_location", "change", "probe_new"]), json!(["probe_initial", "manual_location", "change", "probe_new"]));
    h.get_by_label("The job goes back to where it stopped and goes on.");
    assert!(!get_within(&h, "Tool change card", "Continue job").accesskit_node().is_disabled());
    get_within(&h, "Tool change card", "Continue job").click();
    h.run_steps(2);
    assert_eq!(last(&h, "toolchange_continue"), json!({}));
    assert!(calls(&h, "job_resume").is_empty(), "a tool change goes on through the helper only");
}

#[test]
fn skipping_needs_a_second_click_and_steps_can_hide() {
    let mut h = paused(json!(["change", "set_z"]), json!(["change"]));
    h.get_by_label("Probe the work surface").click();
    h.run_steps(2);
    start_untested(&mut h);
    assert_eq!(last(&h, "toolchange_step"), json!({ "step": "probe_plate" }));
    h.get_by_label("Zero Z here (paper method)").click();
    h.run_steps(2);
    assert_eq!(last(&h, "toolchange_step"), json!({ "step": "zero_here" }));
    h.get_by_label("Skip the steps…").click();
    h.run_steps(2);
    h.get_by_label("Z may be wrong for the new tool.");
    h.get_by_label("Go on anyway").click();
    h.run_steps(2);
    assert_eq!(last(&h, "toolchange_continue"), json!({ "force": true }));
    h.get_by_label("Hide steps").click();
    h.run_steps(2);
    assert!(h.query_by_label("Probe the work surface").is_none());
    assert!(h.query_by_label("Tool change card").is_none(), "the card folds away");
    // UI plan B3b: "Hold and Stop job only in the safety cluster".
    get_within(&h, "Top bar", "Stop job").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "job_stop").len(), 1);
    h.get_by_label("Show steps").click();
    h.run_steps(2);
    get_within(&h, "Tool change card", "Continue job");
}

#[test]
fn card_stop_job_and_mini_jog() {
    let mut h = paused(json!(["change", "set_z"]), json!(["change"]));
    get_within(&h, "Tool change card", "Stop job").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "job_stop").len(), 1);
    // Z can be cleared without leaving the card.
    h.get_by_label_contains("Raise Z").click();
    h.run_steps(2);
    assert!(last(&h, "jog")["z"].as_f64().unwrap() > 0.0);
    h.get_by_label_contains("Lower Z").click();
    h.run_steps(2);
    assert!(last(&h, "jog")["z"].as_f64().unwrap() < 0.0);
    // The card sits over the view, clear of both side cards.
    let card = rect_of(&h, "Tool change card");
    for side in ["Program panel", "Machine panel"] {
        assert!(!card.intersects(rect_of(&h, side)), "the card overlaps the {side}");
    }
}

#[test]
fn first_tool_choice() {
    let mut h = paused(json!(["choose"]), json!([]));
    h.get_by_label("No length is known yet. Measure the old tool and the new one, or only the new one?");
    h.get_by_label("Only the new tool's length").click();
    h.run_steps(2);
    assert_eq!(last(&h, "toolchange_step"), json!({ "step": "choose_probe_only" }));
}

#[test]
fn settings_choose_strategy_positions_first_tool_and_code() {
    let mut m = machine("Idle");
    m.status.mpos = [-280.0, -280.0, -30.0];
    let mut h = harness(Tab::Settings, status(&m));
    settings_page(&mut h, "Tool change");
    h.run_steps(2);
    h.get_by_label("Fixed tool sensor").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "toolchange": { "strategy": "fixed_sensor" } } }));
    patch_config(&mut h, json!({ "toolchange": { "strategy": "fixed_sensor" } }));
    h.get_by_label("Use current position for Sensor (machine)").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "toolchange": { "sensor_position": [-280.0, -280.0, -30.0] } } }));
    h.get_by_label("Ask me").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "toolchange": { "first_tool": "prompt" } } }));
    h.get_by_label("Offer a move to a handy change spot").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "toolchange": { "move_to_manual": true } } }));
    // Plan 2026-12-16 A1b: "Settings › Tool change 'Measure tool length
    // now' goes through the same step" – the "Before probing" step first.
    h.get_by_label("Measure tool length now").click_accesskit();
    h.run_steps(2);
    assert!(calls(&h, "tool_length_probe").is_empty(), "the start step opens first");
    h.get_by_label("Start without testing…").click_accesskit();
    h.run_steps(2);
    h.get_by_label("Yes, start probing").click_accesskit();
    h.run_steps(2);
    assert_eq!(calls(&h, "tool_length_probe").len(), 1);
    assert!(h.query_by_label("Do not wait for me (pause: no message; code: run both parts at once)").is_none());
    patch_config(&mut h, json!({ "toolchange": { "strategy": "code" } }));
    h.get_by_label("Do not wait for me (pause: no message; code: run both parts at once)").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "toolchange": { "skip_dialog": true } } }));
    h.get_by_label("Also send M6 to the controller as it is").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "toolchange": { "passthrough": true } } }));
    h.get_by_label("Before the change");
    h.get_by_label("After the change");
}

/// Hazard H34: the numbers are inches, and the settings are in mm.
#[test]
fn a_position_in_inches_is_not_saved_for_the_sensor_or_the_change_spot() {
    let mut m = machine("Idle");
    m.status.mpos = [-11.0, -11.0, -1.2];
    m.settings.insert(13, "1".into());
    let mut h = harness(Tab::Settings, status(&m));
    settings_page(&mut h, "Tool change");
    h.run_steps(2);
    patch_config(&mut h, json!({ "toolchange": { "strategy": "fixed_sensor", "move_to_manual": true } }));
    let before = calls(&h, "config_set").len();
    let buttons = ["Use current position for Sensor (machine)", "Use current position for Change spot (machine)"];
    for label in buttons {
        h.get_by_label(label).click_accesskit();
        h.run_steps(2);
        assert_eq!(calls(&h, "config_set").len(), before, "{label}: {:?}", calls(&h, "config_set"));
    }
    m.settings.insert(13, "0".into());
    set_status(&mut h, status(&m));
    for label in buttons {
        h.get_by_label(label).click_accesskit();
        h.run_steps(2);
    }
    assert_eq!(calls(&h, "config_set").len(), before + 2, "in mm both buttons save the place");
}

/// The reason must not need a mouse.
#[test]
fn the_settings_say_why_the_position_buttons_are_off() {
    let mut m = machine("Idle");
    m.settings.insert(13, "1".into());
    let mut h = harness(Tab::Settings, status(&m));
    settings_page(&mut h, "Tool change");
    patch_config(&mut h, json!({ "toolchange": { "strategy": "fixed_sensor", "move_to_manual": true } }));
    let why = "\"Use current position\" is off: the machine reports in inches. Type $13=0 in the console first.";
    assert!(h.query_by_label(why).is_some(), "no visible reason");
    m.settings.insert(13, "0".into());
    set_status(&mut h, status(&m));
    assert!(h.query_by_label(why).is_none());
}

/// An Undo would move Z zero back while the job waits, and the job would go on
/// with it; zero may not change there by hand either.
#[test]
fn a_probe_in_a_waiting_job_offers_no_undo() {
    let mut m = machine("Idle");
    m.job.state = JobState::Paused;
    m.job.total_lines = 4;
    m.job.pause_reason = Some(PauseReason::User);
    let mut h = harness(Tab::Probe, status(&m));
    h.state().be.shared.lock().unwrap().slots.insert("canned:probe".into(), json!({ "ok": true }));
    h.run_steps(3);
    h.get_by_label("Probe…").click();
    h.run_steps(2);
    h.get_by_label("Start without testing…").click();
    h.run_steps(2);
    h.get_by_label("Yes, start probing").click();
    h.run_steps(3);
    assert_eq!(calls(&h, "probe"), vec![json!({ "kind": "z" })]);
    h.get_by_label_contains("Zero set");
    assert!(h.query_by_label("Undo the probe zero").is_none());
}

#[test]
fn acknowledge_shortcut_only_in_tool_state() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    chord(&mut h, egui::Modifiers { ctrl: true, alt: true, mac_cmd: true, command: true, shift: false }, egui::Key::A);
    assert!(calls(&h, "toolchange_ack").is_empty());
    set_status(&mut h, status(&machine("Tool")));
    chord(&mut h, egui::Modifiers { ctrl: true, alt: true, mac_cmd: true, command: true, shift: false }, egui::Key::A);
    assert_eq!(calls(&h, "toolchange_ack").len(), 1);
}

#[test]
fn step_buttons_and_go_on_anyway_wait_while_busy_or_held() {
    let mut h = paused(json!(["change", "set_z"]), json!(["change"]));
    h.get_by_label("Skip the steps…").click();
    h.run_steps(2);
    // A step is still running (M4): nothing new starts.
    h.state().be.shared.lock().unwrap().busy.insert("toolchange_step".into(), std::time::Instant::now());
    h.run_steps(2);
    for b in ["Go on anyway", "Probe the work surface", "Zero Z here (paper method)"] {
        assert!(h.get_by_label(b).accesskit_node().is_disabled(), "{b} waits for the running step");
    }
    h.get_by_label("Go on anyway").click();
    h.run_steps(2);
    assert!(calls(&h, "toolchange_continue").is_empty());
    // The controller holds (M5): the same.
    h.state().be.shared.lock().unwrap().busy.clear();
    let mut held = machine("Hold:0");
    held.job.state = JobState::Paused;
    held.job.total_lines = 20;
    held.job.pause_reason = Some(PauseReason::ToolChange { tool: 2, line: 9 });
    let mut st = status(&held);
    st["file"] = json!({ "name": "two-tools.nc", "revision": 7, "info": { "total_lines": 20 } });
    set_status(&mut h, st);
    for b in ["Go on anyway", "Probe the work surface", "Zero Z here (paper method)"] {
        assert!(h.get_by_label(b).accesskit_node().is_disabled(), "{b} waits while the controller holds");
    }
}

#[test]
fn an_old_tool_change_answer_never_opens_continue() {
    // The daemon's answer is from the last tool change (T1 at line 3), or
    // from this one before it began (count 0): Continue stays shut (H2).
    for stale in [
        json!({ "active": true, "tool": 1, "line": 3, "count": 1, "steps": ["change"], "done": ["change"] }),
        json!({ "active": true, "tool": 2, "line": 9, "count": 0, "steps": ["change"], "done": ["change"] }),
        json!({ "active": false, "tool": 2, "line": 9, "count": 1, "steps": ["change"], "done": ["change"] }),
    ] {
        let mut h = paused(json!(["change", "set_z"]), json!([]));
        {
            let mut s = h.state().be.shared.lock().unwrap();
            s.slots.insert("canned:toolchange_status".into(), stale.clone());
            s.slots.insert("tc".into(), stale.clone());
        }
        h.run_steps(3);
        assert!(get_within(&h, "Tool change card", "Continue job").accesskit_node().is_disabled(), "{stale}");
        get_within(&h, "Tool change card", "Continue job").click();
        h.run_steps(2);
        assert!(calls(&h, "toolchange_continue").is_empty(), "{stale}");
    }
    // The answer for this change with its steps done (and, with Pause, Z
    // set) does open it.
    let mut h = paused(json!(["change"]), json!([]));
    canned(&mut h, json!(["change"]), json!(["change", "set_z"]));
    get_within(&h, "Tool change card", "Continue job").click();
    h.run_steps(2);
    assert_eq!(last(&h, "toolchange_continue"), json!({}));
}

#[test]
fn a_first_tool_choice_keeps_continue_shut() {
    let mut h = paused(json!(["choose", "change"]), json!(["change"]));
    assert!(get_within(&h, "Tool change card", "Continue job").accesskit_node().is_disabled(), "choose is never done, so it gates (L1)");
    get_within(&h, "Tool change card", "Continue job").click();
    h.run_steps(2);
    assert!(calls(&h, "toolchange_continue").is_empty());
}

#[test]
fn the_change_step_waits_for_the_spindle_to_stop() {
    // Pause does not stop the spindle itself: hands must not go in while
    // it turns (UX-H2).
    let mut h = paused_with("pause", "G21 G90", json!([]), true);
    h.get_by_label_contains("The spindle is on. Stop it before you put in tool T2.");
    let changed = get_within(&h, "Tool change card", "I changed the tool");
    assert!(changed.accesskit_node().is_disabled(), "I changed the tool waits for the spindle");
    changed.click();
    h.run_steps(2);
    assert!(calls(&h, "toolchange_step").is_empty());
    get_within(&h, "Tool change card", "Stop spindle").click();
    h.run_steps(2);
    assert_eq!(last(&h, "spindle"), json!({ "state": "off" }), "M5 at once: the job is paused, not running");
    // Spindle off: the step opens.
    let mut m = machine("Idle");
    m.job.state = JobState::Paused;
    m.job.total_lines = 4;
    m.job.pause_reason = Some(PauseReason::ToolChange { tool: 2, line: 3 });
    let mut st = status(&m);
    st["file"] = json!({ "name": "two-tools.nc", "revision": 7, "info": { "total_lines": 4 } });
    set_status(&mut h, st);
    h.get_by_label("The spindle is off. Put in tool T2, then press I changed the tool.");
    get_within(&h, "Tool change card", "I changed the tool").click();
    h.run_steps(2);
    assert_eq!(last(&h, "toolchange_step"), json!({ "step": "change" }));
}

#[test]
fn pause_and_code_say_what_continue_does_and_offer_set_z() {
    for (strategy, says) in [
        ("pause", "The job goes on from where the tool is now, with the spindle as it is now. Set Z for the new tool first."),
        ("code", "Your after-change code runs, then the job goes on from where the tool is then, with the spindle as it is. Set Z for the new tool first."),
    ] {
        let mut h = paused_with(strategy, "G21 G90", json!(["change"]), false);
        // Never "goes back to where it stopped": these strategies do not (UX-H1).
        assert!(h.query_by_label("The job goes back to where it stopped and goes on.").is_none(), "{strategy}");
        h.get_by_label(says);
        get_within(&h, "Tool change card", "Set Z for the new tool");
        get_within(&h, "Tool change card", "Probe the work surface").click();
        h.run_steps(2);
        start_untested(&mut h);
        assert_eq!(last(&h, "toolchange_step"), json!({ "step": "probe_plate" }), "{strategy}");
        get_within(&h, "Tool change card", "Zero Z here (paper method)").click();
        h.run_steps(2);
        assert_eq!(last(&h, "toolchange_step"), json!({ "step": "zero_here" }), "{strategy}");
    }
    // The re-zero strategies keep their own steps and text.
    let h = paused_with("standard", "G21 G90", json!(["change"]), false);
    h.get_by_label("The job goes back to where it stopped and goes on.");
    assert!(h.query_by_label("Set Z for the new tool").is_none());
}

/// Owner decision 2026-12-13: the probe works in any pause of a job; the daemon
/// puts the modes of the job back.
#[test]
fn the_plate_works_at_a_pause_tool_change_in_any_mode() {
    for modes in ["G21 G90 G93", "G21 G90 G95"] {
        let mut h = paused_with("pause", modes, json!(["change"]), false);
        get_within(&h, "Tool change card", "Probe the work surface").click();
        h.run_steps(2);
        start_untested(&mut h);
        assert_eq!(calls(&h, "toolchange_step"), vec![json!({ "step": "probe_plate" })], "{modes}");
        h.get_by_role_and_label(egui::accesskit::Role::Tab, "Probe").click();
        h.run_steps(3);
        assert!(!h.get_by_label("Probe…").accesskit_node().is_disabled(), "{modes}");
    }
}

/// Owner decision 2026-12-13 (later the same day): "Refuse now, convert later":
/// a job in relative moves (G91) is not probed while it waits (issue #8).
#[test]
fn a_relative_job_is_not_probed_while_it_waits() {
    let mut h = paused_with("pause", "G21 G91", json!(["change"]), false);
    let plate = get_within(&h, "Tool change card", "Probe the work surface");
    assert!(plate.accesskit_node().is_disabled());
    h.get_by_role_and_label(egui::accesskit::Role::Tab, "Probe").click();
    h.run_steps(3);
    assert!(h.get_by_label("Probe…").accesskit_node().is_disabled());
    assert!(h.query_all_by_label_contains("relative moves (G91)").next().is_some());
    let mut m = machine("Idle");
    m.job.state = JobState::Paused;
    m.job.total_lines = 4;
    m.job.pause_reason = Some(PauseReason::User);
    m.modal = Some("G1 G54 G17 G21 G91 G94 M5 M9 T0 F600 S0".into());
    let mut h = harness(Tab::Probe, status(&m));
    h.run_steps(3);
    assert!(h.get_by_label("Probe…").accesskit_node().is_disabled());
    assert!(h.query_all_by_label_contains("relative moves (G91)").next().is_some());
}

#[test]
fn the_probe_tab_sets_z_in_a_job_paused_by_hand() {
    let mut m = machine("Idle");
    m.job.state = JobState::Paused;
    m.job.total_lines = 4;
    m.job.pause_reason = Some(PauseReason::User);
    let mut h = harness(Tab::Probe, status(&m));
    h.run_steps(3);
    h.get_by_label("Probe…").click();
    h.run_steps(2);
    h.get_by_label("Start without testing…").click();
    h.run_steps(2);
    h.get_by_label("Yes, start probing").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "probe"), vec![json!({ "kind": "z" })]);
    h.get_by_label("XYZ").click();
    h.run_steps(3);
    assert!(h.get_by_label("Probe…").accesskit_node().is_disabled(), "XYZ would move X and Y zero");
    h.get_by_label_contains("choose the Z routine");
}

#[test]
fn the_probe_tab_sets_z_at_a_tool_change() {
    // Setting Z for the new tool is part of the change: the Probe tab's Z
    // routine works there (UX-H1); X and Y may not change (UX-H3).
    let mut h = paused_with("pause", "G21 G90", json!(["change"]), false);
    h.get_by_role_and_label(egui::accesskit::Role::Tab, "Probe").click();
    h.run_steps(3);
    assert!(!h.get_by_label("Probe…").accesskit_node().is_disabled(), "Z probing is open at a tool change");
    h.get_by_label("XYZ").click();
    h.run_steps(3);
    assert!(h.get_by_label("Probe…").accesskit_node().is_disabled(), "XYZ would move X and Y zero");
    h.get_by_label_contains("choose the Z routine");
}

#[test]
fn an_answer_for_another_tool_change_is_not_reused() {
    // "Skip the steps…" asked at T2 must not carry over to the next change
    // (L-1), and Hide steps opens again for a new change (L-2).
    let mut h = paused(json!(["change", "set_z"]), json!(["change"]));
    h.get_by_label("Skip the steps…").click();
    h.run_steps(2);
    h.get_by_label("Go on anyway");
    h.get_by_label("Hide steps").click();
    h.run_steps(2);
    let mut m = machine("Idle");
    m.job.state = JobState::Paused;
    m.job.total_lines = 20;
    m.job.pause_reason = Some(PauseReason::ToolChange { tool: 3, line: 15 });
    let mut st = status(&m);
    st["file"] = json!({ "name": "two-tools.nc", "revision": 7, "info": { "total_lines": 20 } });
    set_status(&mut h, st);
    {
        let mut s = h.state().be.shared.lock().unwrap();
        let t = json!({ "active": true, "tool": 3, "line": 15, "steps": ["change", "set_z"], "done": ["change"] });
        s.slots.insert("canned:toolchange_status".into(), t.clone());
        s.slots.insert("tc".into(), t);
    }
    h.run_steps(4);
    get_within(&h, "Tool change card", "Continue job");
    assert!(h.query_by_label("Go on anyway").is_none(), "the T2 answer does not open T3's skip");
}

#[test]
fn while_the_steps_are_unknown_the_card_says_so() {
    // The helper's state has not come yet (the daemon waits for the
    // machine to stop first): the card says it is checking, makes no promise
    // about what Continue does, and offers no way past the steps (UX V-1).
    let mut h = paused(json!(["change"]), json!([]));
    {
        let mut s = h.state().be.shared.lock().unwrap();
        s.slots.remove("canned:toolchange_status");
        s.slots.remove("tc");
    }
    h.run_steps(3);
    let card = rect_of(&h, "Tool change card");
    assert!(card.contains_rect(h.get_by_label("Checking the tool-change steps…").rect()), "the card says it is checking");
    assert!(h.query_by_label_contains("goes on").is_none(), "no promise while unknown");
    assert!(h.query_by_label("Skip the steps…").is_none() && h.query_by_label("Z is unchanged…").is_none());
    let go = get_within(&h, "Tool change card", "Continue job");
    assert!(go.accesskit_node().is_disabled());
    go.click();
    h.run_steps(2);
    assert!(calls(&h, "toolchange_continue").is_empty());
    // Stop job stays.
    get_within(&h, "Tool change card", "Stop job").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "job_stop").len(), 1);
    // Once the state is in, the steps show.
    canned(&mut h, json!(["change"]), json!([]));
    h.get_by_label("Step 1 of 1: Change the tool");
    assert!(h.query_by_label("Checking the tool-change steps…").is_none());
}

#[test]
fn pause_and_code_continue_only_with_z_set_or_a_second_step() {
    // Pause and Run code do not set Z: Continue waits until the card sets
    // it, or the person says twice that Z is unchanged (UX N-M1).
    for strategy in ["pause", "code"] {
        let mut h = paused_with(strategy, "G21 G90", json!(["change"]), false);
        let go = get_within(&h, "Tool change card", "Continue job");
        assert!(go.accesskit_node().is_disabled(), "{strategy}: Continue waits for Z");
        go.click();
        h.run_steps(2);
        get_within(&h, "Top bar", "Continue job").click();
        h.run_steps(2);
        chord(&mut h, egui::Modifiers::CTRL, egui::Key::Num8);
        assert!(calls(&h, "toolchange_continue").is_empty(), "{strategy}: no continue without Z");
        // The deliberate way on: two steps.
        h.get_by_label("Z is unchanged…").click();
        h.run_steps(2);
        assert!(calls(&h, "toolchange_continue").is_empty(), "{strategy}: the first step only asks");
        h.get_by_label("Only if the new tool cuts at the old tool's Z.");
        h.get_by_label("Z is unchanged – go on").click();
        h.run_steps(2);
        assert_eq!(calls(&h, "toolchange_continue"), vec![json!({})], "{strategy}");
        // With Z set, Continue opens by itself.
        let mut h = paused_with(strategy, "G21 G90", json!(["change", "set_z"]), false);
        h.get_by_label("Z is set for the new tool.");
        assert!(h.query_by_label("Z is unchanged…").is_none());
        get_within(&h, "Tool change card", "Continue job").click();
        h.run_steps(2);
        assert_eq!(calls(&h, "toolchange_continue"), vec![json!({})], "{strategy}");
    }
}

#[test]
fn probe_and_zero_wait_for_a_running_step() {
    // A helper step sends several commands; the controller can read Idle
    // between them. A probe or a zero started then would mix with them
    // (code M-1).
    let mut h = paused_with("pause", "G21 G90", json!(["change"]), false);
    h.state().be.shared.lock().unwrap().busy.insert("toolchange_step".into(), std::time::Instant::now());
    h.run_steps(2);
    for b in ["Set 0 Z", "Zero Z"] {
        let n = h.get_by_label(b);
        assert!(n.accesskit_node().is_disabled(), "{b} waits for the step");
    }
    h.get_by_label("Set 0 Z").click();
    h.run_steps(2);
    chord(&mut h, egui::Modifiers::SHIFT, egui::Key::E);
    assert!(calls(&h, "zero").is_empty() && calls(&h, "toolchange_step").is_empty(), "no zero while a step runs");
    h.get_by_role_and_label(egui::accesskit::Role::Tab, "Probe").click();
    h.run_steps(3);
    assert!(h.get_by_label("Probe…").accesskit_node().is_disabled(), "no probe while a step runs");
    h.get_by_label_contains("Wait for the tool-change step to finish");
    // The step done: both open again, and the tab says the probe goes
    // through the helper (code M2).
    h.state().be.shared.lock().unwrap().busy.clear();
    h.run_steps(2);
    assert!(!h.get_by_label("Probe…").accesskit_node().is_disabled());
    h.get_by_label_contains("goes through the tool-change helper");
}

#[test]
fn a_stale_rpm_does_not_keep_the_change_step_shut() {
    // Without the FS: field the last rpm stays in the snapshot; the A:
    // field (spindle on, CW or CCW) decides (code L-6, UX N-L6) – once the
    // controller has shown that it reports A: (here: while the spindle
    // ran). Without that, see `a_spindle_without_the_a_field_keeps_the_change_step_shut`.
    let mut h = paused_with("pause", "G21 G90", json!([]), true);
    let mut m = machine("Idle");
    m.job.state = JobState::Paused;
    m.job.total_lines = 4;
    m.job.pause_reason = Some(PauseReason::ToolChange { tool: 2, line: 3 });
    m.status.spindle_rpm = 12000.0;
    let mut st = status(&m);
    st["file"] = json!({ "name": "two-tools.nc", "revision": 7, "info": { "total_lines": 4 } });
    set_status(&mut h, st);
    let changed = get_within(&h, "Tool change card", "I changed the tool");
    assert!(!changed.accesskit_node().is_disabled(), "the spindle is off (no A: S or C)");
}

#[test]
fn continue_says_why_it_is_off_without_hover() {
    // Every disabled control says why (plan 1.9.4, VD L-3): here a step
    // that still runs.
    let mut h = paused_with("standard", "G21 G90", json!(["change"]), false);
    {
        let mut s = h.state().be.shared.lock().unwrap();
        let t = json!({ "active": true, "tool": 2, "line": 3, "count": 1, "strategy": "standard", "steps": ["change", "set_z"], "done": ["change", "set_z"] });
        s.slots.insert("canned:toolchange_status".into(), t.clone());
        s.slots.insert("tc".into(), t);
        s.busy.insert("toolchange_step".into(), std::time::Instant::now());
    }
    h.run_steps(3);
    let card = rect_of(&h, "Tool change card");
    assert!(card.contains_rect(h.get_by_label("Continue is off: wait for the tool-change step to finish").rect()));
}

#[test]
fn a_spindle_without_the_a_field_keeps_the_change_step_shut() {
    // A controller that never reports A: (no Ov: report, `$10`): an rpm
    // above 0 in FS: means the spindle turns, so hands stay out (code M1).
    let mut h = paused_with("pause", "G21 G90", json!([]), false);
    let mut m = at_tool_change("Idle");
    m.status.spindle_rpm = 12000.0;
    show(&mut h, &m);
    h.get_by_label_contains("The spindle is on. Stop it before you put in tool T2.");
    let changed = get_within(&h, "Tool change card", "I changed the tool");
    assert!(changed.accesskit_node().is_disabled(), "no A: field yet: the rpm counts");
    changed.click();
    h.run_steps(2);
    assert!(calls(&h, "toolchange_step").is_empty());
    // FS: says 0 rpm: the spindle is off.
    m.status.spindle_rpm = 0.0;
    show(&mut h, &m);
    assert!(!get_within(&h, "Tool change card", "I changed the tool").accesskit_node().is_disabled());
}

#[test]
fn z_set_before_the_change_never_counts_for_the_new_tool() {
    // A zero (or probe) with the old tool still in must not tick Set Z: the
    // helper would count it and Continue would open with the old tool's Z
    // (code H1). With Standard this was a regression; with Pause and Run
    // code it slipped past the Z gate.
    for (strategy, steps) in [("pause", json!(["change"])), ("code", json!(["change"])), ("standard", json!(["change", "set_z"]))] {
        let mut h = paused_sized(strategy, "G21 G90", steps.clone(), json!([]), false, (1600.0, 1000.0));
        for b in ["Set 0 Z", "Zero Z"] {
            assert!(h.get_by_label(b).accesskit_node().is_disabled(), "{strategy}: {b} waits for the change");
        }
        h.get_by_label_contains("change the tool first, then set Z");
        h.get_by_label("Set 0 Z").click();
        h.run_steps(2);
        chord(&mut h, egui::Modifiers::SHIFT, egui::Key::E);
        h.state_mut().run_action("zero_all", &Some(at_tool_change("Idle")), None);
        h.run_steps(2);
        assert!(h.query_by_label("Set work zero for Z here?").is_none(), "{strategy}: Zero Z does not ask");
        // The Probe tab's Z routine waits as well.
        h.get_by_role_and_label(egui::accesskit::Role::Tab, "Probe").click();
        h.run_steps(3);
        assert!(h.get_by_label("Probe…").accesskit_node().is_disabled(), "{strategy}: no probe before the change");
        h.get_by_label_contains("change the tool first, then set Z");
        h.get_by_role_and_label(egui::accesskit::Role::Tab, "Control").click();
        h.run_steps(3);
        assert!(calls(&h, "toolchange_step").is_empty() && calls(&h, "zero").is_empty() && calls(&h, "probe").is_empty(), "{strategy}: nothing set Z: {:?}", recorded(&h));
        // Then the change: Z is still to be set, so Continue stays off.
        get_within(&h, "Tool change card", "I changed the tool").click();
        h.run_steps(2);
        assert_eq!(calls(&h, "toolchange_step"), vec![json!({ "step": "change" })], "{strategy}");
        {
            let mut s = h.state().be.shared.lock().unwrap();
            let t = json!({ "active": true, "tool": 2, "line": 3, "count": 1, "strategy": strategy, "steps": steps, "done": ["change"] });
            s.slots.insert("canned:toolchange_status".into(), t.clone());
            s.slots.insert("tc".into(), t);
        }
        h.run_steps(3);
        assert!(get_within(&h, "Tool change card", "Continue job").accesskit_node().is_disabled(), "{strategy}: Z is not set yet");
        // Now Set 0 Z sets Z for the new tool, through the helper.
        clear(&h);
        h.get_by_label("Set 0 Z").click();
        h.run_steps(2);
        assert_eq!(calls(&h, "toolchange_step"), vec![json!({ "step": "zero_here" })], "{strategy}");
    }
}

#[test]
fn a_zero_at_a_tool_change_offers_no_undo() {
    // Undo would put the old tool's Z back while the helper keeps Set Z
    // ticked, and Continue would open (code H2, UX M-1).
    let mut h = paused_with("pause", "G21 G90", json!(["change"]), false);
    h.get_by_label("Set 0 Z").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "toolchange_step"), vec![json!({ "step": "zero_here" })]);
    assert!(h.query_by_label_contains("zeroed (was").is_none(), "no undo offer");
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Button, "Undo").is_none(), "no Undo button");
    // The confirm question does not promise one either.
    h.get_by_label("Zero Z").click();
    h.run_steps(2);
    h.get_by_label("Set work zero for Z here?");
    assert!(h.query_by_label_contains("undo it").is_none(), "no \"You can undo it\"");
    h.get_by_label_contains("cannot be undone here");
    h.get_by_label("Yes, set zero").click();
    h.run_steps(2);
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Button, "Undo").is_none());
}

#[test]
fn the_probe_tab_z_routine_counts_at_a_tool_change() {
    // The Probe tab's Z routine goes through the helper's plate step, so
    // the card counts it, and it has no Undo there (code M2).
    let mut h = paused_with("pause", "G21 G90", json!(["change"]), false);
    h.get_by_role_and_label(egui::accesskit::Role::Tab, "Probe").click();
    h.run_steps(3);
    h.get_by_label("Probe…").click();
    h.run_steps(2);
    h.get_by_label("Start without testing…").click();
    h.run_steps(2);
    h.get_by_label("Yes, start probing").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "toolchange_step"), vec![json!({ "step": "probe_plate" })]);
    assert!(calls(&h, "probe").is_empty(), "not the tab's own probe");
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Button, "Undo").is_none());
    // A 3D probe's tip offset is not what the helper uses.
    patch_config(&mut h, json!({ "probe": { "plate": "probe3d" } }));
    h.run_steps(2);
    assert!(h.get_by_label("Probe…").accesskit_node().is_disabled());
    h.get_by_label_contains("Z is set with the touch plate's thickness");
}

#[test]
fn continue_says_why_when_z_is_left_and_something_else_blocks() {
    // Z still to be set, and the door open: the line under Continue names
    // the door, not only "Set Z" (code M3).
    let mut h = paused_with("pause", "G21 G90", json!(["change"]), false);
    show(&mut h, &at_tool_change("Door:1"));
    let card = rect_of(&h, "Tool change card");
    assert!(card.contains_rect(h.get_by_label("Continue is off: close the safety door first").rect()));
}

#[test]
fn the_second_step_starts_on_cancel_with_its_caution_on_a_line_of_its_own() {
    // UX L-2, VD N-M1.
    let mut h = paused_with("pause", "G21 G90", json!(["change"]), false);
    h.get_by_label("Z is unchanged…").click();
    h.run_steps(3);
    let cancel = get_within(&h, "Tool change card", "Cancel");
    assert!(cancel.is_focused(), "Cancel takes the focus from the button that went");
    let caution = h.get_by_label("Only if the new tool cuts at the old tool's Z.").rect();
    let go = h.get_by_label("Z is unchanged – go on").rect();
    assert!(caution.max.y <= go.min.y && caution.max.y <= cancel.rect().min.y, "the caution sits above the buttons");
    cancel.click();
    h.run_steps(2);
    assert!(h.query_by_label("Z is unchanged – go on").is_none(), "Cancel closes the question");
    h.get_by_label("Z is unchanged…");
    assert!(calls(&h, "toolchange_continue").is_empty());
}

#[test]
fn set_z_stays_in_sight_on_a_short_card() {
    // At 800×900 the card is short: while Z is still to be set, its
    // buttons are pinned at the foot, inside the card (UX M-2).
    let mut h = paused_sized("pause", "G21 G90", json!(["change"]), json!(["change"]), false, (800.0, 900.0));
    let card = rect_of(&h, "Tool change card");
    for b in ["Probe the work surface", "Zero Z here (paper method)", "Continue job", "Z is unchanged…", "Stop job"] {
        let r = get_within(&h, "Tool change card", b).rect();
        assert!(card.contains_rect(r), "{b} {r:?} is inside the card {card:?}");
    }
    assert!(!card.intersects(rect_of(&h, "Machine panel")), "the card stays clear of the machine card");
    // With the question open, too.
    get_within(&h, "Tool change card", "Z is unchanged…").click();
    h.run_steps(3);
    let card = rect_of(&h, "Tool change card");
    for b in ["Cancel", "Z is unchanged – go on", "Stop job"] {
        let r = get_within(&h, "Tool change card", b).rect();
        assert!(card.contains_rect(r), "asking: {b} {r:?} is inside the card {card:?}");
    }
    assert!(!card.intersects(rect_of(&h, "Machine panel")), "asking: the card stays clear of the machine card");
}

#[test]
fn the_change_step_and_its_button_stay_in_sight_on_a_short_card() {
    // At 800×900 the card is short: the current step's title and its
    // buttons stay in the card, above the foot's rows (not clipped under
    // them), and the card stays clear of the machine card. Pause's change
    // step, with the spindle off and on (Stop spindle joins the row), and
    // the steps with two buttons: the standard strategy's Set Z and the
    // first-tool choice.
    /// (strategy, steps, done, spindle on, title, buttons)
    type Case = (&'static str, Value, Value, bool, &'static str, &'static [&'static str]);
    let cases: [Case; 4] = [
        ("pause", json!(["change"]), json!([]), false, "Step 1 of 1: Change the tool", &["I changed the tool"]),
        ("pause", json!(["change"]), json!([]), true, "Step 1 of 1: Change the tool", &["I changed the tool", "Stop spindle"]),
        ("standard", json!(["change", "set_z"]), json!(["change"]), false, "Step 2 of 2: Set Z for the new tool", &["Probe the work surface", "Zero Z here (paper method)"]),
        ("fixed_sensor", json!(["choose"]), json!([]), false, "Step 1 of 1: First tool", &["Measure both tools", "Only the new tool's length"]),
    ];
    for (strategy, steps, done, spindle_on, title, buttons) in cases {
        let h = paused_sized(strategy, "G21 G90", steps, done, spindle_on, (800.0, 900.0));
        let at = format!("{title}, spindle on: {spindle_on}");
        let card = rect_of(&h, "Tool change card");
        let foot = ["Continue job", "Skip the steps…", "Stop job"].map(|b| get_within(&h, "Tool change card", b).rect());
        let foot_top = foot.iter().map(|r| r.min.y).fold(f32::INFINITY, f32::min);
        // The title is text (its name is its value); the buttons are named.
        let mut shown = vec![(title, h.get_by_label(title).rect())];
        shown.extend(buttons.iter().map(|b| (*b, get_within(&h, "Tool change card", b).rect())));
        for (b, r) in shown {
            assert!(card.contains_rect(r), "{at}: {b} {r:?} is inside the card {card:?}");
            assert!(r.max.y <= foot_top, "{at}: {b} {r:?} is above the foot (top {foot_top})");
            assert!(foot.iter().all(|f| !f.intersects(r)), "{at}: {b} {r:?} is clear of the foot's buttons");
        }
        assert!(!card.intersects(rect_of(&h, "Machine panel")), "{at}: the card stays clear of the machine card");
    }
}

#[test]
fn folded_steps_still_say_why_continue_is_off() {
    // UX L-3: with "Hide steps" the reason is under "Show steps", and the
    // key's message says where the question is.
    let mut h = paused_with("pause", "G21 G90", json!(["change"]), false);
    h.get_by_label("Hide steps").click();
    h.run_steps(2);
    let panel = rect_of(&h, "Program panel");
    let line = h.get_by_label_contains("Continue is off: set Z for the new tool first");
    assert!(panel.contains_rect(line.rect()));
    chord(&mut h, egui::Modifiers::CTRL, egui::Key::Num8);
    assert!(calls(&h, "toolchange_continue").is_empty());
    assert!(h.query_all_by_label_contains("(Show steps)").count() >= 1);
}

#[test]
fn the_card_keeps_its_steps_while_a_step_result_is_fetched() {
    // After a step the state is fetched again; meanwhile the card keeps
    // showing it (no flash back to "Checking…") and nothing starts (UX L-6).
    let mut h = paused_with("pause", "G21 G90", json!(["change"]), false);
    {
        let mut s = h.state().be.shared.lock().unwrap();
        s.slots.insert("canned:toolchange_step".into(), json!({ "z_set_to": 0.0 }));
        // The daemon's answer is slow: no canned status for now.
        s.slots.remove("canned:toolchange_status");
    }
    get_within(&h, "Tool change card", "Zero Z here (paper method)").click();
    h.run_steps(3);
    assert!(h.query_by_label("Checking the tool-change steps…").is_none(), "no flash back to checking");
    h.get_by_label("Tool changed.");
    for b in ["Zero Z here (paper method)", "Continue job"] {
        assert!(get_within(&h, "Tool change card", b).accesskit_node().is_disabled(), "{b} waits for the new state");
    }
    // The late answer comes in (as the backend stores a reply: the slot,
    // and the call's own follow-up clears the out-of-date mark): Z is set,
    // Continue opens.
    {
        let mut s = h.state().be.shared.lock().unwrap();
        let t = json!({ "active": true, "tool": 2, "line": 3, "count": 1, "strategy": "pause", "steps": ["change"], "done": ["change", "set_z"] });
        s.slots.insert("tc".into(), t);
        s.slots.remove("tc_refresh");
    }
    h.run_steps(4);
    assert!(!get_within(&h, "Tool change card", "Continue job").accesskit_node().is_disabled());
}
