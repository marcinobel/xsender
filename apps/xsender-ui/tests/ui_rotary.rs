//! Window tests: rotary – the Rotary page in Tools, the rotary file prompt,
//! the mode shortcut, the A row for a Y-port rotary and the rotary 3D view.

mod common;
use common::*;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use xsender_core::state::JobState;
use xsender_ui::app::Tab;

const ROTARY: &str = "G21 G90\nG1 X10 F500\nG1 A90\nM30\n";

fn a_axis_machine() -> xsender_core::state::MachineState {
    let mut m = machine("Idle");
    m.connection.axes = Some("XYZA".into());
    m.status.a = Some(0.0);
    m.settings.insert(103, "35.556".into());
    m
}

/// Real-machine lesson (hazard H52): a TTC450 Ultra ships with $103=35.556
/// and $113=4000. The page shows those, not xsender's stored defaults.
#[test]
fn rotary_page_shows_the_board_values() {
    let mut m = a_axis_machine();
    m.settings.insert(113, "4000.000".into());
    let mut h = harness(Tab::Tools, status(&m));
    patch_config(&mut h, json!({ "rotary": { "show_tab": true, "resolution": 19.75308642, "max_rate": 8000.0 } }));
    h.get_by_label("Rotary").click();
    h.run_steps(3);
    h.get_by_label("The board's own values ($103, $113). Saving writes new ones to the board.");
    assert_eq!(h.get_by_label("Steps per degree").value().as_deref(), Some("35.556"));
    assert_eq!(h.get_by_label("Max speed").value().as_deref(), Some("4000 °/min"));
    assert!(h.query_by_label("Unsaved").is_none(), "nothing changed yet");
}

/// Values saved while not connected that the board does not have are shown,
/// not dropped without a word (code review).
#[test]
fn rotary_page_shows_values_not_on_the_board() {
    let mut m = a_axis_machine();
    m.settings.insert(113, "4000.000".into());
    let mut h = harness(Tab::Tools, status(&m));
    patch_config(&mut h, json!({ "rotary": { "show_tab": true, "resolution": 40.0, "max_rate": 4000.0, "unwritten": { "resolution": 40.0 } } }));
    h.get_by_label("Rotary").click();
    h.run_steps(3);
    h.get_by_label("Saved while not connected, not on the board: 40 steps/°. Enter it and save to write it.");
}

/// The note comes right after a save, not only after a restart of the window,
/// and the save sends only what the person changed (code review).
#[test]
fn saving_a_rotary_value_brings_its_note() {
    let mut m = a_axis_machine();
    m.settings.insert(113, "4000.000".into());
    let mut h = harness(Tab::Tools, status(&m));
    patch_config(&mut h, json!({ "rotary": { "show_tab": true } }));
    h.get_by_label("Rotary").click();
    h.run_steps(3);
    // The daemon's answer when the link dropped just before the save.
    h.state().be.shared.lock().unwrap().slots.insert(
        "canned:rotary_settings".into(),
        json!({ "sent": [], "config": { "show_tab": true, "resolution": 40.0, "max_rate": 8000.0, "unwritten": { "resolution": 40.0 } } }),
    );
    h.get_by_label("Steps per degree").set_value_accesskit(40.0);
    h.run_steps(2);
    h.get_by_label("Save rotary settings").click();
    h.run_steps(3);
    assert_eq!(last(&h, "rotary_settings"), json!({ "resolution": 40.0 }), "only the changed value");
    h.get_by_label("Saved while not connected, not on the board: 40 steps/°. Enter it and save to write it.");
}

