//! Window tests: the one probe-start step ("Before probing", Test circuit,
//! the two-step "Start without testing…") behind every probe button – the
//! Probe tab, the tool-change card and the Rotary page – and the rotary and
//! probe-tab details that go with it (plan 2026-12-16, card S4).

mod common;
use common::*;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{json, Value};
use xsender_core::state::{JobState, MachineState, PauseReason};
use xsender_ui::app::{App, Tab};

type H = egui_kittest::Harness<'static, App>;

/// The probe operations a start step may send.
const PROBE_OPS: [&str; 4] = ["probe", "toolchange_step", "rotary_probe_z", "rotary_find_center"];

/// Every probe call so far, in order.
fn probe_calls(h: &H) -> Vec<(String, Value)> {
    recorded(h).into_iter().filter(|(op, _)| PROBE_OPS.contains(&op.as_str())).collect()
}

/// A passed circuit test: the plate touches the bit when Test circuit is
/// pressed.
fn pass_circuit_test(h: &mut H) {
    h.state().be.shared.lock().unwrap().slots.insert("canned:probe_test".into(), json!({ "triggered": true, "pins": "P" }));
    h.get_by_label("Test circuit").click_accesskit();
    h.run_steps(2);
}

/// The two-step start without a circuit test. Checks that the first step
/// only asks.
fn start_untested(h: &mut H) {
    h.get_by_label("Start without testing…").click_accesskit();
    h.run_steps(3);
    assert!(probe_calls(h).is_empty(), "the first step only asks: {:?}", probe_calls(h));
    h.get_by_label_contains("Start without a tested circuit?");
    h.get_by_label("Yes, start probing").click_accesskit();
    h.run_steps(3);
}

/// Clicks a probe button: the start step opens, and nothing is probed yet.
fn open_step(h: &mut H, button: &str) {
    h.get_by_label(button).click_accesskit();
    h.run_steps(3);
    assert!(probe_calls(h).is_empty(), "`{button}` probes only after the start step: {:?}", probe_calls(h));
    h.get_by_label("Before probing");
    h.get_by_label("! Circuit not tested yet – press Test circuit and touch the plate to the bit first.");
    assert!(h.query_by_label("Start probing").is_none(), "no one-click start while the circuit is untested");
}

// ---- Tool-change card -----------------------------------------------------

/// A job waiting at a tool change (T2, line 3) with the helper's steps.
fn tool_change(strategy: &str, steps: Value, done: Value) -> H {
    tool_change_sized(strategy, steps, done, (1600.0, 1000.0))
}

fn at_tool_change() -> MachineState {
    let mut m = machine("Idle");
    m.job.state = JobState::Paused;
    m.job.total_lines = 4;
    m.job.pause_reason = Some(PauseReason::ToolChange { tool: 2, line: 3 });
    m
}

fn tool_change_sized(strategy: &str, steps: Value, done: Value, (w, hh): (f32, f32)) -> H {
    let mut h = harness_sized(Tab::Control, status(&machine("Idle")), w, hh);
    h.state().be.shared.lock().unwrap().slots.insert("canned:file_text".into(), json!({ "text": "G21 G90\nM3 S12000\nT2 M6\nG0 X1\n", "revision": 7 }));
    let mut st = status(&at_tool_change());
    st["file"] = json!({ "name": "two-tools.nc", "revision": 7, "info": { "total_lines": 4 } });
    set_status(&mut h, st);
    set_helper(&mut h, strategy, steps, done);
    h
}

fn set_helper(h: &mut H, strategy: &str, steps: Value, done: Value) {
    {
        let mut s = h.state().be.shared.lock().unwrap();
        let t = json!({ "active": true, "tool": 2, "line": 3, "count": 1, "strategy": strategy, "steps": steps, "done": done });
        s.slots.insert("canned:toolchange_status".into(), t.clone());
        s.slots.insert("tc".into(), t);
        s.slots.remove("tc_refresh");
    }
    h.run_steps(4);
}

