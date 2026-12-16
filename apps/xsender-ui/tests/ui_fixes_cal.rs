//! Window tests of fix card F2 (UI plan 2026-12-16, section 8a): steps per
//! mm saved only as checked and only for its own axis (X3), helper moves
//! that count once the jog answered and wait for a fresh position (X7),
//! helper keys at the motion floor, the probe-start circuit test tied to
//! its step and link, and the emphasised lines in the semibold face.

mod common;
use common::*;
use egui::epaint::{ClippedShape, Shape};
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;
use serde_json::{json, Value};
use xsender_core::state::{ConnState, MachineState};
use xsender_ui::app::{App, Tab};
use xsender_ui::theme::{layout, ty, Density};

type H = Harness<'static, App>;

/// An idle, homed machine in the middle of its travel, with room in every
/// direction (X and Y −300…0, Z −100…0).
fn mid() -> MachineState {
    let mut m = machine("Idle");
    m.status.mpos = [-150.0, -150.0, -50.0];
    m.settings.insert(100, "800".into());
    m.settings.insert(101, "800".into());
    m
}

/// The daemon's answer to a helper jog that moved.
fn jog_answer() -> Value {
    json!({ "moved": true, "clamped_to_limits": false })
}

fn click(h: &mut H, label: &str) {
    assert!(h.query_by_label(label).is_some(), "no `{label}` on the page");
    h.get_by_label(label).click();
    h.run_steps(2);
}

fn disabled(h: &H, label: &str) -> bool {
    assert!(h.query_by_label(label).is_some(), "no `{label}` on the page");
    h.get_by_label(label).accesskit_node().is_disabled()
}

fn slot(h: &H, key: &str) -> Option<Value> {
    h.state().be.shared.lock().unwrap().slots.get(key).cloned()
}

fn set_slot(h: &mut H, key: &str, v: Value) {
    h.state().be.shared.lock().unwrap().slots.insert(key.into(), v);
    h.run_steps(2);
}

fn unset_slot(h: &H, key: &str) {
    h.state().be.shared.lock().unwrap().slots.remove(key);
}

/// The next status report: the same machine, one report later.
fn new_report(h: &mut H) {
    let mut st = h.state().be.shared.lock().unwrap().status.clone().expect("a status");
    let seq = st["machine"]["status"]["seq"].as_u64().unwrap_or(0);
    st["machine"]["status"]["seq"] = json!(seq + 1);
    set_status(h, st);
}

/// Tools › Calibrate with `helper` open, on `m`, at `w`×`hh`.
fn calibrate_sized(m: &MachineState, helper: &str, (w, hh): (f32, f32)) -> H {
    let mut h = harness_sized(Tab::Tools, status(m), w, hh);
    click(&mut h, "Calibrate");
    click(&mut h, helper);
    h
}

fn tuning() -> H {
    calibrate_sized(&mid(), "Movement tuning…", (1600.0, 1000.0))
}

fn squaring() -> H {
    calibrate_sized(&mid(), "XY squaring…", (1600.0, 1000.0))
}

/// Movement tuning after the X+ 100 mm move has answered.
fn tuning_moved() -> H {
    let mut h = tuning();
    set_slot(&mut h, "canned:jog", jog_answer());
    click(&mut h, "Move X+ 100 mm");
    h
}

fn applied(h: &H) -> Vec<Value> {
    calls(h, "calibrate_steps").into_iter().filter(|a| a["apply"] == json!(true)).collect()
}

// ---- X3: steps per mm ------------------------------------------------------

/// R1-S1: "Work it out", then a new Measured distance, then Save. The
/// result shown was worked out for the old distance; a Save now would
/// write a value nobody saw (here twice the steps, with no question).
#[test]
fn editing_measured_after_work_it_out_drops_the_result() {
    let mut h = tuning_moved();
    set_slot(&mut h, "canned:calibrate_steps", json!({ "current": 800.0, "new": 808.0, "applied": false }));
    click(&mut h, "Work it out");
    h.get_by_label("Steps per mm: now 800.0, should be 808.0");
    unset_slot(&h, "canned:calibrate_steps");
    h.get_by_label("Measured distance").set_value_accesskit(50.0);
    h.run_steps(2);
    assert!(h.query_by_label("Save new steps per mm").is_none(), "Save still offers the result worked out for 100 mm after Measured became 50 mm");
    assert!(h.query_by_label_contains("should be 808").is_none(), "the old result is still shown");
    assert!(applied(&h).is_empty(), "nothing written: {:?}", applied(&h));
    // Worked out again, Save writes the distances that were checked.
    set_slot(&mut h, "canned:calibrate_steps", json!({ "current": 800.0, "new": 1600.0, "applied": false }));
    click(&mut h, "Work it out");
    click(&mut h, "Save new steps per mm");
    assert!(applied(&h).is_empty(), "+100 % asks first");
    reveal(&mut h, "Yes, save");
    click(&mut h, "Yes, save");
    assert_eq!(applied(&h), vec![json!({ "axis": "X", "commanded_mm": 100.0, "measured_mm": 50.0, "apply": true })]);
}