/// A axis wiring on a board that has not reported $103: rotary mode writes
/// nothing (H52), so the page must not say it does.
#[test]
fn a_axis_help_says_only_saving_writes() {
    let mut m = machine("Idle");
    m.connection.axes = Some("XYZA".into());
    m.status.a = Some(0.0);
    let mut h = harness(Tab::Tools, status(&m));
    patch_config(&mut h, json!({ "rotary": { "show_tab": true } }));
    h.get_by_label("Rotary").click();
    h.run_steps(3);
    h.get_by_label("Saving writes these to the board ($103, $113).");
    assert!(h.query_by_label("Written to the board when rotary mode is on.").is_none());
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

#[test]
fn rotary_page_shows_on_request_and_sends_its_actions() {
    let mut h = harness(Tab::Tools, status(&a_axis_machine()));
    assert!(h.query_by_label("Rotary").is_none(), "hidden by default");
    // Turned on in Preferences.
    patch_config(&mut h, json!({ "rotary": { "show_tab": true } }));
    h.get_by_label("Rotary").click();
    h.run_steps(3);
    h.get_by_label("Rotary mode is off");
    h.get_by_label("Board now: 35.556 steps/°");
    h.get_by_label("Turn rotary mode on").click();
    h.run_steps(2);
    assert_eq!(last(&h, "rotary_mode"), json!({ "on": true }));
    h.get_by_label("Steps per degree").set_value_accesskit(35.556);
    h.run_steps(2);
    h.get_by_label("Save rotary settings").click();
    h.run_steps(2);
    assert!((last(&h, "rotary_settings")["resolution"].as_f64().unwrap() - 35.556).abs() < 1e-6);
    h.get_by_label("Zero").click();
    h.run_steps(2);
    h.get_by_label("Jog A +10°").click();
    h.run_steps(2);
    assert_eq!(last(&h, "jog"), json!({ "a": 10.0, "feed": 1000 }));
    h.get_by_label("Surface above the axis").set_value_accesskit(25.0);
    h.run_steps(2);
    h.get_by_label("Probe rotary Z").click();
    h.run_steps(2);
    start_untested(&mut h);
    assert_eq!(last(&h, "rotary_probe_z"), json!({ "offset": 25.0 }));
    h.get_by_label("Setup").click();
    h.run_steps(2);
    h.get_by_label("Y port").click();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set")["patch"]["rotary"]["port"], json!("y_port"));
}

#[test]
fn rotary_file_prompt_and_shortcut() {
    let mut h = harness(Tab::Control, status(&a_axis_machine()));
    let mut st = status(&a_axis_machine());
    st["file"] = json!({ "name": "cyl.nc", "revision": 3, "info": { "total_lines": 4, "a_used": true, "y_used": false } });
    set_status(&mut h, st);
    h.run_steps(3);
    h.get_by_label("Rotary file loaded");
    h.get_by_label("Turn rotary mode on").click();
    h.run_steps(2);
    assert_eq!(last(&h, "rotary_mode"), json!({ "on": true }));
    assert!(h.query_by_label("Rotary file loaded").is_none(), "asked once per file");
    // Ctrl+5 flips the mode.
    clear(&h);
    chord(&mut h, egui::Modifiers::CTRL, egui::Key::Num5);
    assert_eq!(last(&h, "rotary_mode"), json!({ "on": true }));
    patch_config(&mut h, json!({ "rotary": { "enabled": true } }));
    chord(&mut h, egui::Modifiers::CTRL, egui::Key::Num5);
    assert_eq!(last(&h, "rotary_mode"), json!({ "on": false }));
}

#[test]
fn y_port_rotary_shows_an_a_row_and_four_axis_warning() {
    let mut m = machine("Idle");
    m.status.wpos = [0.0, -45.0, 0.0];
    let mut h = harness(Tab::Control, status(&m));
    assert!(h.query_by_label("Jog A plus").is_none(), "3-axis board, rotary mode off: no A");
    patch_config(&mut h, json!({ "rotary": { "enabled": true } }));
    h.run_steps(2);
    // The Y row and the Y jog keys are the rotary now, in degrees.
    h.get_by_label("A (Y port)");
    h.get_by_label("Jog A (Y port) plus");
    assert!(h.query_by_label("Jog Y plus").is_none());
    assert!(h.query_by_label("Jog A plus").is_none(), "no second A column");
    h.get_by_label_contains("A (Y port) work position -45.000 °");
    assert!(h.query_by_label_contains("Y work position").is_none());
    h.get_by_label("Set 0 A (Y port)");
    // A Y-port key turns A (the daemon sends it to the Y motor) by the A step.
    clear(&h);
    h.get_by_label("Jog A (Y port) plus").click();
    h.run_steps(3);
    let j = last(&h, "jog");
    assert!(j["a"].as_f64().is_some() && j.get("y").is_none(), "{j}");
    let mut st = status(&m);
    st["file"] = json!({ "name": "4ax.nc", "revision": 4, "info": { "total_lines": 3, "a_used": true, "y_used": true } });
    set_status(&mut h, st);
    h.run_steps(3);
    h.get_by_label("4-axis file loaded");
    assert!(h.query_by_label("Turn rotary mode on").is_none());
}

#[test]
fn rotary_file_wraps_around_x_in_the_3d_view() {
    let mut m = a_axis_machine();
    m.job.state = JobState::Loaded;
    let mut h = harness(Tab::Control, status(&m));
    h.state().be.shared.lock().unwrap().slots.insert("canned:file_text".into(), json!({ "text": ROTARY, "revision": 9 }));
    let mut st = status(&m);
    st["file"] = json!({ "name": "rot.nc", "revision": 9, "info": { "a_used": true } });
    set_status(&mut h, st);
    h.run_steps(4);
    // 1 X move + a 90° turn split every 5° (18 pieces).
    assert_eq!(h.state().viewport().drawn, 19);
}

#[test]
fn rotary_tools_surfacing_centre_and_track_holes() {
    let mut h = harness(Tab::Tools, status(&a_axis_machine()));
    patch_config(&mut h, json!({ "rotary": { "show_tab": true } }));
    h.get_by_label("Rotary").click();
    h.run_steps(3);
    h.get_by_label("Zero").click();
    h.run_steps(2);
    h.get_by_label("Find the rotary centre (Y and Z)").click();
    h.run_steps(2);
    start_untested(&mut h);
    assert_eq!(last(&h, "rotary_find_center"), json!({ "offset": 39.0 }));
    h.get_by_label("Make a job").click();
    h.run_steps(2);
    h.get_by_label("Final diameter").set_value_accesskit(30.0);
    h.run_steps(2);
    h.get_by_label("Make and load the surfacing job").click_accesskit();
    h.run_steps(2);
    let a = last(&h, "rotary_surfacing_generate");
    assert_eq!((a["final_diameter"].clone(), a["start_diameter"].clone()), (json!(30.0), json!(50.0)), "{a}");
    h.get_by_label("10 holes (460 mm extension)").click_accesskit();
    h.run_steps(2);
    h.get_by_label("1/8\"").click_accesskit();
    h.run_steps(2);
    h.get_by_label("Make and load the hole job").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "rotary_track_holes_generate"), json!({ "layout": "ten_holes460", "bit_diameter": 3.175 }));
}

