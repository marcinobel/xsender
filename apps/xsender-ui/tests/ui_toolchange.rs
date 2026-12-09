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
    h.get_by_label("Put in tool T2. Keep hands clear while the machine moves.");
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
    // The answer for this change with its steps done does open it.
    let mut h = paused(json!(["change"]), json!([]));
    canned(&mut h, json!(["change"]), json!(["change"]));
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
