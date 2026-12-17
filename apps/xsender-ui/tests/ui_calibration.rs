//! Window tests: the Tools pages after D1 (no Tools › Tool, no Tools ›
//! Outline) and calibration as in-panel steps (D2, A2b in
//! `docs/ui-plan-2026-12-16.md`).

mod common;
use common::*;
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;
use serde_json::{json, Value};
use xsender_core::state::MachineState;
use xsender_ui::app::{App, Tab, TOOL_PAGES};

type H = Harness<'static, App>;

/// An idle, homed machine in the middle of its travel (X and Y −300…0,
/// Z −100…0 in the test machine), with room in every direction.
fn mid() -> MachineState {
    let mut m = machine("Idle");
    m.status.mpos = [-150.0, -150.0, -50.0];
    m.settings.insert(100, "800".into());
    m
}

/// Clicks the control `label`, after checking it is there, so a missing
/// control fails with its name instead of a query panic.
fn click(h: &mut H, label: &str) {
    assert!(h.query_by_label(label).is_some(), "no `{label}` on the page");
    h.get_by_label(label).click();
    h.run_steps(2);
}

/// Tools › Calibrate, opened through the page switch. Each helper jog
/// answers that it moved: a move counts once the daemon says so (fix card
/// F2, "`moved` / `moves_done` set on the jog's success").
fn calibrate_page(m: &MachineState) -> H {
    let mut h = harness(Tab::Tools, status(m));
    h.state().be.shared.lock().unwrap().slots.insert("canned:jog".into(), json!({ "moved": true, "clamped_to_limits": false }));
    click(&mut h, "Calibrate");
    h
}

/// The next status report: the same machine, one report later. The next
/// helper move waits for one after a move (fix card F2, "the move gate
/// stays closed … until a newer status report").
fn new_report(h: &mut H) {
    let mut st = h.state().be.shared.lock().unwrap().status.clone().expect("a status");
    let seq = st["machine"]["status"]["seq"].as_u64().unwrap_or(0);
    st["machine"]["status"]["seq"] = json!(seq + 1);
    set_status(h, st);
}

/// Tools › Calibrate with the movement tuning steps open.
fn tuning(m: &MachineState) -> H {
    let mut h = calibrate_page(m);
    click(&mut h, "Movement tuning…");
    h
}

/// Tools › Calibrate with the XY squaring steps open.
fn squaring(m: &MachineState) -> H {
    let mut h = calibrate_page(m);
    click(&mut h, "XY squaring…");
    h
}

fn disabled(h: &H, label: &str) -> bool {
    assert!(h.query_by_label(label).is_some(), "no `{label}` on the page");
    h.get_by_label(label).accesskit_node().is_disabled()
}

/// The answer of "Work it out" (and of the save) is `answer`.
fn work_it_out(h: &mut H, answer: Value) {
    h.state().be.shared.lock().unwrap().slots.insert("canned:calibrate_steps".into(), answer);
    click(h, "Work it out");
}

/// `calibrate_steps` calls that write the firmware.
fn applied(h: &H) -> Vec<Value> {
    calls(h, "calibrate_steps").into_iter().filter(|a| a["apply"] == json!(true)).collect()
}

// ---- D1: Tools › Tool and Tools › Outline are gone ----

#[test]
fn tools_pages_are_surfacing_calibrate_rotary() {
    assert_eq!(TOOL_PAGES.to_vec(), vec!["Surfacing", "Calibrate", "Rotary"]);
    let mut h = harness(Tab::Tools, status(&machine("Idle")));
    patch_config(&mut h, json!({ "rotary": { "show_tab": true } }));
    for l in ["Surface", "Calibrate", "Rotary"] {
        assert!(h.query_by_label(l).is_some(), "the switch has `{l}`");
    }
    // No program is loaded, so the program card has no Outline button: any
    // "Outline" or "Tool" here would be the old page switch.
    for l in ["Outline", "Tool"] {
        assert!(h.query_by_label(l).is_none(), "the switch still has `{l}`");
    }
}

