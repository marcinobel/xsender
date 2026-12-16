//! Window tests: the Tools tab – its page switch and the surfacing tool.

mod common;
use common::*;
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use xsender_ui::app::Tab;

#[test]
fn surfacing_from_here_says_that_a_position_in_inches_does_not_work() {
    let mut m = machine("Idle");
    m.settings.insert(13, "1".into());
    let mut h = harness(Tab::Tools, status(&m));
    let why = "Start at the current position does not work: the machine reports in inches. Type $13=0 in the console first.";
    assert!(h.query_by_label(why).is_none(), "only when it is chosen");
    h.get_by_label("Start at the current position (not at work zero)").click();
    h.run_steps(2);
    assert!(h.query_by_label(why).is_some(), "no visible reason");
}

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
    h.state().be.shared.lock().unwrap().slots.insert("canned:surfacing_generate".into(), json!({ "gcode": "(xsender surfacing)\nG0 Z5\nG1 X10 F500\n", "loaded": false }));
    h.get_by_label("Preview").click();
    h.run_steps(3);
    let a = last(&h, "surfacing_generate");
    for (k, v) in [("width", json!(300.0)), ("pattern", json!("spiral")), ("start", json!("center")), ("direction", json!("y")),
        ("flood", json!(true)), ("mist", json!(true)), ("spindle_dwell", json!(5.0)), ("from_current", json!(true)), ("load", json!(false))] {
        assert_eq!(a[k], v, "{k}: {a}");
    }
    h.get_by_label("3 lines");
    // The preview is drawn as a ghost in the 3D view.
    assert!(h.state().viewport().preview_segments_drawn > 0);
    h.get_by_label("Copy G-code").click();
    h.run_steps(1);
    assert!(h.output().platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t.starts_with("(xsender surfacing)"))));
    h.get_by_label("Make and load").click();
    h.run_steps(2);
    assert_eq!(last(&h, "surfacing_generate")["load"], json!(true));
}

#[test]
fn surfacing_field_errors_block_make_and_warnings_do_not() {
    let mut m = machine("Idle");
    m.settings.insert(30, "24000".into());
    let mut h = harness(Tab::Tools, status(&m));
    h.get_by_role_and_label(Role::SpinButton, "Step down").set_value_accesskit(0.0);
    h.run_steps(2);
    h.get_by_label("! Step down: At least 0.01 mm");
    assert!(h.get_by_label("Make and load").accesskit_node().is_disabled());
    assert!(h.get_by_label("Preview").accesskit_node().is_disabled());
    h.get_by_label("Make and load").click();
    h.run_steps(2);
    assert!(calls(&h, "surfacing_generate").is_empty());
    // Fixed: Make is open again.
    h.get_by_role_and_label(Role::SpinButton, "Step down").set_value_accesskit(0.5);
    h.run_steps(2);
    assert!(!h.get_by_label("Make and load").accesskit_node().is_disabled());
    // Faster than $30: a warning, Make stays open.
    h.get_by_role_and_label(Role::SpinButton, "Spindle").set_value_accesskit(30000.0);
    h.run_steps(2);
    h.get_by_label_contains("Above the spindle's maximum ($30 = 24000 rpm)");
    assert!(!h.get_by_label("Make and load").accesskit_node().is_disabled());
}

#[test]
fn surfacing_shows_mm_and_stepover_in_percent() {
    let mut h = harness(Tab::Tools, status(&machine("Idle")));
    let w = h.get_by_role_and_label(Role::SpinButton, "Width (X)");
    assert!(w.value().unwrap_or_default().ends_with(" mm"), "{:?}", w.value());
    w.set_value_accesskit(25.0);
    h.run_steps(2);
    // Stepover 0.4 of the bit reads 40 %, and 50 % is stored as 0.5.
    assert!(h.get_by_role_and_label(Role::SpinButton, "Step over").value().unwrap_or_default().starts_with("40"));
    h.get_by_role_and_label(Role::SpinButton, "Step over").set_value_accesskit(50.0);
    h.run_steps(2);
    h.get_by_label("Preview").click();
    h.run_steps(2);
    let a = last(&h, "surfacing_generate");
    assert!((a["width"].as_f64().unwrap() - 25.0).abs() < 1e-9, "{a}");
    assert!((a["stepover"].as_f64().unwrap() - 0.5).abs() < 1e-9, "{a}");
}

#[test]
fn tools_switch_never_wraps() {
    // Plan item D1: "Remove Tools › Tool and Tools › Outline" – the switch
    // has three pages.
    let mut h = harness(Tab::Tools, status(&machine("Idle")));
    patch_config(&mut h, json!({ "rotary": { "show_tab": true } }));
    let ys: Vec<f32> = ["Surface", "Calibrate", "Rotary"].iter().map(|t| rect_of(&h, t).min.y).collect();
    let row_h = rect_of(&h, "Surface").height();
    assert!(ys.iter().all(|y| (*y - ys[0]).abs() < row_h / 2.0), "one row: {ys:?}");
    let ws: Vec<f32> = ["Surface", "Calibrate", "Rotary"].iter().map(|t| rect_of(&h, t).width()).collect();
    assert!(ws.iter().all(|w| (*w - ws[0]).abs() < 1.0), "equal widths: {ws:?}");
    assert!(clipped_controls(&h).is_empty());
}