/// R4-S1b: Save on X, a switch to Y before the answer, then the answer.
/// It is X's: the Y page must not say "Saved" or offer an Undo, which
/// would write X's old value into $101.
#[test]
fn late_save_answer_for_x_is_not_shown_on_y() {
    let mut h = tuning_moved();
    set_slot(&mut h, "canned:calibrate_steps", json!({ "current": 800.0, "new": 808.0, "applied": false }));
    click(&mut h, "Work it out");
    set_slot(&mut h, "canned:calibrate_steps", json!({ "current": 800.0, "new": 808.0, "applied": true }));
    click(&mut h, "Save new steps per mm");
    h.get_by_label("Saved in the firmware.");
    // What the window stored for that answer, as it arrives late.
    let late = slot(&h, "tuning").expect("the save answer");
    click(&mut h, "Y");
    assert!(h.query_by_label("Saved in the firmware.").is_none(), "the X answer is gone on the switch");
    set_slot(&mut h, "tuning", late);
    assert!(h.query_by_label("Saved in the firmware.").is_none(), "X's save shown as saved for Y");
    assert!(h.query_by_label("Undo – back to 800").is_none(), "an Undo on the Y page for X's save: it would write $101");
    assert!(calls(&h, "settings_set").is_empty());
}

/// The answer names its axis, and Undo writes that axis: the X answer that
/// arrives after a switch to Y and back to X undoes $100.
#[test]
fn late_save_answer_undo_writes_its_own_axis() {
    let mut h = tuning_moved();
    set_slot(&mut h, "canned:calibrate_steps", json!({ "current": 800.0, "new": 808.0, "applied": false }));
    click(&mut h, "Work it out");
    set_slot(&mut h, "canned:calibrate_steps", json!({ "current": 800.0, "new": 808.0, "applied": true }));
    click(&mut h, "Save new steps per mm");
    let late = slot(&h, "tuning").expect("the save answer");
    click(&mut h, "Y");
    click(&mut h, "X");
    set_slot(&mut h, "tuning", late);
    click(&mut h, "Undo – back to 800");
    assert_eq!(calls(&h, "settings_set"), vec![json!({ "key": 100, "value": "800.000" })]);
}

// ---- X7: helper moves count on success, and wait for a fresh position -----

/// R1-M4: a jog that never answered (it failed) did not move: no "Moved",
/// nothing to measure, and the move is armed again.
#[test]
fn tuning_move_counts_only_after_the_jog_answers() {
    let mut h = tuning();
    click(&mut h, "Move X+ 100 mm");
    assert_eq!(calls(&h, "jog"), vec![json!({ "feed": 1000.0, "x": 100.0 })]);
    assert!(h.query_by_label("Moved X+ 100 mm.").is_none(), "\"Moved\" without an answer from the jog");
    assert!(disabled(&h, "Work it out"), "measuring a move that did not happen");
    assert!(!disabled(&h, "Move X+ 100 mm"), "a failed move is armed again");
}

#[test]
fn tuning_move_counts_after_the_jog_answers() {
    let h = tuning_moved();
    h.get_by_label("Moved X+ 100 mm.");
    assert!(!disabled(&h, "Work it out"));
    assert!(disabled(&h, "Move X+ 100 mm"), "done once");
}

#[test]
fn squaring_corner_counts_only_after_the_jog_answers() {
    let mut h = squaring();
    click(&mut h, "Move to point 2");
    assert_eq!(calls(&h, "jog").len(), 1);
    assert!(h.query_by_label("Mark point 1 now.").is_some(), "a corner without an answer counted as reached: the page asks to mark another point");
    assert!(h.query_by_label("Move to point 3").is_none(), "a corner without an answer counted as reached");
}