/// Outline stays one click away, in the program card (D1).
#[test]
fn outline_still_in_program_card() {
    let mut st = status(&machine("Idle"));
    st["file"] = json!({ "name": "part.nc", "path": "/tmp/part.nc", "revision": 7, "info": { "total_lines": 6 } });
    let mut h = harness(Tab::Tools, st);
    // The program card folds its run options (plan item B5).
    click(&mut h, "Run options");
    get_within(&h, "Program panel", "Outline").click();
    h.run_steps(2);
    assert_eq!(last(&h, "job_outline")["style"], json!("square"));
}

/// The old Tools › Tool page had "Measure tool length now"; it stays in
/// Settings › Tool change for a fixed tool sensor.
#[test]
fn measure_tool_length_still_in_settings() {
    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    patch_config(&mut h, json!({ "toolchange": { "strategy": "fixed_sensor" } }));
    settings_page(&mut h, "Tool change");
    reveal(&mut h, "Measure tool length now");
    let b = h.get_by_label("Measure tool length now");
    assert_eq!(b.accesskit_node().role(), Role::Button);
    assert!(!b.accesskit_node().is_disabled(), "on for an idle machine");
}

// ---- D2: calibration as in-panel steps ----

#[test]
fn calibration_has_no_floating_window() {
    let mut h = tuning(&mid());
    assert!(h.query_by_role_and_label(Role::Window, "Movement tuning").is_none(), "movement tuning floats in its own window");
    let panel = rect_of(&h, "Machine panel");
    for l in ["Helper jog X+", "Work it out"] {
        let r = rect_of(&h, l);
        assert!(panel.contains_rect(r), "`{l}` {r:?} is inside the Tools panel {panel:?}");
    }
    click(&mut h, "XY squaring…");
    assert!(h.query_by_role_and_label(Role::Window, "XY squaring").is_none(), "XY squaring floats in its own window");
    let panel = rect_of(&h, "Machine panel");
    for l in ["Helper jog Y+", "Check squareness"] {
        let r = rect_of(&h, l);
        assert!(panel.contains_rect(r), "`{l}` {r:?} is inside the Tools panel {panel:?}");
    }
}

/// The firmware page's helper buttons open the same steps, on Tools ›
/// Calibrate, with the axis of that group chosen.
#[test]
fn firmware_tuning_opens_calibrate_with_its_axis() {
    let mut h = harness(Tab::Settings, status(&mid()));
    h.state().be.shared.lock().unwrap().slots.insert("settings".into(), json!([{ "key": 101, "value": "800", "name": "Y steps/mm", "kind": "float", "group": "Y-axis", "changed": false }]));
    h.state().be.shared.lock().unwrap().slots.insert("canned:jog".into(), json!({ "moved": true, "clamped_to_limits": false }));
    settings_page(&mut h, "Firmware");
    h.get_by_label("Y-axis").click();
    h.run_steps(2);
    click(&mut h, "Movement tuning…");
    h.run_steps(2);
    assert_eq!(h.state().tab(), Tab::Tools);
    click(&mut h, "Move Y+ 100 mm");
    assert_eq!(last(&h, "jog"), json!({ "feed": 1000.0, "y": 100.0 }));
}

#[test]
fn helper_move_runs_once_then_redo() {
    let mut h = tuning(&mid());
    click(&mut h, "Move X+ 100 mm");
    assert_eq!(calls(&h, "jog"), vec![json!({ "feed": 1000.0, "x": 100.0 })]);
    assert!(disabled(&h, "Move X+ 100 mm"), "the move is done once");
    h.get_by_label("Move X+ 100 mm").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "jog").len(), 1, "a second click sends nothing");
    click(&mut h, "Redo the move");
    assert_eq!(calls(&h, "jog").len(), 1, "Redo does not move by itself");
    new_report(&mut h);
    assert!(!disabled(&h, "Move X+ 100 mm"), "Redo arms the move again");
    click(&mut h, "Move X+ 100 mm");
    assert_eq!(calls(&h, "jog"), vec![json!({ "feed": 1000.0, "x": 100.0 }), json!({ "feed": 1000.0, "x": 100.0 })]);
}