/// The start step opens inside the tool-change card, where its button was.
fn open_card_step(h: &mut H, button: &str) {
    get_within(h, "Tool change card", button).click_accesskit();
    h.run_steps(3);
    assert!(probe_calls(h).is_empty(), "`{button}` probes only after the start step: {:?}", probe_calls(h));
    // A plain label carries its text as its value, which `get_within` does
    // not read: compare the rects.
    let (card, step) = (rect_of(h, "Tool change card"), rect_of(h, "Before probing"));
    assert!(card.contains_rect(step), "the step {step:?} is inside the card {card:?}");
    assert!(h.query_by_label("Start probing").is_none(), "no one-click start while the circuit is untested");
}

const FLEXIBLE: [&str; 4] = ["probe_initial", "manual_location", "change", "probe_new"];

#[test]
fn measure_old_tool_asks_for_circuit_test_first() {
    let mut h = tool_change("flexible", json!(FLEXIBLE), json!([]));
    open_card_step(&mut h, "Measure the old tool");
    start_untested(&mut h);
    assert_eq!(probe_calls(&h), vec![("toolchange_step".to_string(), json!({ "step": "probe_initial" }))]);
}

#[test]
fn measure_old_tool_runs_after_tested_circuit() {
    let mut h = tool_change("flexible", json!(FLEXIBLE), json!([]));
    open_card_step(&mut h, "Measure the old tool");
    pass_circuit_test(&mut h);
    get_within(&h, "Tool change card", "Start probing").click_accesskit();
    h.run_steps(3);
    assert_eq!(probe_calls(&h), vec![("toolchange_step".to_string(), json!({ "step": "probe_initial" }))]);
    assert!(h.query_by_label("Before probing").is_none(), "the step closes once the probe starts");
}

#[test]
fn measure_new_tool_asks_for_circuit_test_first() {
    let mut h = tool_change("flexible", json!(FLEXIBLE), json!(["probe_initial", "manual_location", "change"]));
    open_card_step(&mut h, "Measure the new tool");
    start_untested(&mut h);
    assert_eq!(probe_calls(&h), vec![("toolchange_step".to_string(), json!({ "step": "probe_new" }))]);
}

#[test]
fn measure_new_tool_runs_after_tested_circuit() {
    let mut h = tool_change("flexible", json!(FLEXIBLE), json!(["probe_initial", "manual_location", "change"]));
    open_card_step(&mut h, "Measure the new tool");
    pass_circuit_test(&mut h);
    get_within(&h, "Tool change card", "Start probing").click_accesskit();
    h.run_steps(3);
    assert_eq!(probe_calls(&h), vec![("toolchange_step".to_string(), json!({ "step": "probe_new" }))]);
}

/// The first measurement of a fixed-sensor change ("Measure the tool
/// length") moves the tool onto the sensor too.
#[test]
fn measure_tool_length_asks_for_circuit_test_first() {
    let mut h = tool_change("flexible", json!(["probe_length", "change", "probe_new"]), json!([]));
    open_card_step(&mut h, "Measure the tool length");
    start_untested(&mut h);
    assert_eq!(probe_calls(&h), vec![("toolchange_step".to_string(), json!({ "step": "probe_length" }))]);
}

/// Redo of a measuring step probes again: the same start step.
#[test]
fn redo_of_a_measuring_step_asks_for_circuit_test_first() {
    let mut h = tool_change("flexible", json!(FLEXIBLE), json!(["probe_initial"]));
    // The step before "Go to the change spot" is "Measure the old tool".
    open_card_step(&mut h, "Redo previous step");
    start_untested(&mut h);
    assert_eq!(probe_calls(&h), vec![("toolchange_step".to_string(), json!({ "step": "probe_initial" }))]);
    // Redo of a step that does not probe still goes at once.
    clear(&h);
    set_helper(&mut h, "flexible", json!(FLEXIBLE), json!(["probe_initial", "manual_location"]));
    get_within(&h, "Tool change card", "Redo previous step").click_accesskit();
    h.run_steps(3);
    assert_eq!(last(&h, "toolchange_step"), json!({ "step": "manual_location" }));
}

