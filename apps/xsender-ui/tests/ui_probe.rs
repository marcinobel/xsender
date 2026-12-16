//! Window tests: probe tab, plate switcher, bits, settings, preview, confirm,
//! circuit test, probe shortcuts, firmware probe-pin setting.

mod common;
use common::*;
use egui::{Event, Key, Modifiers, PointerButton};
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use xsender_ui::app::Tab;

fn probe_tab() -> egui_kittest::Harness<'static, xsender_ui::app::App> {
    let mut h = harness(Tab::Probe, status(&machine("Idle")));
    let plan = json!({ "plate": "standard", "lines": ["G91 G21"], "path": [[0,0,0],[0,0,-15],[0,0,-13],[0,0,-16],[0,0,-14],[-15,0,-14],[-15,0,-21],[-7,0,-21]] });
    {
        let mut s = h.state().be.shared.lock().unwrap();
        s.slots.insert("canned:probe_plan".into(), plan.clone());
        s.slots.insert("probe_plan".into(), plan);
    }
    h.run_steps(2);
    h
}

/// Presses Test circuit with the plate touching the bit (a passed test).
fn test_circuit(h: &mut egui_kittest::Harness<'static, xsender_ui::app::App>) {
    h.state().be.shared.lock().unwrap().slots.insert("canned:probe_test".into(), json!({ "triggered": true, "pins": "P" }));
    h.get_by_label("Test circuit").click_accesskit();
    h.run_steps(2);
}

#[test]
fn routines_corners_and_bits_go_into_the_probe_call() {
    let mut h = probe_tab();
    h.get_by_label("XYZ").click();
    h.run_steps(2);
    // The plate diagram: four corners around the stock.
    assert!(h.get_by_label("Plate corner: front left").accesskit_node().toggled() == Some(egui::accesskit::Toggled::True));
    h.get_by_label("Plate corner: back right").click();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "probe": { "corner": "back_right" } } }));
    assert!(h.get_by_label("Plate corner: back right").accesskit_node().toggled() == Some(egui::accesskit::Toggled::True));
    h.get_by_label("1/2 in").click();
    h.run_steps(2);
    // The routine runs only after the checklist.
    h.get_by_label("Probe…").click_accesskit();
    h.run_steps(2);
    assert!(calls(&h, "probe").is_empty());
    h.get_by_label_contains("Place the plate on the back right corner of the stock.");
    test_circuit(&mut h);
    h.get_by_label("Start probing").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "probe"), json!({ "kind": "xyz", "corner": "back_right", "bit_diameter": 12.7 }));
    // The plan for the preview used the same choices.
    assert_eq!(last(&h, "probe_plan"), json!({ "kind": "xyz", "corner": "back_right", "bit_diameter": 12.7 }));
    // Cancel closes the checklist without probing.
    h.get_by_label("Probe…").click_accesskit();
    h.run_steps(2);
    h.get_by_label("Cancel").click_accesskit();
    h.run_steps(2);
    assert_eq!(calls(&h, "probe").len(), 1);
}

#[test]
fn plate_switcher_limits_routines_and_shows_plate_sizes() {
    let mut h = probe_tab();
    h.get_by_label("Z puck").click();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "probe": { "plate": "z_only" } } }));
    patch_config(&mut h, json!({ "probe": { "plate": "z_only" } }));
    h.get_by_label("Puck height");
    // XYZ is greyed out for a puck: clicking it keeps the Z routine.
    h.get_by_label("XYZ").click();
    h.run_steps(2);
    assert!(h.query_by_label("Plate corner").is_none());
    h.get_by_label("3D probe").click();
    h.run_steps(2);
    patch_config(&mut h, json!({ "probe": { "plate": "probe3d" } }));
    h.get_by_label("XY").click();
    h.run_steps(2);
    h.get_by_label("Tip diameter");
    h.get_by_label("Z offset");
    h.get_by_label("Touch plate").click();
    h.run_steps(2);
    patch_config(&mut h, json!({ "probe": { "plate": "standard" } }));
    h.get_by_label("Z thickness");
    h.get_by_label("XY wall");
}