/// R4 m1: the room for the next corner is worked out from the position;
/// until a report newer than the jog's answer the position is the old one.
#[test]
fn next_corner_waits_for_a_newer_status_report() {
    let mut h = squaring();
    set_slot(&mut h, "canned:jog", jog_answer());
    click(&mut h, "Move to point 2");
    assert!(disabled(&h, "Move to point 3"), "the next corner is checked against the position from before the move");
    h.get_by_label("Move to point 3").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "jog").len(), 1, "nothing more moves");
    new_report(&mut h);
    assert!(!disabled(&h, "Move to point 3"), "a newer report opens it");
}

/// While any jog runs (a helper jog of step 2 too) the position is moving:
/// the one-shot move waits.
#[test]
fn helper_move_waits_while_a_jog_runs() {
    let mut h = tuning();
    h.state().be.shared.lock().unwrap().busy.insert("jog".into(), std::time::Instant::now());
    h.run_steps(2);
    assert!(disabled(&h, "Move X+ 100 mm"), "the move is on while a jog runs");
    h.get_by_label("Move X+ 100 mm").click();
    h.run_steps(2);
    assert!(calls(&h, "jog").is_empty());
    h.state().be.shared.lock().unwrap().busy.remove("jog");
    new_report(&mut h);
    assert!(!disabled(&h, "Move X+ 100 mm"));
}

// ---- X7: sizes, typed diagonals, one direction group ----------------------

/// R8-S2: the helper jog keys and one-shot moves move the machine: jog-key
/// size and the motion floor, in both densities.
#[test]
fn helper_keys_and_moves_meet_the_motion_floor() {
    for (density, d) in [("comfortable", Density::Comfortable), ("shop_floor", Density::ShopFloor)] {
        let m = layout::of(d);
        for (helper, keys, mv) in [("Movement tuning…", ["Helper jog X−", "Helper jog X+"], "Move X+ 100 mm"), ("XY squaring…", ["Helper jog Y−", "Helper jog Z+"], "Move to point 2")] {
            let mut h = harness_sized(Tab::Tools, status(&mid()), 1600.0, 1000.0);
            patch_config(&mut h, json!({ "ui_density": density }));
            click(&mut h, "Calibrate");
            click(&mut h, helper);
            for k in keys {
                let r = rect_of(&h, k);
                assert!(r.width() >= m.jog_key.x - 0.5 && r.height() >= m.jog_key.y - 0.5, "{density} {helper}: `{k}` is {:?}, under the jog key {:?}", r.size(), m.jog_key);
            }
            let r = rect_of(&h, mv);
            assert!(r.height() >= m.motion_h - 0.5, "{density}: `{mv}` is {} high, under the motion floor {}", r.height(), m.motion_h);
        }
    }
}

/// R3 m4: the diagonals are typed, never dragged.
#[test]
fn squaring_diagonals_ignore_drag() {
    let mut h = squaring();
    drag_field(&mut h, "Diagonal 1 → 3");
    drag_field(&mut h, "Diagonal 2 → 4");
    click(&mut h, "Check squareness");
    let c = last(&h, "squaring_calc");
    assert_eq!((c["diagonal_a"].clone(), c["diagonal_b"].clone()), (json!(141.42), json!(141.42)), "a drag changed a diagonal");
}

/// R8-S3: Direction is one choice group: both options on one row, in every
/// size and density.
#[test]
fn direction_is_one_choice_group() {
    for (w, hh) in [(1600.0, 1000.0), (1366.0, 768.0), (800.0, 900.0)] {
        for density in ["comfortable", "shop_floor"] {
            let mut h = harness_sized(Tab::Tools, status(&mid()), w, hh);
            patch_config(&mut h, json!({ "ui_density": density }));
            click(&mut h, "Calibrate");
            click(&mut h, "Movement tuning…");
            let (a, b) = (rect_of(&h, "Positive (+)"), rect_of(&h, "Negative (−)"));
            assert!((a.center().y - b.center().y).abs() < 0.5, "{w}×{hh} {density}: the group splits: {a:?} {b:?}");
            let panel = rect_of(&h, "Machine panel");
            assert!(panel.min.x <= a.min.x && b.max.x <= panel.max.x, "{w}×{hh} {density}: the group {a:?} {b:?} runs past the card {panel:?}");
        }
    }
}

// ---- Probe start -----------------------------------------------------------

fn a_axis_machine() -> MachineState {
    let mut m = machine("Idle");
    m.connection.axes = Some("XYZA".into());
    m.status.a = Some(0.0);
    m.settings.insert(103, "35.556".into());
    m
}