#[test]
fn centre_finder_waits_while_a_y_port_rotary_is_on() {
    let mut h = harness(Tab::Tools, status(&machine("Idle")));
    patch_config(&mut h, json!({ "rotary": { "show_tab": true, "enabled": true } }));
    h.get_by_label("Rotary").click();
    h.run_steps(3);
    h.get_by_label("Zero").click();
    h.run_steps(2);
    h.get_by_label("Turn rotary mode off first: Y must move the gantry.");
    h.get_by_label("Find the rotary centre (Y and Z)").click();
    h.run_steps(2);
    assert!(calls(&h, "rotary_find_center").is_empty());
}

#[test]
fn rotary_edits_show_unsaved_until_saved_or_reverted() {
    let mut h = harness(Tab::Tools, status(&a_axis_machine()));
    patch_config(&mut h, json!({ "rotary": { "show_tab": true, "resolution": 35.556, "max_rate": 8000.0 } }));
    h.get_by_label("Rotary").click();
    h.run_steps(3);
    assert!(h.query_by_label("Unsaved").is_none());
    h.get_by_label("Steps per degree").set_value_accesskit(40.0);
    h.run_steps(2);
    h.get_by_label("Unsaved");
    // Revert goes back to the saved value.
    h.get_by_label("Revert").click();
    h.run_steps(2);
    assert!(h.query_by_label("Unsaved").is_none());
    h.get_by_label("Max speed").set_value_accesskit(9000.0);
    h.run_steps(2);
    h.get_by_label("Unsaved");
    h.get_by_label("Save rotary settings").click();
    h.run_steps(2);
    assert_eq!(last(&h, "rotary_settings")["max_rate"], json!(9000.0));
    // The daemon's answer makes it the saved value.
    h.state().be.shared.lock().unwrap().slots.insert("canned:rotary_settings".into(), json!({}));
    h.get_by_label("Save rotary settings").click();
    h.run_steps(3);
    assert!(h.query_by_label("Unsaved").is_none());
}

#[test]
fn rotary_page_shows_for_a_rotary_profile_or_a_rotary_file() {
    let mut h = harness(Tab::Tools, status(&a_axis_machine()));
    assert!(h.query_by_label("Rotary").is_none());
    patch_config(&mut h, json!({ "machine_profile": "twotrees_ttc450_ultra" }));
    h.get_by_label("Rotary");
    patch_config(&mut h, json!({ "machine_profile": "generic" }));
    assert!(h.query_by_label("Rotary").is_none());
    let mut st = status(&a_axis_machine());
    st["file"] = json!({ "name": "cyl.nc", "revision": 3, "info": { "total_lines": 4, "a_used": true, "y_used": false } });
    set_status(&mut h, st);
    h.get_by_label("Rotary");
}

#[test]
fn rotary_page_cannot_be_hidden_with_rotary_on_during_a_job() {
    // Hiding the page turns rotary mode off; not while a job runs (L8).
    let mut m = a_axis_machine();
    m.status.state = "Run".into();
    m.job.state = xsender_core::state::JobState::Running;
    let mut h = harness(Tab::Settings, status(&m));
    patch_config(&mut h, json!({ "rotary": { "show_tab": true, "enabled": true } }));
    settings_page(&mut h, "Machine");
    clear(&h);
    reveal(&mut h, "Show the Rotary page in Tools");
    h.get_by_label("Show the Rotary page in Tools").click_accesskit();
    h.run_steps(2);
    assert!(calls(&h, "rotary_mode").is_empty(), "rotary mode stays on during a job");
    assert!(calls(&h, "config_set").is_empty(), "the page stays");
    h.get_by_label_contains("Rotary mode is on and cannot be turned off now");
}
