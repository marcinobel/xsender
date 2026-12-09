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
    let mut m = machine("Idle");
    m.job.state = JobState::Paused;
    m.job.total_lines = 4;
    m.job.pause_reason = Some(PauseReason::ToolChange { tool: 2, line: 3 });
    if spindle_on {
        m.status.accessories.spindle_cw = true;
        m.status.spindle_rpm = 12000.0;
    }
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    let text = format!("{modes}\nM3 S12000\nT2 M6\nG0 X1\n");
    h.state().be.shared.lock().unwrap().slots.insert("canned:file_text".into(), json!({ "text": text, "revision": 7 }));
    let mut st = status(&m);
    st["file"] = json!({ "name": "two-tools.nc", "revision": 7, "info": { "total_lines": 4 } });
    set_status(&mut h, st);
    {
        let mut s = h.state().be.shared.lock().unwrap();
        let t = json!({ "active": true, "tool": 2, "line": 3, "count": 1, "strategy": strategy, "steps": ["change"], "done": done });
        s.slots.insert("canned:toolchange_status".into(), t.clone());
        s.slots.insert("tc".into(), t);
    }
    h.run_steps(4);
    h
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
    // The run row's Stop job (the top bar has one too).
    get_within(&h, "Program panel", "Stop job").click();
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
    h.get_by_label("Measure tool length now").click_accesskit();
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

#[test]
fn an_inch_job_never_probes_at_a_pause_tool_change() {
    // Probing switches the controller to mm (G21) and Pause does not put
    // G20 back: the rest of the job would run 25.4 times too large.
    let mut h = paused_with("pause", "G20 G90", json!(["change"]), false);
    let plate = get_within(&h, "Tool change card", "Probe the work surface");
    assert!(plate.accesskit_node().is_disabled(), "the plate is off for an inch job");
    plate.click();
    h.run_steps(2);
    assert!(calls(&h, "toolchange_step").is_empty());
    h.get_by_label_contains("The plate is off: inch job – probing would leave it in mm");
    // Zero by hand stays.
    get_within(&h, "Tool change card", "Zero Z here (paper method)").click();
    h.run_steps(2);
    assert_eq!(last(&h, "toolchange_step"), json!({ "step": "zero_here" }));
    // The Probe tab follows the same rule.
    h.get_by_role_and_label(egui::accesskit::Role::Tab, "Probe").click();
    h.run_steps(3);
    assert!(h.get_by_label("Probe…").accesskit_node().is_disabled());
    // A job in relative mode too: probing ends in G90.
    let h = paused_with("pause", "G21 G91", json!(["change"]), false);
    assert!(get_within(&h, "Tool change card", "Probe the work surface").accesskit_node().is_disabled());
    h.get_by_label_contains("relative-mode job (G91)");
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
        h.get_by_label("✓ Z is set for the new tool.");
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
    // The step done: both open again, and the tab points to the card.
    h.state().be.shared.lock().unwrap().busy.clear();
    h.run_steps(2);
    assert!(!h.get_by_label("Probe…").accesskit_node().is_disabled());
    h.get_by_label_contains("use \"Probe the work surface\" in the tool-change card");
}

#[test]
fn a_stale_rpm_does_not_keep_the_change_step_shut() {
    // Without the FS: field the last rpm stays in the snapshot; the A:
    // field (spindle on, CW or CCW) decides (code L-6, UX N-L6).
    let mut h = paused_with("pause", "G21 G90", json!([]), false);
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