#[test]
fn probe_settings_are_saved() {
    let mut h = probe_tab();
    h.get_by_label("Probe settings").click();
    h.run_steps(2);
    for (label, key) in [("Fast find feed", "fast_feed"), ("Final Z lift", "final_retract"), ("Move speed (0 = rapid)", "travel_feed")] {
        h.get_by_label(label);
        let _ = key;
    }
    // Plan D3 "fields shown per routine (no XY wall for Z)": the Z routine
    // hides the XY-only values, so the field is found by its name, not by
    // its place in the grid.
    h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Final Z lift").set_value_accesskit(9.0);
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "probe": { "final_retract": 9.0 } } }));
}

#[test]
fn preview_plays_once_then_rests_on_numbered_steps() {
    let mut h = probe_tab();
    h.get_by_label("Probe preview: 7 moves, side view (X, Z)");
    // Pick a routine so the preview starts again from its first move.
    h.get_by_label("XYZ").click();
    h.run_steps(1);
    let a = h.state().probe_preview_step();
    assert!(a >= 1, "playing");
    h.run_steps(2);
    let b = h.state().probe_preview_step();
    assert!(b > a, "the dot moves on: {a} then {b}");
    // One loop (7 moves × 0.35 s) later it stands still, with Play preview.
    h.run_steps(12);
    assert_eq!(h.state().probe_preview_step(), 0);
    h.get_by_label("Play preview").click();
    h.run_steps(2);
    assert!(h.state().probe_preview_step() >= 1, "plays again");
}

#[test]
fn reduce_motion_keeps_the_preview_still() {
    let mut h = probe_tab();
    xsender_ui::theme::set_reduce_motion(&h.ctx, true);
    h.get_by_label("XYZ").click();
    h.run_steps(3);
    assert_eq!(h.state().probe_preview_step(), 0);
    assert!(h.get_by_label("Play preview").accesskit_node().is_disabled());
}

#[test]
fn confirm_clears_the_circuit_test_and_the_result_card_can_undo() {
    // Z reads 12.5 at machine −20: offset −32.5.
    let mut m = machine("Idle");
    m.status.wpos = [0.0, 0.0, 12.5];
    m.status.mpos = [0.0, 0.0, -20.0];
    m.status.wco = [0.0, 0.0, -32.5];
    let mut h = harness(Tab::Probe, status(&m));
    // Plan D3 "Test circuit only inside 'Before probing'": the test is made
    // in the step; a step opened again still starts with a fresh test.
    h.state().be.shared.lock().unwrap().slots.insert("canned:probe_test".into(), json!({ "triggered": true, "pins": "P" }));
    h.get_by_label("Probe…").click_accesskit();
    h.run_steps(2);
    h.get_by_label("Test circuit").click_accesskit();
    h.run_steps(2);
    h.get_by_label("Circuit closed – the plate works");
    h.get_by_label("Cancel").click_accesskit();
    h.run_steps(2);
    h.get_by_label("Probe…").click_accesskit();
    h.run_steps(2);
    // A fresh test for each probe: the old result is gone, and Start warns.
    assert!(h.query_by_label("Circuit closed – the plate works").is_none());
    h.get_by_label("! Circuit not tested yet – press Test circuit and touch the plate to the bit first.");
    h.get_by_label("Test circuit").click_accesskit();
    h.run_steps(2);
    h.get_by_label("Circuit closed – the plate works");
    h.state().be.shared.lock().unwrap().slots.insert("canned:probe".into(), json!({ "ok": true }));
    h.get_by_label("Start probing").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "probe"), json!({ "kind": "z" }));
    // The probe touched at machine −30 (the new zero) and lifted 3 mm.
    let mut after = m.clone();
    after.status.mpos = [0.0, 0.0, -27.0];
    after.status.wco = [0.0, 0.0, -30.0];
    after.status.wpos = [0.0, 0.0, 3.0];
    after.status.seq = 5;
    set_status(&mut h, status(&after));
    h.get_by_label("Zero set: Z 3.000");
    h.get_by_label("Undo the probe zero").click();
    h.run_steps(2);
    // The old offset back: here (−27) reads −27 − (−32.5) = 5.5. The old
    // reading (12.5) would put zero 7 mm off – the probe travel.
    assert_eq!(last(&h, "set_position"), json!({ "z": 5.5 }));
    assert!(h.query_by_label("Zero set: Z 3.000").is_none());
}

