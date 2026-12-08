//! Window tests: the surfacing tool.

mod common;
use common::*;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use xsender_ui::app::Tab;

#[test]
fn surfacing_choices_preview_copy_and_load() {
    let mut h = harness(Tab::Tools, status(&machine("Idle")));
    h.get_by_label("Width (X)").set_value_accesskit(300.0);
    h.run_steps(2);
    for l in ["Spiral", "Centre", "Flood", "Mist", "Start at the current position (not at work zero)"] {
        h.get_by_label(l).click();
        h.run_steps(2);
    }
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Y").click();
    h.run_steps(2);
    h.get_by_label("Spindle wait").set_value_accesskit(5.0);
    h.run_steps(2);
    h.state().be.shared.lock().unwrap().slots.insert("canned:surfacing_generate".into(), json!({ "gcode": "(xsender surfacing)\nG0 Z5\nM30\n", "loaded": false }));
    h.get_by_label("Preview").click();
    h.run_steps(3);
    let a = last(&h, "surfacing_generate");
    for (k, v) in [("width", json!(300.0)), ("pattern", json!("spiral")), ("start", json!("center")), ("direction", json!("y")),
        ("flood", json!(true)), ("mist", json!(true)), ("spindle_dwell", json!(5.0)), ("from_current", json!(true)), ("load", json!(false))] {
        assert_eq!(a[k], v, "{k}: {a}");
    }
    h.get_by_label("3 lines");
    h.get_by_label("Copy G-code").click();
    h.run_steps(1);
    assert!(h.output().platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t.starts_with("(xsender surfacing)"))));
    h.get_by_label("Load and show").click();
    h.run_steps(2);
    assert_eq!(last(&h, "surfacing_generate")["load"], json!(true));
}