fn rotary_zero_sized(w: f32, hh: f32, density: &str) -> H {
    let mut h = harness_sized(Tab::Tools, status(&a_axis_machine()), w, hh);
    patch_config(&mut h, json!({ "ui_density": density, "machine_profile": "twotrees_ttc450_ultra", "rotary": { "show_tab": true } }));
    h.get_by_label("Rotary").click();
    h.run_steps(3);
    h.get_by_label("Zero").click();
    h.run_steps(3);
    h
}

fn rotary_zero() -> H {
    rotary_zero_sized(1600.0, 1000.0, "comfortable")
}

fn open(h: &mut H, button: &str) {
    reveal(h, button);
    h.get_by_label(button).click_accesskit();
    h.run_steps(3);
    h.get_by_label("Before probing");
}

fn pass_circuit_test(h: &mut H) {
    set_slot(h, "canned:probe_test", json!({ "triggered": true, "pins": "P" }));
    h.get_by_label("Test circuit").click_accesskit();
    h.run_steps(2);
    unset_slot(h, "canned:probe_test");
}

const NOT_TESTED: &str = "! Circuit not tested yet – press Test circuit and touch the plate to the bit first.";

/// R1-M3: Test circuit pressed in one step, the answer arrives after that
/// step closed and another opened. It belongs to the closed step.
#[test]
fn late_circuit_answer_counts_only_for_its_step() {
    let mut h = rotary_zero();
    open(&mut h, "Probe rotary Z");
    pass_circuit_test(&mut h);
    h.get_by_label("Start probing");
    let late = slot(&h, "probe_test").expect("the circuit answer");
    click(&mut h, "Cancel");
    open(&mut h, "Find the rotary centre (Y and Z)");
    set_slot(&mut h, "probe_test", late);
    assert!(h.query_by_label(NOT_TESTED).is_some(), "the step does not say the circuit is untested");
    assert!(h.query_by_label("Start probing").is_none(), "a test of the closed step counts for this one");
}

/// R4 m8: a lost link ends the circuit test: the clip may be off by the
/// time the link is back.
#[test]
fn lost_link_forgets_the_circuit_test() {
    let mut h = rotary_zero();
    open(&mut h, "Probe rotary Z");
    pass_circuit_test(&mut h);
    h.get_by_label("Start probing");
    let mut gone = a_axis_machine();
    gone.connection.state = ConnState::Disconnected;
    set_status(&mut h, status(&gone));
    set_status(&mut h, status(&a_axis_machine()));
    assert!(h.query_by_label(NOT_TESTED).is_some(), "the step does not say the circuit is untested");
    assert!(h.query_by_label("Start probing").is_none(), "the test from before the lost link still counts");
}

/// A link that dropped and came back between two frames: the board's count
/// of interruptions went up, so the test is from before it.
#[test]
fn new_link_forgets_the_circuit_test() {
    let mut h = rotary_zero();
    open(&mut h, "Probe rotary Z");
    pass_circuit_test(&mut h);
    let mut again = a_axis_machine();
    again.interruptions = 1;
    set_status(&mut h, status(&again));
    assert!(h.query_by_label(NOT_TESTED).is_some(), "the step does not say the circuit is untested");
    assert!(h.query_by_label("Start probing").is_none(), "the test from before the new link still counts");
}

/// R8 m2: the risk line stands on its own line above the two buttons.
#[test]
fn untested_risk_line_above_the_buttons() {
    for (w, hh) in [(1600.0, 1000.0), (800.0, 900.0)] {
        let mut h = rotary_zero_sized(w, hh, "comfortable");
        open(&mut h, "Probe rotary Z");
        h.get_by_label("Start without testing…").click_accesskit();
        h.run_steps(3);
        let risk = rect_of(&h, "Start without a tested circuit? If the clip is off, the bit drives into the plate.");
        for b in ["Yes, start probing", "Cancel"] {
            let r = rect_of(&h, b);
            assert!(risk.max.y <= r.min.y + 0.5, "{w}×{hh}: the risk line {risk:?} is beside `{b}` {r:?}, not above it");
        }
    }
}