#[test]
fn probe_undo_goes_once_the_machine_moves_and_the_key_start_has_an_undo() {
    let mut m = machine("Idle");
    m.status.wpos = [0.0, 0.0, 12.5];
    m.status.mpos = [0.0, 0.0, -20.0];
    m.status.wco = [0.0, 0.0, -32.5];
    m.status.seq = 1;
    let mut h = harness(Tab::Probe, status(&m));
    h.state().be.shared.lock().unwrap().slots.insert("canned:probe".into(), json!({ "ok": true }));
    // Started from the keyboard (L6): the same start as the button, so the
    // result card and its Undo belong to this probe.
    patch_config(&mut h, json!({ "shortcuts": { "probe_start": "Ctrl+P", "probe_confirm": "Ctrl+Enter" } }));
    chord(&mut h, Modifiers::CTRL, Key::P);
    test_circuit(&mut h);
    chord(&mut h, Modifiers::CTRL, Key::Enter);
    assert_eq!(last(&h, "probe"), json!({ "kind": "z" }));
    let mut after = m.clone();
    after.status.mpos = [0.0, 0.0, -27.0];
    after.status.wco = [0.0, 0.0, -30.0];
    after.status.wpos = [0.0, 0.0, 3.0];
    after.status.seq = 6;
    set_status(&mut h, status(&after));
    h.get_by_label("Zero set: Z 3.000");
    assert!(!h.get_by_label("Undo the probe zero").accesskit_node().is_disabled());
    // A jog after the probe: Undo is gone (the card stays, Undo is off).
    let mut moved = after.clone();
    moved.status.mpos = [0.0, 0.0, -22.0];
    moved.status.wpos = [0.0, 0.0, 8.0];
    moved.status.seq = 9;
    set_status(&mut h, status(&moved));
    assert!(h.get_by_label("Undo the probe zero").accesskit_node().is_disabled(), "a move drops the probe undo");
    clear(&h);
    h.get_by_label("Undo the probe zero").click();
    h.run_steps(2);
    assert!(calls(&h, "set_position").is_empty());
}

#[test]
fn circuit_test_reports_and_pin_state_shows() {
    let mut h = probe_tab();
    h.get_by_label("Probe input: off");
    // Plan D3: Test circuit is inside the "Before probing" step.
    h.get_by_label("Probe…").click_accesskit();
    h.run_steps(2);
    h.state().be.shared.lock().unwrap().slots.insert("canned:probe_test".into(), json!({ "triggered": true, "pins": "P" }));
    h.get_by_label("Test circuit").click_accesskit();
    h.run_steps(2);
    h.get_by_label("Circuit closed – the plate works");
    let mut m = machine("Idle");
    m.status.pins = "P".into();
    set_status(&mut h, status(&m));
    h.get_by_label("Probe input: on");
}

#[test]
fn probe_shortcuts_open_and_start() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    patch_config(&mut h, json!({ "shortcuts": { "probe_start": "Ctrl+P", "probe_confirm": "Ctrl+Enter" } }));
    chord(&mut h, Modifiers::CTRL, Key::P);
    assert_eq!(h.state().tab(), Tab::Probe);
    // Untested, the start key refuses and says why (UX-M7).
    chord(&mut h, Modifiers::CTRL, Key::Enter);
    assert!(calls(&h, "probe").is_empty(), "no probe on an untested circuit");
    h.get_by_label_contains("Test the circuit first");
    test_circuit(&mut h);
    h.get_by_label("Start probing");
    chord(&mut h, Modifiers::CTRL, Key::Enter);
    assert_eq!(last(&h, "probe"), json!({ "kind": "z" }));
}