#[test]
fn helper_move_refused_without_room() {
    // At machine zero of X (travel −300…0): X+ has no room at all.
    let mut m = mid();
    m.status.mpos = [0.0, -150.0, -50.0];
    let mut h = tuning(&m);
    assert!(disabled(&h, "Move X+ 100 mm"), "no room toward X+");
    assert!(
        h.query_by_label_contains("not enough room: X+ 100 mm would pass the travel limit (0.0 mm left)").is_some(),
        "the reason is shown on the page"
    );
    h.get_by_label("Move X+ 100 mm").click();
    h.run_steps(2);
    assert!(calls(&h, "jog").is_empty(), "nothing moves");
    // 60 mm left toward X+: still short of 100 mm.
    set_status(&mut h, status(&{
        let mut m = mid();
        m.status.mpos = [-60.0, -150.0, -50.0];
        m
    }));
    assert!(h.query_by_label_contains("(59.5 mm left)").is_some(), "the room left, inside the switch's 0.5 mm");
    h.get_by_label("Move X+ 100 mm").click();
    h.run_steps(2);
    assert!(calls(&h, "jog").is_empty(), "nothing moves");
}

#[test]
fn squaring_move_refused_without_room() {
    let mut m = mid();
    m.status.mpos = [-150.0, -20.0, -50.0];
    let mut h = squaring(&m);
    // Point 1 → 2 goes along X: room.
    click(&mut h, "Move to point 2");
    assert_eq!(last(&h, "jog"), json!({ "x": 100.0, "y": 0.0, "feed": 1500.0 }));
    new_report(&mut h);
    // Point 2 → 3 goes 100 mm toward Y+, but only 19.5 mm are left.
    assert!(disabled(&h, "Move to point 3"), "no room toward Y+");
    assert!(h.query_by_label_contains("not enough room: Y+ 100 mm would pass the travel limit (19.5 mm left)").is_some());
    h.get_by_label("Move to point 3").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "jog").len(), 1, "nothing more moves");
}

/// Not homed, the travel cannot be placed: the move is allowed (the daemon
/// does not shorten it either), and the page says the room was not checked.
#[test]
fn helper_move_with_unknown_room_says_so() {
    let mut m = mid();
    m.status.homed = false;
    let mut h = tuning(&m);
    assert!(h.query_by_label_contains("cannot check the room to the travel limit").is_some(), "the page says the room is not checked");
    click(&mut h, "Move X+ 100 mm");
    assert_eq!(last(&h, "jog"), json!({ "feed": 1000.0, "x": 100.0 }));
}

#[test]
fn direction_choice_used_in_move() {
    let mut h = tuning(&mid());
    click(&mut h, "Negative (−)");
    click(&mut h, "Move X− 100 mm");
    assert_eq!(last(&h, "jog"), json!({ "feed": 1000.0, "x": -100.0 }));
    // The steps per mm still use the distance, not its sign.
    click(&mut h, "Work it out");
    assert_eq!(last(&h, "calibrate_steps"), json!({ "axis": "X", "commanded_mm": 100.0, "measured_mm": 100.0 }));

    let mut h = squaring(&mid());
    click(&mut h, "X−");
    click(&mut h, "Y−");
    for (p, want) in [(2, json!({ "x": -100.0, "y": 0.0, "feed": 1500.0 })), (3, json!({ "x": 0.0, "y": -100.0, "feed": 1500.0 })), (4, json!({ "x": 100.0, "y": 0.0, "feed": 1500.0 })), (1, json!({ "x": 0.0, "y": 100.0, "feed": 1500.0 }))] {
        new_report(&mut h);
        click(&mut h, &format!("Move to point {p}"));
        assert_eq!(last(&h, "jog"), want, "to point {p}");
    }
}

#[test]
fn squaring_round_runs_once_then_redo() {
    let mut h = squaring(&mid());
    for p in [2, 3, 4, 1] {
        new_report(&mut h);
        click(&mut h, &format!("Move to point {p}"));
    }
    assert_eq!(calls(&h, "jog").len(), 4);
    assert!(h.query_by_label("Back at point 1. Measure the diagonals.").is_some());
    assert!(disabled(&h, "Move to point 2"), "the round is done once");
    h.get_by_label("Move to point 2").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "jog").len(), 4, "a second round needs Redo");
    click(&mut h, "Redo the round");
    assert_eq!(calls(&h, "jog").len(), 4, "Redo does not move by itself");
    new_report(&mut h);
    click(&mut h, "Move to point 2");
    assert_eq!(calls(&h, "jog").len(), 5);
}