/// R8 m8: Start probing is the step's main button: the large label.
#[test]
fn start_probing_is_the_main_button() {
    let mut h = rotary_zero();
    open(&mut h, "Probe rotary Z");
    pass_circuit_test(&mut h);
    let sizes: Vec<f32> = texts(&h.output().shapes, "Start probing").into_iter().map(|(_, size)| size).collect();
    assert!(!sizes.is_empty(), "no `Start probing` text painted");
    assert!(sizes.iter().all(|s| (*s - ty::BUTTON_LG).abs() < 0.01), "Start probing label sizes {sizes:?}, want the main button's {}", ty::BUTTON_LG);
}

/// R7 M1: "Zero Z on the axis…" and its open step wrap inside the card,
/// never cut at its edge.
#[test]
fn zero_on_axis_wraps_never_cut() {
    for (w, hh) in [(1600.0, 1000.0), (1366.0, 768.0), (800.0, 900.0)] {
        for density in ["comfortable", "shop_floor"] {
            let mut h = rotary_zero_sized(w, hh, density);
            let panel = rect_of(&h, "Machine panel");
            // The narrow layout's pinned safety bar is wider than the card
            // above it, by design: it is not part of the card.
            let bar = h.query_by_label("Safety actions").map(|n| n.rect());
            let past = |h: &H| -> Vec<String> {
                h.query_all_by(|n: &egui_kittest::kittest::AccessKitNode<'_>| {
                    let in_bar = |b: &egui::accesskit::Rect| bar.is_some_and(|r| r.contains(egui::pos2(b.x0 as f32, b.y0 as f32)));
                    n.bounding_box().is_some_and(|b| b.x0 as f32 >= panel.min.x && (b.x0 as f32) < panel.max.x && b.y0 as f32 >= panel.min.y && b.x1 as f32 > panel.max.x + 0.5 && !in_bar(&b))
                })
                .map(|n| format!("{:?} {:?} {:?}", n.accesskit_node().role(), n.accesskit_node().label().or(n.accesskit_node().value()), n.rect()))
                .collect()
            };
            let cut = past(&h);
            assert!(cut.is_empty(), "{w}×{hh} {density}: past the card edge:\n{}", cut.join("\n"));
            open(&mut h, "Zero Z on the axis: touch the bed (50 mm below the axis)");
            let cut = past(&h);
            assert!(cut.is_empty(), "{w}×{hh} {density}, step open: past the card edge:\n{}", cut.join("\n"));
        }
    }
}

// ---- Emphasis in the semibold face ----------------------------------------

fn flat(shapes: &[ClippedShape]) -> Vec<Shape> {
    fn walk(s: &Shape, out: &mut Vec<Shape>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            s => out.push(s.clone()),
        }
    }
    let mut out = vec![];
    for c in shapes {
        walk(&c.shape, &mut out);
    }
    out
}

/// (font family, size) of every section of every text shape that reads `text`.
fn texts(shapes: &[ClippedShape], text: &str) -> Vec<(egui::FontFamily, f32)> {
    flat(shapes)
        .into_iter()
        .filter_map(|s| match s {
            Shape::Text(t) if t.galley.text() == text => Some(t.galley.job.sections.iter().map(|sec| (sec.format.font_id.family.clone(), sec.format.font_id.size)).collect::<Vec<_>>()),
            _ => None,
        })
        .flatten()
        .collect()
}

fn assert_semibold(h: &H, text: &str) {
    let got = texts(&h.output().shapes, text);
    assert!(!got.is_empty(), "`{text}` is not painted");
    assert!(got.iter().all(|(f, _)| *f == ty::semibold()), "`{text}` is in {got:?}, not the semibold face");
}

/// R7-S3: `.strong()` only changes the colour; an emphasised line uses the
/// semibold face.
#[test]
fn emphasised_lines_use_semibold() {
    let mut h = squaring();
    set_slot(&mut h, "canned:squaring_calc", json!({ "skew_degrees": 0.1, "y_gantry_offset_mm_over_height": 0.17, "square": true, "advice": "Within 0.5 mm." }));
    click(&mut h, "Check squareness");
    assert_semibold(&h, "Off by 0.100° (0.17 mm over the height)");
    assert_semibold(&h, "Mark point 1 now.");

    let mut h = tuning_moved();
    set_slot(&mut h, "canned:calibrate_steps", json!({ "current": 800.0, "new": 808.0, "applied": false }));
    click(&mut h, "Work it out");
    assert_semibold(&h, "Steps per mm: now 800.0, should be 808.0");

    let mut h = rotary_zero();
    assert_semibold(&h, "Rotary mode is off");
    open(&mut h, "Probe rotary Z");
    assert_semibold(&h, "Before probing");
}
