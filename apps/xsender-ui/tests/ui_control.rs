//! Window tests for the Control tab and top bar.

mod common;
use common::*;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use xsender_ui::app::Tab;

#[test]
fn zero_axis_buttons_send_zero() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    h.get_by_label("Set 0 X").click();
    h.run_steps(2);
    assert_eq!(last(&h, "zero"), json!({ "axes": "X" }));
    // Zero all always asks first.
    h.get_by_label("Zero all").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "zero").len(), 1, "nothing before the person agrees");
    h.get_by_label("Yes, set zero").click();
    h.run_steps(2);
    assert_eq!(last(&h, "zero"), json!({}));
}

#[test]
fn set_zero_and_go_to_zero_are_separate_actions() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    // Set 0 changes the coordinates; Go to X0 moves the machine.
    // Plan 2026-12-16, B1: "One section order in every state" puts Go to
    // and Home under the jog pad and the overrides, below the fold here:
    // scroll to each control before the click, as a person would.
    reveal(&mut h, "Go to X0");
    h.get_by_label("Go to X0").click();
    h.run_steps(2);
    assert_eq!(last(&h, "goto_zero"), json!({ "axes": "X" }));
    assert!(calls(&h, "zero").is_empty(), "going to zero does not set zero");
    reveal(&mut h, "Set 0 Y");
    h.get_by_label("Set 0 Y").click();
    h.run_steps(2);
    assert_eq!(last(&h, "zero"), json!({ "axes": "Y" }));
    assert_eq!(calls(&h, "goto_zero").len(), 1, "setting zero does not move");
}

#[test]
fn one_reason_line_when_every_group_is_off_for_the_same_reason() {
    // Alarm: Set 0, Go to, Home, jogging and the spindle are all off for one
    // reason, said once at the top of the tab, not under each group (UX-L7).
    // A limit alarm: homing does not clear it, so Home is off too.
    let mut m = machine("Alarm");
    m.alarm = Some(xsender_core::state::AlarmInfo { code: 2, title: "Soft limit".into(), help: String::new() });
    let h = harness(Tab::Control, status(&m));
    assert_eq!(h.query_all_by_label_contains("are off").count() + h.query_all_by_label_contains("is off").count(), 1, "one reason line");
    h.get_by_label("Set 0, Go to, Home, jogging and the spindle are off: the machine is in alarm – see the alarm banner");
    // An alarm homing clears: Home all stays on (`can_home`, code L-4),
    // and the one line names only what is off.
    let h = harness(Tab::Control, status(&machine("Alarm")));
    assert_eq!(h.query_all_by_label_contains("are off").count() + h.query_all_by_label_contains("is off").count(), 1, "one reason line");
    h.get_by_label("Set 0, Go to, jogging, the spindle and Home X, Y, Z are off: the machine is in alarm – see the alarm banner");
    assert!(!h.get_by_label("Home all").accesskit_node().is_disabled());
    // Disconnected: the Connect card says it, so no group repeats it.
    let mut m = machine("Idle");
    m.connection.state = xsender_core::state::ConnState::Disconnected;
    let h = harness(Tab::Control, status(&m));
    assert!(h.query_by_label_contains("Set 0 and Zero all are off").is_none());
    assert!(h.query_by_label_contains("Go to, Park and Home are off").is_none());
    assert!(h.query_by_label_contains("Jogging is off").is_none());
    // A group with its own reason keeps its line (a running job: Set 0 waits
    // for the machine to stop, Go to for the job).
    let mut m = machine("Run");
    m.job.state = xsender_core::state::JobState::Running;
    m.job.total_lines = 200;
    m.job.current_line = 124;
    let h = harness(Tab::Control, status(&m));
    h.get_by_label_contains("Set 0 and Zero all are off");
    h.get_by_label_contains("Go to, Park and Home are off");
}