#[test]
fn an_untested_circuit_takes_a_second_step_to_start() {
    let mut h = probe_tab();
    h.get_by_label("Probe…").click_accesskit();
    h.run_steps(4);
    // No one-click start while the circuit is untested (UX-M7).
    assert!(h.query_by_label("Start probing").is_none());
    h.get_by_label("Start without testing…").click();
    h.run_steps(4);
    assert!(calls(&h, "probe").is_empty(), "the first step only asks");
    h.get_by_label_contains("Start without a tested circuit?");
    h.get_by_label("Yes, start probing").click();
    h.run_steps(4);
    assert_eq!(last(&h, "probe"), json!({ "kind": "z" }));
    // A failed test (no touch) is no pass: the two steps again.
    h.get_by_label("Probe…").click_accesskit();
    h.run_steps(4);
    h.state().be.shared.lock().unwrap().slots.insert("canned:probe_test".into(), json!({ "triggered": false, "pins": "" }));
    h.get_by_label("Test circuit").click_accesskit();
    h.run_steps(2);
    assert!(h.query_by_label("Start probing").is_none());
    h.get_by_label("Start without testing…");
}

#[test]
fn plate_sizes_are_typed_with_sane_ranges_and_a_changed_badge() {
    let mut h = probe_tab();
    // Dragging a plate size never changes it (UX-M6).
    let r = h.get_by_label("Z thickness").rect();
    let (from, to) = (r.center(), r.center() + egui::vec2(120.0, 0.0));
    h.event(Event::PointerMoved(from));
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(1);
    h.event(Event::PointerMoved(to));
    h.run_steps(1);
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert!(calls(&h, "config_set").is_empty(), "a drag saves nothing: {:?}", calls(&h, "config_set"));
    // A negative thickness is refused; the value stops at 0.
    h.get_by_label("Z thickness").click();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run_steps(1);
    h.get_by_label("Z thickness").type_text("-5");
    h.run_steps(1);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "probe": { "z_thickness": 0.0 } } }));
    patch_config(&mut h, json!({ "probe": { "z_thickness": 12.0 } }));
    h.get_by_label("changed");
    patch_config(&mut h, json!({ "probe": { "z_thickness": 15.0 } }));
    assert!(h.query_by_label("changed").is_none(), "the default needs no badge");
}

#[test]
fn probe_pin_invert_is_a_firmware_checkbox() {
    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    h.state().be.shared.lock().unwrap().slots.insert(
        "settings".into(),
        json!([{ "key": 6, "value": "0", "name": "Invert probe pin", "unit": "", "kind": "bool", "group": "Probing" },
               { "key": 130, "value": "300", "name": "X max travel", "unit": "mm", "kind": "decimal", "group": "Limits" }]),
    );
    settings_page(&mut h, "Firmware");
    h.get_by_label("Invert probe pin on or off").click_accesskit();
    h.run_steps(2);
    h.get_by_label("Apply all").click();
    h.run_steps(2);
    assert_eq!(last(&h, "settings_set_many"), json!({ "values": { "6": "1" } }));
}

#[test]
fn still_preview_numbers_never_overprint_each_other() {
    let mut h = probe_tab();
    xsender_ui::theme::set_reduce_motion(&h.ctx, true);
    h.get_by_label("XYZ").click();
    h.run_steps(3);
    let preview = rect_of(&h, "Probe preview: 7 moves, side view (X, Z)");
    let numbers = step_numbers(&h, preview);
    assert!(numbers.len() >= 3, "a few steps are numbered: {numbers:?}");
    for (i, (a, ra)) in numbers.iter().enumerate() {
        for (b, rb) in &numbers[i + 1..] {
            assert!(!ra.intersects(*rb), "step {a} {ra:?} overprints step {b} {rb:?}");
        }
    }
    // The steps left without a number are listed under the drawing.
    if numbers.len() < 7 {
        h.get_by_label_contains("Not numbered (same spot):");
    }
}