/// Pause strategy: Set Z for the new tool sits in the card's foot.
#[test]
fn probe_work_surface_asks_for_circuit_test_first() {
    let mut h = tool_change("pause", json!(["change"]), json!(["change"]));
    open_card_step(&mut h, "Probe the work surface");
    start_untested(&mut h);
    assert_eq!(probe_calls(&h), vec![("toolchange_step".to_string(), json!({ "step": "probe_plate" }))]);
}

/// Standard strategy: Set Z is a step of its own.
#[test]
fn probe_work_surface_runs_after_tested_circuit() {
    let mut h = tool_change("standard", json!(["change", "set_z"]), json!(["change"]));
    open_card_step(&mut h, "Probe the work surface");
    pass_circuit_test(&mut h);
    get_within(&h, "Tool change card", "Start probing").click_accesskit();
    h.run_steps(3);
    assert_eq!(probe_calls(&h), vec![("toolchange_step".to_string(), json!({ "step": "probe_plate" }))]);
}

/// Cancel closes the step without probing; the button is back.
#[test]
fn cancel_closes_the_start_step_without_probing() {
    let mut h = tool_change("pause", json!(["change"]), json!(["change"]));
    open_card_step(&mut h, "Probe the work surface");
    get_within(&h, "Tool change card", "Cancel").click_accesskit();
    h.run_steps(3);
    assert!(h.query_by_label("Before probing").is_none());
    get_within(&h, "Tool change card", "Probe the work surface");
    assert!(probe_calls(&h).is_empty());
}

/// A step opened at one tool change does not carry over to the next one.
#[test]
fn a_new_tool_change_closes_an_open_start_step() {
    let mut h = tool_change("pause", json!(["change"]), json!(["change"]));
    open_card_step(&mut h, "Probe the work surface");
    pass_circuit_test(&mut h);
    let mut m = at_tool_change();
    m.job.pause_reason = Some(PauseReason::ToolChange { tool: 3, line: 3 });
    let mut st = status(&m);
    st["file"] = json!({ "name": "two-tools.nc", "revision": 7, "info": { "total_lines": 4 } });
    set_status(&mut h, st);
    {
        let mut s = h.state().be.shared.lock().unwrap();
        let t = json!({ "active": true, "tool": 3, "line": 3, "count": 1, "strategy": "pause", "steps": ["change"], "done": ["change"] });
        s.slots.insert("canned:toolchange_status".into(), t.clone());
        s.slots.insert("tc".into(), t);
    }
    h.run_steps(4);
    assert!(h.query_by_label("Before probing").is_none(), "T3's card starts without T2's step");
    get_within(&h, "Tool change card", "Probe the work surface");
    assert!(probe_calls(&h).is_empty());
}

/// Fixed tool sensor, wired and not clipped on: see the open question in the
/// S4 report. Until the owner decides, its measuring steps take the same
/// start step as a plate (the safe side).
#[test]
fn fixed_sensor_measure_still_takes_the_start_step() {
    let mut h = tool_change("fixed_sensor", json!(["probe_initial", "change", "probe_new"]), json!([]));
    open_card_step(&mut h, "Measure the old tool");
    start_untested(&mut h);
    assert_eq!(probe_calls(&h), vec![("toolchange_step".to_string(), json!({ "step": "probe_initial" }))]);
}

/// The Start buttons inside the step follow the probe's gate: a machine that
/// stops being idle (here an alarm) is not probed, also after a passed test.
#[test]
fn start_waits_for_the_gate_inside_the_step() {
    let mut h = tool_change("pause", json!(["change"]), json!(["change"]));
    open_card_step(&mut h, "Probe the work surface");
    pass_circuit_test(&mut h);
    let mut m = at_tool_change();
    m.status.state = "Hold:0".into();
    let mut st = status(&m);
    st["file"] = json!({ "name": "two-tools.nc", "revision": 7, "info": { "total_lines": 4 } });
    set_status(&mut h, st);
    let start = get_within(&h, "Tool change card", "Start probing");
    assert!(start.accesskit_node().is_disabled(), "Start waits while the controller holds");
    start.click();
    h.run_steps(3);
    assert!(probe_calls(&h).is_empty(), "{:?}", probe_calls(&h));
}

