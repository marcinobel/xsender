//! Window tests for the Control tab and top bar.

mod common;
use common::*;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use xsender_ui::app::Tab;

#[test]
fn zero_axis_buttons_send_zero() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    h.get_by_label("Set X zero").click();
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
    h.get_by_label("Go to X0").click();
    h.run_steps(2);
    assert_eq!(last(&h, "goto_zero"), json!({ "axes": "X" }));
    assert!(calls(&h, "zero").is_empty(), "going to zero does not set zero");
    h.get_by_label("Set Y zero").click();
    h.run_steps(2);
    assert_eq!(last(&h, "zero"), json!({ "axes": "Y" }));
    assert_eq!(calls(&h, "goto_zero").len(), 1, "setting zero does not move");
}
