//! Window tests for the Control tab and top bar.

mod common;
use common::*;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use xsender_ui::app::Tab;

#[test]
fn zero_axis_buttons_send_zero() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    h.get_by_label("Zero X").click();
    h.run_steps(2);
    assert_eq!(last(&h, "zero"), json!({ "axes": "X" }));
    h.get_by_label("Zero all").click();
    h.run_steps(2);
    assert_eq!(last(&h, "zero"), json!({}));
}