// ---- Rotary page ----------------------------------------------------------

fn a_axis_machine() -> MachineState {
    let mut m = machine("Idle");
    m.connection.axes = Some("XYZA".into());
    m.status.a = Some(0.0);
    m.settings.insert(103, "35.556".into());
    m
}

/// The Rotary page, Zero part, on a TTC450 Ultra profile (it knows the
/// axis height, so "Zero Z on the axis" shows).
fn rotary_zero() -> H {
    let mut h = harness(Tab::Tools, status(&a_axis_machine()));
    patch_config(&mut h, json!({ "machine_profile": "twotrees_ttc450_ultra", "rotary": { "show_tab": true } }));
    h.get_by_label("Rotary").click();
    h.run_steps(3);
    h.get_by_label("Zero").click();
    h.run_steps(3);
    h
}

const ON_AXIS: &str = "Zero Z on the axis: touch the bed (50 mm below the axis)";
const CENTRE: &str = "Find the rotary centre (Y and Z)";

#[test]
fn rotary_probe_z_asks_for_circuit_test_first() {
    let mut h = rotary_zero();
    open_step(&mut h, "Probe rotary Z");
    start_untested(&mut h);
    assert_eq!(probe_calls(&h), vec![("rotary_probe_z".to_string(), json!({ "offset": 39.0 }))]);
}

#[test]
fn rotary_probe_z_runs_after_tested_circuit() {
    let mut h = rotary_zero();
    open_step(&mut h, "Probe rotary Z");
    pass_circuit_test(&mut h);
    h.get_by_label("Start probing").click_accesskit();
    h.run_steps(3);
    assert_eq!(probe_calls(&h), vec![("rotary_probe_z".to_string(), json!({ "offset": 39.0 }))]);
}

#[test]
fn rotary_zero_on_axis_asks_for_circuit_test_first() {
    let mut h = rotary_zero();
    open_step(&mut h, ON_AXIS);
    start_untested(&mut h);
    assert_eq!(probe_calls(&h), vec![("rotary_probe_z".to_string(), json!({ "offset": -50.0 }))]);
}

#[test]
fn rotary_zero_on_axis_runs_after_tested_circuit() {
    let mut h = rotary_zero();
    open_step(&mut h, ON_AXIS);
    pass_circuit_test(&mut h);
    h.get_by_label("Start probing").click_accesskit();
    h.run_steps(3);
    assert_eq!(probe_calls(&h), vec![("rotary_probe_z".to_string(), json!({ "offset": -50.0 }))]);
}

#[test]
fn rotary_find_centre_asks_for_circuit_test_first() {
    let mut h = rotary_zero();
    open_step(&mut h, CENTRE);
    start_untested(&mut h);
    assert_eq!(probe_calls(&h), vec![("rotary_find_center".to_string(), json!({ "offset": 39.0 }))]);
}

#[test]
fn rotary_find_centre_runs_after_tested_circuit() {
    let mut h = rotary_zero();
    open_step(&mut h, CENTRE);
    pass_circuit_test(&mut h);
    h.get_by_label("Start probing").click_accesskit();
    h.run_steps(3);
    assert_eq!(probe_calls(&h), vec![("rotary_find_center".to_string(), json!({ "offset": 39.0 }))]);
}

/// One step is open at a time, and each one starts with a fresh test: a
/// test made for one button does not count for another.
#[test]
fn each_start_step_needs_its_own_circuit_test() {
    let mut h = rotary_zero();
    open_step(&mut h, "Probe rotary Z");
    pass_circuit_test(&mut h);
    h.get_by_label("Start probing");
    open_step(&mut h, CENTRE);
    assert_eq!(h.query_all_by_label("Before probing").count(), 1, "one step open at a time");
    assert!(h.query_by_label("Start probing").is_none(), "the old test does not count here");
    assert!(probe_calls(&h).is_empty());
}