/// Step numbers painted inside `preview`, with their rects.
fn step_numbers(h: &egui_kittest::Harness<'static, xsender_ui::app::App>, preview: egui::Rect) -> Vec<(String, egui::Rect)> {
    fn walk(s: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match s {
            egui::epaint::Shape::Text(t) => out.push((t.galley.text().to_string(), t.visual_bounding_rect())),
            egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut texts = vec![];
    for c in &h.output().shapes {
        walk(&c.shape, &mut texts);
    }
    texts.into_iter().filter(|(t, r)| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()) && preview.contains_rect(*r)).collect()
}

#[test]
fn z_only_preview_spreads_its_moves_in_order() {
    let mut h = probe_tab();
    let plan = json!({ "plate": "standard", "lines": ["G91 G21"], "path": [[0,0,0],[0,0,-15],[0,0,-13],[0,0,-16],[0,0,-14],[0,0,-4]] });
    h.state().be.shared.lock().unwrap().slots.insert("probe_plan".into(), plan);
    xsender_ui::theme::set_reduce_motion(&h.ctx, true);
    h.run_steps(3);
    let preview = rect_of(&h, "Probe preview: 5 moves, Z moves, in order");
    let numbers = step_numbers(&h, preview);
    assert_eq!(numbers.len(), 5, "every move numbered: {numbers:?}");
    let mut xs: Vec<f32> = numbers.iter().map(|(_, r)| r.center().x).collect();
    xs.sort_by(f32::total_cmp);
    assert!(xs.windows(2).all(|w| w[1] - w[0] >= 18.0), "numbers spread left to right: {xs:?}");
    assert!(h.query_by_label_contains("Not numbered").is_none());
}

#[test]
fn probe_undo_goes_when_another_zero_follows() {
    // After the probe someone else sets zero (the CLI, an agent, a console
    // G10) without moving: Undo must not wipe that newer zero (M-2).
    let mut m = machine("Idle");
    m.status.wpos = [0.0, 0.0, 12.5];
    m.status.mpos = [0.0, 0.0, -20.0];
    m.status.wco = [0.0, 0.0, -32.5];
    m.status.seq = 1;
    let mut h = harness(Tab::Probe, status(&m));
    // Plan D3: no Test circuit before the "Before probing" step opens.
    h.state().be.shared.lock().unwrap().slots.insert("canned:probe".into(), json!({ "ok": true }));
    h.get_by_label("Probe…").click_accesskit();
    h.run_steps(2);
    test_circuit(&mut h);
    h.get_by_label("Start probing").click_accesskit();
    h.run_steps(2);
    let mut after = m.clone();
    after.status.mpos = [0.0, 0.0, -27.0];
    after.status.wco = [0.0, 0.0, -30.0];
    after.status.wpos = [0.0, 0.0, 3.0];
    after.status.seq = 5;
    set_status(&mut h, status(&after));
    h.get_by_label("Zero set: Z 3.000");
    assert!(!h.get_by_label("Undo the probe zero").accesskit_node().is_disabled());
    // Zero again from elsewhere, at the same spot.
    let mut rezeroed = after.clone();
    rezeroed.status.wco = [0.0, 0.0, -27.0];
    rezeroed.status.wpos = [0.0, 0.0, 0.0];
    rezeroed.status.seq = 7;
    set_status(&mut h, status(&rezeroed));
    assert!(h.get_by_label("Undo the probe zero").accesskit_node().is_disabled(), "a newer zero drops the probe undo");
    clear(&h);
    h.get_by_label("Undo the probe zero").click();
    h.run_steps(2);
    assert!(calls(&h, "set_position").is_empty());
}

/// The TTC450 Ultra never shows the probe input: an open test there means
/// nothing, and the window says so instead of blaming the plate.
#[test]
fn a_board_that_hides_the_probe_input_says_so_after_the_test() {
    let mut h = probe_tab();
    h.get_by_label("Probe…").click_accesskit();
    h.run_steps(4);
    let note = "This board does not show the probe input, so the test cannot see the plate. Its probe still works.";
    h.state().be.shared.lock().unwrap().slots.insert("canned:probe_test".into(), json!({ "triggered": false, "pins": "", "board_reports_probe": false, "note": note }));
    h.get_by_label("Test circuit").click_accesskit();
    h.run_steps(2);
    h.get_by_label_contains("does not show the probe input");
    assert!(h.query_by_label_contains("Circuit open").is_none(), "no blame on the plate");
}