/// A result worked out for one axis is never saved for another.
#[test]
fn changing_the_axis_rearms_the_move_and_clears_the_result() {
    let mut h = tuning(&mid());
    click(&mut h, "Move X+ 100 mm");
    work_it_out(&mut h, json!({ "current": 800.0, "new": 808.0, "applied": false }));
    assert!(h.query_by_label("Save new steps per mm").is_some());
    click(&mut h, "Y");
    new_report(&mut h);
    assert!(h.query_by_label("Save new steps per mm").is_none(), "the X result is gone");
    assert!(!disabled(&h, "Move Y+ 100 mm"), "the move is armed for Y");
}

// ---- A2b: typed, never dragged; big changes ask; Undo ----

#[test]
fn measured_distance_ignores_drag() {
    let mut h = tuning(&mid());
    click(&mut h, "Move X+ 100 mm");
    drag_field(&mut h, "Measured distance");
    click(&mut h, "Work it out");
    assert_eq!(last(&h, "calibrate_steps")["measured_mm"], json!(100.0), "a drag changed the measured distance");
}

#[test]
fn move_distance_ignores_drag() {
    let mut h = tuning(&mid());
    drag_field(&mut h, "Distance");
    click(&mut h, "Move X+ 100 mm");
    assert_eq!(last(&h, "jog"), json!({ "feed": 1000.0, "x": 100.0 }), "a drag changed the distance");
}

#[test]
fn squaring_sizes_ignore_drag() {
    let mut h = squaring(&mid());
    drag_field(&mut h, "Width");
    drag_field(&mut h, "Height");
    click(&mut h, "Move to point 2");
    assert_eq!(last(&h, "jog"), json!({ "x": 100.0, "y": 0.0, "feed": 1500.0 }), "a drag changed the width");
    new_report(&mut h);
    click(&mut h, "Move to point 3");
    assert_eq!(last(&h, "jog"), json!({ "x": 0.0, "y": 100.0, "feed": 1500.0 }), "a drag changed the height");
}

#[test]
fn big_steps_change_asks_first() {
    let mut h = tuning(&mid());
    click(&mut h, "Move X+ 100 mm");
    work_it_out(&mut h, json!({ "current": 800.0, "new": 862.4, "applied": false }));
    click(&mut h, "Save new steps per mm");
    assert!(applied(&h).is_empty(), "nothing written before Yes");
    assert!(h.query_by_label_contains("800 → 862.4, +7.8 %").is_some(), "the confirm shows the change");
    // The question scrolls itself into view; wait for that as a person does.
    reveal(&mut h, "Cancel");
    click(&mut h, "Cancel");
    assert!(applied(&h).is_empty(), "Cancel writes nothing");
    assert!(h.query_by_label_contains("800 → 862.4").is_none(), "the confirm closes");
    // Closing the question shortens the page, and the scroll follows.
    reveal(&mut h, "Save new steps per mm");
    click(&mut h, "Save new steps per mm");
    reveal(&mut h, "Yes, save");
    click(&mut h, "Yes, save");
    assert_eq!(applied(&h), vec![json!({ "axis": "X", "commanded_mm": 100.0, "measured_mm": 100.0, "apply": true })]);
}

#[test]
fn big_steps_decrease_asks_too() {
    let mut h = tuning(&mid());
    click(&mut h, "Move X+ 100 mm");
    work_it_out(&mut h, json!({ "current": 800.0, "new": 744.0, "applied": false }));
    click(&mut h, "Save new steps per mm");
    assert!(applied(&h).is_empty(), "nothing written before Yes");
    assert!(h.query_by_label_contains("800 → 744, −7.0 %").is_some(), "the confirm shows the change");
}

#[test]
fn small_steps_change_saves_directly() {
    let mut h = tuning(&mid());
    click(&mut h, "Move X+ 100 mm");
    work_it_out(&mut h, json!({ "current": 800.0, "new": 820.0, "applied": false }));
    click(&mut h, "Save new steps per mm");
    assert_eq!(applied(&h).len(), 1, "+2.5 % saves at once");
    assert!(h.query_by_label("Yes, save").is_none(), "no question");
}