/// The probe keys open and start the Probe tab's step (`keys.rs`). That
/// closes a step open elsewhere: it must not come back afterwards with the
/// tab's circuit test counted for it.
#[test]
fn the_probe_keys_close_a_start_step_open_elsewhere() {
    let mut h = rotary_zero();
    patch_config(&mut h, json!({ "shortcuts": { "probe_start": "Ctrl+P", "probe_confirm": "Ctrl+Enter" } }));
    open_step(&mut h, "Probe rotary Z");
    chord(&mut h, egui::Modifiers::CTRL, egui::Key::P);
    assert_eq!(h.state().tab(), Tab::Probe);
    assert_eq!(h.query_all_by_label("Before probing").count(), 1, "one step open at a time");
    pass_circuit_test(&mut h);
    chord(&mut h, egui::Modifiers::CTRL, egui::Key::Enter);
    assert_eq!(probe_calls(&h), vec![("probe".to_string(), json!({ "kind": "z" }))]);
    h.get_by_role_and_label(egui::accesskit::Role::Tab, "Tools").click();
    h.run_steps(3);
    h.get_by_label("Probe rotary Z");
    assert!(h.query_by_label("Before probing").is_none(), "the rotary step was closed by the keys");
    assert!(h.query_by_label("Start probing").is_none());
}

// ---- Probe tab ------------------------------------------------------------

fn probe_tab() -> H {
    let mut h = harness(Tab::Probe, status(&machine("Idle")));
    h.run_steps(2);
    h
}

/// D3: Test circuit lives only inside "Before probing", so a test is never
/// made and then thrown away when the step opens.
#[test]
fn circuit_test_kept_into_confirm() {
    let mut h = probe_tab();
    assert!(h.query_by_label("Test circuit").is_none(), "no Test circuit outside the step");
    open_step(&mut h, "Probe…");
    pass_circuit_test(&mut h);
    h.get_by_label("Circuit closed – the plate works");
    h.state().be.shared.lock().unwrap().slots.insert("canned:probe".into(), json!({ "ok": true }));
    h.get_by_label("Start probing").click_accesskit();
    h.run_steps(3);
    assert_eq!(probe_calls(&h), vec![("probe".to_string(), json!({ "kind": "z" }))]);
}

/// D3: the Z routine shows only what it uses: no XY wall, no side
/// clearance, no drop beside the plate.
#[test]
fn z_routine_hides_xy_fields() {
    let mut h = probe_tab();
    h.get_by_label("Probe settings").click();
    h.run_steps(2);
    h.get_by_label("Z thickness");
    h.get_by_label("Final Z lift");
    for f in ["XY wall", "Side clearance", "Drop beside plate"] {
        assert!(h.query_by_label(f).is_none(), "the Z routine does not use {f}");
    }
    h.get_by_label("XYZ").click();
    h.run_steps(3);
    for f in ["XY wall", "Side clearance", "Drop beside plate"] {
        h.get_by_label(f);
    }
}

/// F5: the passed-test line wraps in a narrow machine card instead of being
/// cut at its edge.
#[test]
fn circuit_result_wraps_in_narrow_panel() {
    for (w, hh) in [(1600.0, 1000.0), (1366.0, 768.0), (800.0, 900.0)] {
        for density in ["comfortable", "shop_floor"] {
            let mut h = harness_sized(Tab::Probe, status(&machine("Idle")), w, hh);
            patch_config(&mut h, json!({ "ui_density": density }));
            h.run_steps(3);
            open_step(&mut h, "Probe…");
            pass_circuit_test(&mut h);
            let panel = rect_of(&h, "Machine panel");
            let line = rect_of(&h, "Circuit closed – the plate works");
            assert!(line.max.x <= panel.max.x, "{w}×{hh} {density}: the line {line:?} stays inside the card {panel:?}");
        }
    }
}