/// "Over 5 %" asks; exactly 5 % does not.
#[test]
fn five_percent_change_saves_directly() {
    let mut h = tuning(&mid());
    click(&mut h, "Move X+ 100 mm");
    work_it_out(&mut h, json!({ "current": 800.0, "new": 840.0, "applied": false }));
    click(&mut h, "Save new steps per mm");
    assert_eq!(applied(&h).len(), 1, "+5.0 % saves at once");
}

#[test]
fn steps_save_offers_undo() {
    let mut h = tuning(&mid());
    click(&mut h, "Y");
    click(&mut h, "Move Y+ 100 mm");
    work_it_out(&mut h, json!({ "current": 800.0, "new": 820.0, "applied": false }));
    h.state().be.shared.lock().unwrap().slots.insert("canned:calibrate_steps".into(), json!({ "current": 800.0, "new": 820.0, "applied": true }));
    click(&mut h, "Save new steps per mm");
    assert!(h.query_by_label("Saved in the firmware.").is_some());
    assert!(calls(&h, "settings_set").is_empty());
    click(&mut h, "Undo – back to 800");
    assert_eq!(calls(&h, "settings_set"), vec![json!({ "key": 101, "value": "800.000" })]);
    assert!(h.query_by_label("Steps per mm back to 800.").is_some());
    assert!(h.query_by_label("Undo – back to 800").is_none(), "Undo is done once");
}

#[test]
fn steps_undo_waits_for_a_quiet_machine() {
    let mut h = tuning(&mid());
    click(&mut h, "Move X+ 100 mm");
    work_it_out(&mut h, json!({ "current": 800.0, "new": 820.0, "applied": false }));
    h.state().be.shared.lock().unwrap().slots.insert("canned:calibrate_steps".into(), json!({ "current": 800.0, "new": 820.0, "applied": true }));
    click(&mut h, "Save new steps per mm");
    let mut busy = mid();
    busy.job.state = xsender_core::state::JobState::Running;
    set_status(&mut h, status(&busy));
    assert!(disabled(&h, "Undo – back to 800"), "Undo writes the firmware: not during a job");
    h.get_by_label("Undo – back to 800").click();
    h.run_steps(2);
    assert!(calls(&h, "settings_set").is_empty());
}

/// In the panel the steps have the card's width, not a window's: nothing
/// may run past the card edge, where it is cut off and cannot be clicked.
#[test]
fn open_helpers_fit_the_panel() {
    for (w, hh) in [(1600.0, 1000.0), (1366.0, 768.0)] {
        let mut h = harness_sized(Tab::Tools, status(&mid()), w, hh);
        click(&mut h, "Calibrate");
        for helper in ["Movement tuning…", "XY squaring…"] {
            click(&mut h, helper);
            h.run_steps(2);
            let cut = clipped_controls(&h);
            assert!(cut.is_empty(), "{w}×{hh}, {helper} open: controls past the card edge:\n{}", cut.join("\n"));
        }
    }
}

/// The big-change question opens where the person can see and answer it,
/// also on a laptop screen where step 5 is below the fold.
#[test]
fn big_change_confirm_in_view() {
    for (w, hh) in [(1600.0, 1000.0), (1366.0, 768.0)] {
        let mut h = harness_sized(Tab::Tools, status(&mid()), w, hh);
        h.state().be.shared.lock().unwrap().slots.insert("canned:jog".into(), json!({ "moved": true, "clamped_to_limits": false }));
        click(&mut h, "Calibrate");
        click(&mut h, "Movement tuning…");
        // Scrolled to, as a person does: on a laptop the steps go below the fold.
        reveal(&mut h, "Move X+ 100 mm");
        click(&mut h, "Move X+ 100 mm");
        reveal(&mut h, "Work it out");
        work_it_out(&mut h, json!({ "current": 800.0, "new": 862.4, "applied": false }));
        reveal(&mut h, "Save new steps per mm");
        click(&mut h, "Save new steps per mm");
        h.run_steps(6);
        let panel = rect_of(&h, "Machine panel");
        for b in ["Yes, save", "Cancel"] {
            let r = rect_of(&h, b);
            assert!(panel.contains_rect(r), "{w}×{hh}: `{b}` {r:?} is in view inside the panel {panel:?}");
        }
    }
}