// ---- Rotary page: typed fields, one show switch, board values -------------

/// A2a: "Surface above the axis" sets where Z 0 goes: typed, never dragged.
#[test]
fn surface_above_axis_ignores_drag() {
    let mut h = rotary_zero();
    let before = h.get_by_label("Surface above the axis").value();
    assert_eq!(before.as_deref(), Some("39.000 mm"), "the default, 39 mm, as the typed field shows it");
    drag_field(&mut h, "Surface above the axis");
    assert_eq!(h.get_by_label("Surface above the axis").value(), before, "a drag changes nothing");
    open_step(&mut h, "Probe rotary Z");
    start_untested(&mut h);
    assert_eq!(last(&h, "rotary_probe_z"), json!({ "offset": 39.0 }));
}

/// D5: the page switch lives only in Settings › Machine.
#[test]
fn rotary_page_has_no_show_toggle() {
    let mut h = harness(Tab::Tools, status(&a_axis_machine()));
    patch_config(&mut h, json!({ "rotary": { "show_tab": true } }));
    h.get_by_label("Rotary").click();
    h.run_steps(3);
    h.get_by_label("3D view: files zeroed on the stock surface");
    assert!(h.query_by_label("Always show the Rotary page").is_none());
    h.get_by_role_and_label(egui::accesskit::Role::Tab, "Settings").click();
    h.run_steps(3);
    settings_page(&mut h, "Machine");
    reveal(&mut h, "Show the Rotary page in Tools");
}

/// D5: steps per degree saved in xsender that the board does not have yet
/// get a chip; equal values get none.
#[test]
fn steps_differ_chip_shown() {
    let mut h = harness(Tab::Tools, status(&a_axis_machine()));
    patch_config(&mut h, json!({ "rotary": { "show_tab": true, "resolution": 40.0 } }));
    h.get_by_label("Rotary").click();
    h.run_steps(3);
    h.get_by_label("Not on the board yet – Save");
    patch_config(&mut h, json!({ "rotary": { "resolution": 35.556 } }));
    assert!(h.query_by_label("Not on the board yet – Save").is_none(), "the board has it");
    // Hazard H52: xsender's generic value, never set by the person, is not
    // offered for writing over the board's own $103.
    patch_config(&mut h, json!({ "rotary": { "resolution": 19.75308642 } }));
    h.get_by_label("Board now: 35.556 steps/°");
    assert!(h.query_by_label("Not on the board yet – Save").is_none(), "no nudge to write the generic default");
    // A Y-port rotary with rotary mode off keeps its values for later: $101
    // is the Y axis then, so no chip.
    let mut h = harness(Tab::Tools, status(&machine("Idle")));
    patch_config(&mut h, json!({ "rotary": { "show_tab": true, "resolution": 40.0 } }));
    h.get_by_label("Rotary").click();
    h.run_steps(3);
    assert!(h.query_by_label("Not on the board yet – Save").is_none(), "$101 is Y while rotary mode is off");
}

// ---- Tool-change card foot ------------------------------------------------

/// F4: the way past the steps is a quiet link, well away from Stop job.
#[test]
fn skip_steps_apart_from_stop_job() {
    for size in [(1600.0, 1000.0), (800.0, 900.0)] {
        let h = tool_change_sized("standard", json!(["change", "set_z"]), json!([]), size);
        let skip = get_within(&h, "Tool change card", "Skip the steps…");
        let (a, b) = (skip.rect(), get_within(&h, "Tool change card", "Stop job").rect());
        let dx = (a.min.x - b.max.x).max(b.min.x - a.max.x).max(0.0);
        let dy = (a.min.y - b.max.y).max(b.min.y - a.max.y).max(0.0);
        let gap = dx.hypot(dy);
        assert!(gap >= 24.0, "{size:?}: Skip the steps… {a:?} is {gap} px from Stop job {b:?}");
        assert_ne!(skip.accesskit_node().role(), egui::accesskit::Role::Button, "{size:?}: a quiet link, not a button");
    }
}
