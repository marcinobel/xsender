//! Window tests: position read-out, zeroing, go-to, homing, corners, offsets.

mod common;
use common::*;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use xsender_ui::app::Tab;

fn at(wpos: [f64; 3], mpos: [f64; 3]) -> xsender_core::MachineState {
    let mut m = machine("Idle");
    m.status.wpos = wpos;
    m.status.mpos = mpos;
    // As the controller reports it: work = machine − offset.
    m.status.wco = std::array::from_fn(|i| mpos[i] - wpos[i]);
    m.modal = Some("G0 G54 G17 G21 G90 G94 M5 M9 T0 F0 S0".into());
    m
}

#[test]
fn dro_shows_work_and_machine_position_with_chosen_decimals() {
    let mut h = harness(Tab::Control, status(&at([12.3456, -4.5, 3.0], [-150.0, -120.25, -40.0])));
    // In the DRO and in the status bar: UI plan B4, "Status bar shows WPos
    // (work position) next to MPos".
    assert_eq!(h.get_all_by_label_contains("12.346").count(), 2);
    assert_eq!(h.get_all_by_label_contains("-120.250").count(), 2);
    patch_config(&mut h, json!({ "dro_decimals": 1 }));
    // The DRO follows the choice; the status bar keeps three decimals for
    // MPos, and for WPos since UI plan B4 ("Status bar shows WPos").
    let card = rect_of(&h, "Machine panel");
    let in_card = |part: &str| h.query_all_by_label_contains(part).filter(|n| card.contains_rect(n.rect())).count();
    assert!(in_card("12.3") > 0);
    assert_eq!(in_card("12.346"), 0);
}

#[test]
fn positions_are_in_mm_only() {
    let mut h = harness(Tab::Control, status(&at([25.4, 50.8, 0.0], [-100.0, -100.0, -10.0])));
    // A settings file from before can still say inch.
    patch_config(&mut h, json!({ "units": "inch" }));
    h.get_by_label_contains("X work position 25.400 mm");
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Button, "in").is_none(), "no switch to inches");
}

#[test]
fn a_machine_that_reports_in_inches_shows_a_warning_with_the_way_out() {
    let mut m = at([1.0, 2.0, 0.0], [-4.0, -4.0, -1.0]);
    m.settings.insert(13, "1".into());
    let mut h = harness(Tab::Control, status(&m));
    h.get_by_label_contains("The machine reports in inches, so these positions are wrong");
    m.settings.insert(13, "0".into());
    set_status(&mut h, status(&m));
    assert!(h.query_by_label_contains("reports in inches").is_none());
}

#[test]
fn positions_not_known_in_mm_yet_say_so() {
    let mut m = at([1.0, 2.0, 0.0], [-4.0, -4.0, -1.0]);
    m.units_changed = true;
    let mut h = harness(Tab::Control, status(&m));
    h.get_by_label_contains("The positions are not known in mm yet");
    m.units_changed = false;
    set_status(&mut h, status(&m));
    assert!(h.query_by_label_contains("not known in mm").is_none());
}

#[test]
fn a_axis_row_and_jog_buttons_appear_with_a_fourth_axis() {
    let mut h = harness(Tab::Control, status(&at([0.0; 3], [0.0; 3])));
    assert!(h.query_by_label("Set 0 A").is_none());
    assert!(h.query_by_label("Jog A plus").is_none());
    let mut m = at([0.0; 3], [0.0; 3]);
    m.status.a = Some(90.0);
    set_status(&mut h, status(&m));
    h.get_by_label("Set 0 A").click();
    h.run_steps(2);
    assert_eq!(last(&h, "zero"), json!({ "axes": "A" }));
    h.get_by_label("Jog A plus").click();
    h.run_steps(2);
    let j = last(&h, "jog");
    // Normal preset: 10° per A step.
    assert_eq!(j["a"], json!(10.0), "{j}");
}

/// Double-clicks the control whose name contains `label`. The harness spreads
/// one click over several 0.25 s frames, so two clicks never fit egui's
/// 0.3 s double-click window; the window is widened for the test only.
fn double_click(h: &mut egui_kittest::Harness<'static, xsender_ui::app::App>, label: &str) {
    h.ctx.options_mut(|o| o.input_options.max_double_click_delay = 2.0);
    // Let any earlier click age out, or this would count as a triple-click.
    h.run_steps(10);
    h.get_by_label_contains(label).click();
    h.get_by_label_contains(label).click();
    h.run_steps(2);
    h.ctx.options_mut(|o| o.input_options.max_double_click_delay = 0.3);
}

/// Opens the DRO editor on the value that reads `shown` (a double-click) and
/// replaces the text with `typed`, then presses Enter.
fn type_into_dro(h: &mut egui_kittest::Harness<'static, xsender_ui::app::App>, shown: &str, typed: &str) {
    double_click(h, &format!("work position {shown}"));
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.get_all_by_value(shown).next().unwrap().type_text(typed);
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
}

#[test]
fn typed_value_sets_the_current_position() {
    let mut h = harness(Tab::Control, status(&at([12.3456, 0.0, 0.0], [-150.0, -100.0, -10.0])));
    // One click does not open the editor; a double-click does. (The status
    // bar shows 12.346 too: UI plan B4.)
    get_within(&h, "Machine panel", "X work position 12.346 mm. Activate to type a new value").click();
    h.run_steps(2);
    assert!(h.query_by_label("X work position").is_none());
    h.get_by_label("X work position 12.346 mm. Activate to type a new value");
    type_into_dro(&mut h, "12.346", "5");
    assert_eq!(last(&h, "set_position"), json!({ "x": 5.0 }));
}

#[test]
fn dro_editor_keeps_bad_input_and_takes_comma_decimals() {
    let mut h = harness(Tab::Control, status(&at([12.3456, 0.0, 0.0], [-150.0, -100.0, -10.0])));
    type_into_dro(&mut h, "12.346", "1O");
    assert!(calls(&h, "set_position").is_empty(), "not a number: nothing is set");
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "X work position");
    h.get_by_label("! Type a number for X, then press Enter");
    // Fix the text: a comma decimal is fine.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "X work position").type_text("1,5");
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(last(&h, "set_position"), json!({ "x": 1.5 }));
    assert!(h.query_by_label("X work position").is_none(), "the editor closes once set");
}

#[test]
fn dro_editor_set_button_commits_and_escape_cancels() {
    let mut h = harness(Tab::Control, status(&at([0.0, 7.0, 0.0], [-150.0, -100.0, -10.0])));
    double_click(&mut h, "Y work position 7.000");
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Y work position");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(h.query_by_label("Y work position").is_none(), "Escape cancels");
    assert!(calls(&h, "set_position").is_empty());
    // Keyboard activation opens it at once; Set Y commits.
    h.get_by_label_contains("Y work position 7.000").click_accesskit();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Y work position").type_text("2");
    h.run_steps(1);
    h.get_by_label("Set Y").click();
    h.run_steps(2);
    assert_eq!(last(&h, "set_position"), json!({ "y": 2.0 }));
}

#[test]
fn zero_asks_first_when_that_option_is_on() {
    let mut h = harness(Tab::Control, status(&at([1.0, 2.0, 3.0], [-1.0, -2.0, -3.0])));
    patch_config(&mut h, json!({ "confirm_zero": true }));
    h.get_by_label("Set 0 X").click();
    h.run_steps(2);
    assert!(calls(&h, "zero").is_empty(), "no zero before the person agrees");
    // A centred dialog, so it also works from the keyboard on any tab.
    h.get_by_label_contains("The current position becomes 0 for X.");
    h.get_by_label("Yes, set zero").click();
    h.run_steps(2);
    assert_eq!(last(&h, "zero"), json!({ "axes": "X" }));
    // Default (option off): one axis zeroes at once …
    patch_config(&mut h, json!({ "confirm_zero": false }));
    h.get_by_label("Set 0 Y").click();
    h.run_steps(2);
    assert_eq!(last(&h, "zero"), json!({ "axes": "Y" }));
    // … but Zero all always asks, and Cancel sends nothing.
    h.get_by_label("Zero all").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "zero").len(), 2);
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "zero").len(), 2);
    assert!(h.query_by_label("Yes, set zero").is_none());
}

#[test]
fn confirm_zero_covers_the_zero_keys_and_cancel_sends_nothing() {
    let mut h = harness(Tab::Control, status(&at([1.0, 2.0, 3.0], [-1.0, -2.0, -3.0])));
    patch_config(&mut h, json!({ "confirm_zero": true }));
    // The zero key asks like the button does …
    chord(&mut h, egui::Modifiers::SHIFT, egui::Key::Q);
    assert!(calls(&h, "zero").is_empty(), "no zero before the person agrees");
    h.get_by_label_contains("The current position becomes 0 for X.");
    // … Cancel closes the question and sends nothing …
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert!(calls(&h, "zero").is_empty());
    assert!(h.query_by_label("Yes, set zero").is_none());
    // … and Yes zeroes that one axis.
    chord(&mut h, egui::Modifiers::SHIFT, egui::Key::Q);
    h.get_by_label("Yes, set zero").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "zero"), vec![json!({ "axes": "X" })]);
}

#[test]
fn zero_undo_restores_y_and_z_too() {
    let m = at([-12.4, 3.0, 1.5], [-150.0, -100.0, -10.0]);
    for (i, button, axis, was) in [(1, "Set 0 Y", "y", 3.0), (2, "Set 0 Z", "z", 1.5)] {
        let mut h = harness(Tab::Control, status(&m));
        h.get_by_label(button).click();
        h.run_steps(2);
        assert_eq!(calls(&h, "zero"), vec![json!({ "axes": axis.to_uppercase() })]);
        // The daemon zeroes the axis: its offset becomes the machine position.
        let mut zeroed = m.clone();
        zeroed.status.wco[i] = m.status.mpos[i];
        zeroed.status.wpos[i] = 0.0;
        set_status(&mut h, status(&zeroed));
        h.get_by_label(&format!("{} zeroed (was {was:.3})", axis.to_uppercase()));
        h.get_by_label("Undo").click();
        h.run_steps(2);
        assert_eq!(calls(&h, "set_position"), vec![json!({ axis: was })], "{axis}: only that axis comes back");
    }
}

#[test]
fn goto_dialog_sends_absolute_and_relative_moves() {
    let mut h = harness(Tab::Control, status(&at([0.0; 3], [-100.0; 3])));
    // Plan 2026-12-16, B1: "One section order in every state" puts Go to
    // and Home under the jog pad and the overrides, below the fold here:
    // scroll to each control before the click, as a person would.
    reveal(&mut h, "Go to…");
    h.get_by_label("Go to…").click();
    h.run_steps(2);
    for (ax, v) in [("Go to X", "10"), ("Go to Y", "-2.5")] {
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, ax).focus();
        h.run_steps(1);
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, ax).type_text(v);
        h.run_steps(1);
    }
    reveal(&mut h, "Go");
    h.get_by_label("Go").click();
    h.run_steps(2);
    assert_eq!(last(&h, "goto"), json!({ "relative": false, "x": 10.0, "y": -2.5 }));
    h.get_by_label("→ X 10.000  Y -2.500  Z –");
    h.get_by_label("Work coordinates, mm, absolute");
    reveal(&mut h, "Relative to here");
    h.get_by_label("Relative to here").click();
    h.run_steps(2);
    h.get_by_label("Δ X 10.000  Y -2.500  Z –");
    h.get_by_label("Work coordinates, mm, relative to here");
    reveal(&mut h, "Go");
    h.get_by_label("Go").click();
    h.run_steps(2);
    assert_eq!(last(&h, "goto")["relative"], json!(true));
}

#[test]
fn goto_waits_for_valid_numbers_and_previews_the_target() {
    let mut h = harness(Tab::Control, status(&at([1.0, 2.0, 3.0], [-100.0; 3])));
    // Plan 2026-12-16, B1: "One section order in every state" puts Go to
    // and Home under the jog pad and the overrides, below the fold here:
    // scroll to each control before the click, as a person would.
    reveal(&mut h, "Go to…");
    h.get_by_label("Go to…").click();
    h.run_steps(2);
    assert!(h.get_by_label("Go").accesskit_node().is_disabled(), "nothing typed yet");
    for (ax, v) in [("Go to X", "5O"), ("Go to Y", "10")] {
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, ax).focus();
        h.run_steps(1);
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, ax).type_text(v);
        h.run_steps(1);
    }
    h.run_steps(1);
    assert!(h.get_by_label("Go").accesskit_node().is_disabled(), "X is not a number");
    h.get_by_label("! X is not a number");
    reveal(&mut h, "Go");
    h.get_by_label("Go").click();
    h.run_steps(2);
    assert!(calls(&h, "goto").is_empty());
    assert!(!h.state().viewport().preview_drawn, "no ghost target for a bad value");
    // Fixed (a comma decimal is fine): Go is on and the view shows the target.
    let x = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Go to X");
    x.focus();
    h.run_steps(1);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Go to X").type_text("5,5");
    h.run_steps(2);
    assert!(!h.get_by_label("Go").accesskit_node().is_disabled());
    assert!(h.state().viewport().preview_drawn, "the target shows in the view");
    // The tool is below the safe height: the ghost path lifts, moves in X
    // and Y, then goes down – the way the daemon moves, not a straight line.
    assert_eq!(h.state().viewport().preview_points, 4, "lift, X and Y, then Z");
    reveal(&mut h, "Go");
    h.get_by_label("Go").click();
    h.run_steps(2);
    assert_eq!(last(&h, "goto"), json!({ "relative": false, "x": 5.5, "y": 10.0 }));
}

#[test]
fn home_row_homes_single_axes_and_corners_rapid() {
    let mut h = harness(Tab::Control, status(&at([0.0; 3], [-100.0; 3])));
    // Plan 2026-12-16, B1: "One section order in every state" puts Go to
    // and Home under the jog pad and the overrides, below the fold here:
    // scroll to each control before the click, as a person would.
    reveal(&mut h, "Home Y");
    h.get_by_label("Home Y").click();
    h.run_steps(2);
    assert_eq!(last(&h, "home"), json!({ "axes": "Y" }));
    h.get_by_label("Home all").click();
    h.run_steps(2);
    assert_eq!(last(&h, "home"), json!({}));
    // The axis letter's context menu homes that axis too.
    reveal(&mut h, "X");
    let letter = h.get_by_label("X").rect();
    h.get_by_label("X").click_secondary();
    h.run_steps(2);
    // Two "Home X" now: the Home row and the menu next to the letter.
    let item = h.get_all_by_label("Home X").min_by(|a, b| (a.rect().top() - letter.bottom()).abs().total_cmp(&(b.rect().top() - letter.bottom()).abs())).unwrap();
    item.click();
    h.run_steps(2);
    assert_eq!(last(&h, "home"), json!({ "axes": "X" }));
    // Plan 2026-12-16, B2: "Park and the four corners move into the
    // 'Go to…' pop-over".
    reveal(&mut h, "Go to…");
    h.get_by_label("Go to…").click();
    h.run_steps(2);
    reveal(&mut h, "Back left");
    h.get_by_label("Back left").click();
    h.run_steps(2);
    assert_eq!(last(&h, "goto_corner"), json!({ "corner": "back_left" }));
    reveal(&mut h, "Park");
    h.get_by_label("Park").click();
    h.run_steps(2);
    last(&h, "park");
    reveal(&mut h, "Go to XY0");
    h.get_by_label("Go to XY0").click();
    h.run_steps(2);
    assert_eq!(last(&h, "goto_zero"), json!({ "axes": "XY" }));
}

#[test]
fn work_offset_menu_selects_g55() {
    let mut m = at([0.0; 3], [-100.0; 3]);
    m.offsets.insert("G55".into(), [12.0, 40.0, -5.0]);
    let mut h = harness(Tab::Control, status(&m));
    h.get_by_label("Work offset").click();
    h.run_steps(2);
    // Each option shows where its zero is, when it is known.
    h.get_by_label("G56");
    h.get_by_label("G55  X12.0 Y40.0 Z-5.0").click();
    h.run_steps(2);
    assert_eq!(last(&h, "wcs_select"), json!({ "wcs": 2 }));
}

#[test]
fn zero_and_typed_values_can_be_undone() {
    let mut h = harness(Tab::Control, status(&at([-12.4, 3.0, 1.5], [-150.0, -100.0, -10.0])));
    h.get_by_label("Set 0 X").click();
    h.run_steps(2);
    assert_eq!(last(&h, "zero"), json!({ "axes": "X" }));
    h.get_by_label("X zeroed (was −12.400)");
    h.get_by_label("Undo").click();
    h.run_steps(2);
    assert_eq!(last(&h, "set_position"), json!({ "x": -12.4 }));
    assert!(h.query_by_label("X zeroed (was −12.400)").is_none(), "the offer goes once used");

    // A typed Z value can be taken back the same way.
    type_into_dro(&mut h, "1.500", "4");
    assert_eq!(last(&h, "set_position"), json!({ "z": 4.0 }));
    h.get_by_label("Z changed (was 1.500)");
    // Undo puts the old offset back: Z read 1.5 at machine −10, so the
    // offset was −11.5 (the harness does not apply the change).
    clear(&h);
    h.get_by_label("Undo").click();
    h.run_steps(2);
    assert_eq!(last(&h, "set_position"), json!({ "z": 1.5 }));
}

#[test]
fn zero_undo_restores_the_old_offset_and_goes_when_the_machine_moves() {
    // X reads −12.4 at machine −150: offset −137.6.
    let m = at([-12.4, 3.0, 1.5], [-150.0, -100.0, -10.0]);
    let mut h = harness(Tab::Control, status(&m));
    h.get_by_label("Set 0 X").click();
    h.run_steps(2);
    // The daemon zeroes X: the offset becomes the machine position.
    let mut zeroed = m.clone();
    zeroed.status.wco[0] = -150.0;
    zeroed.status.wpos[0] = 0.0;
    set_status(&mut h, status(&zeroed));
    h.get_by_label("X zeroed (was −12.400)");
    // Still where it was: Undo restores the offset, so X reads −12.4 again.
    h.get_by_label("Undo").click();
    h.run_steps(2);
    assert_eq!(last(&h, "set_position"), json!({ "x": -12.4 }));

    // Zero again, then jog X+5: the offer goes. (The old Undo would have
    // called the new spot −12.4 and moved zero by 5 mm.)
    set_status(&mut h, status(&m));
    h.get_by_label("Set 0 X").click();
    h.run_steps(2);
    set_status(&mut h, status(&zeroed));
    h.get_by_label("X zeroed (was −12.400)");
    let mut moved = zeroed.clone();
    moved.status.mpos[0] = -145.0;
    moved.status.wpos[0] = 5.0;
    set_status(&mut h, status(&moved));
    assert!(h.query_by_label("X zeroed (was −12.400)").is_none(), "a move drops the undo");

    // Another work offset (G55) drops it too.
    set_status(&mut h, status(&m));
    h.get_by_label("Set 0 X").click();
    h.run_steps(2);
    h.get_by_label("X zeroed (was −12.400)");
    let mut g55 = m.clone();
    g55.modal = Some("G0 G55 G17 G21 G90 G94 M5 M9 T0 F0 S0".into());
    set_status(&mut h, status(&g55));
    assert!(h.query_by_label("X zeroed (was −12.400)").is_none(), "an offset switch drops the undo");

    // A job state change drops it, and a reconnect does.
    set_status(&mut h, status(&m));
    h.get_by_label("Set 0 Y").click();
    h.run_steps(2);
    h.get_by_label("Y zeroed (was 3.000)");
    let mut loaded = m.clone();
    loaded.job.state = xsender_core::state::JobState::Loaded;
    set_status(&mut h, status(&loaded));
    assert!(h.query_by_label("Y zeroed (was 3.000)").is_none(), "a job state change drops the undo");
    set_status(&mut h, status(&m));
    h.get_by_label("Set 0 Z").click();
    h.run_steps(2);
    let mut off = m.clone();
    off.connection.state = xsender_core::state::ConnState::Disconnected;
    set_status(&mut h, status(&off));
    set_status(&mut h, status(&m));
    assert!(h.query_by_label("Z zeroed (was 1.500)").is_none(), "a reconnect drops the undo");
}

#[test]
fn zero_undo_waits_while_zero_may_not_change() {
    // A zero on a free machine (a zero at a tool change has no Undo, see
    // `ui_toolchange::a_zero_at_a_tool_change_offers_no_undo`).
    let m = at([-12.4, 3.0, 1.5], [-150.0, -100.0, -10.0]);
    let mut h = harness(Tab::Control, status(&m));
    h.get_by_label("Set 0 Z").click();
    h.run_steps(2);
    h.get_by_label("Z zeroed (was 1.500)");
    // The controller holds: zero may not change, so Undo is off …
    let mut hold = m.clone();
    hold.status.state = "Hold:0".into();
    set_status(&mut h, status(&hold));
    let undo = h.get_by_role_and_label(egui::accesskit::Role::Button, "Undo");
    assert!(undo.accesskit_node().is_disabled(), "Undo waits while zero may not change");
    // … and a click there sends nothing.
    clear(&h);
    h.get_by_label("Undo").click();
    h.run_steps(2);
    assert!(calls(&h, "set_position").is_empty());
}

#[test]
fn zero_controls_wait_while_a_job_runs() {
    let mut m = at([5.0, 5.0, 5.0], [-100.0; 3]);
    m.status.state = "Run".into();
    m.job.state = xsender_core::state::JobState::Running;
    let mut h = harness(Tab::Control, status(&m));
    for b in ["Set 0 X", "Set 0 Y", "Set 0 Z", "Zero all"] {
        assert!(h.get_by_label(b).accesskit_node().is_disabled(), "{b} is disabled while a job runs");
    }
    // Plan 2026-12-16, B1: "a group that is off folds to one line" – Go to
    // and Home are off while a job runs, so their buttons are not offered;
    // B2: Park and the corners live in the Go to… pop-over.
    for b in ["Go to X0", "Go to XY0", "Go to…", "Park", "Back left", "Home X", "Home all"] {
        assert!(h.query_by_label(b).is_none(), "{b} is folded away while a job runs");
    }
    h.get_by_label_contains("Go to, Park and Home are off: a job is running");
    // The read-out cannot be clicked into edit mode.
    double_click(&mut h, "X work position 5.000 mm");
    assert_eq!(h.query_all_by_value("5.000").count(), 0, "no edit field opens");
    h.get_by_label("Jogging is off: wait until the machine stops moving");
}

#[test]
fn undo_and_typed_values_go_out_in_mm_at_once() {
    // The daemon checks that the controller works in mm (metric_only.rs).
    let m = at([-12.4, 3.0, 1.5], [-150.0, -100.0, -10.0]);
    let mut h = harness(Tab::Control, status(&m));
    h.get_by_label("Set 0 X").click();
    h.run_steps(2);
    clear(&h);
    h.get_by_label("Undo").click();
    h.run_steps(2);
    assert_eq!(recorded(&h).iter().filter(|(op, _)| op == "console_send" || op == "set_position").cloned().collect::<Vec<_>>(), [("set_position".to_string(), json!({ "x": -12.4 }))]);
    clear(&h);
    type_into_dro(&mut h, "1.500", "4");
    assert_eq!(last(&h, "set_position"), json!({ "z": 4.0 }));
    clear(&h);
    h.get_by_label("Undo").click();
    h.run_steps(2);
    assert_eq!(last(&h, "set_position"), json!({ "z": 1.5 }));
}

#[test]
fn only_z_changes_at_a_tool_change() {
    // At a tool change X and Y zero hold the job's position: only Z (the
    // new tool's length) may change (UX-H3).
    let mut m = at([-12.4, 3.0, 1.5], [-150.0, -100.0, -10.0]);
    m.job.state = xsender_core::state::JobState::Paused;
    m.job.total_lines = 20;
    m.job.pause_reason = Some(xsender_core::state::PauseReason::ToolChange { tool: 2, line: 9 });
    let mut st = status(&m);
    st["file"] = json!({ "name": "two-tools.nc", "revision": 7, "info": { "total_lines": 20 } });
    let mut h = harness(Tab::Control, st);
    // The tool is changed: Z may be set (see
    // `ui_toolchange::z_set_before_the_change_never_counts_for_the_new_tool`).
    {
        let mut s = h.state().be.shared.lock().unwrap();
        let t = json!({ "active": true, "tool": 2, "line": 9, "count": 1, "strategy": "pause", "steps": ["change"], "done": ["change"] });
        s.slots.insert("canned:toolchange_status".into(), t.clone());
        s.slots.insert("tc".into(), t);
    }
    h.run_steps(2);
    for b in ["Set 0 X", "Set 0 Y"] {
        assert!(h.get_by_label(b).accesskit_node().is_disabled(), "{b} is off at a tool change");
    }
    assert!(!h.get_by_label("Set 0 Z").accesskit_node().is_disabled());
    // Zero all becomes Zero Z.
    assert!(h.query_by_label("Zero all").is_none());
    h.get_by_label("Zero Z").click();
    h.run_steps(2);
    h.get_by_label("Set work zero for Z here?");
    h.get_by_label("Yes, set zero").click();
    h.run_steps(2);
    // Through the helper (the same G10 L20 P0 Z0), so the tool-change card
    // ticks its Set Z step (UX N-M2).
    assert_eq!(calls(&h, "toolchange_step"), vec![json!({ "step": "zero_here" })]);
    assert!(calls(&h, "zero").is_empty(), "not a plain zero");
    // Set 0 Z goes the same way.
    clear(&h);
    h.get_by_label("Set 0 Z").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "toolchange_step"), vec![json!({ "step": "zero_here" })]);
    // The X and Y keys are refused, with the reason.
    clear(&h);
    chord(&mut h, egui::Modifiers::SHIFT, egui::Key::Q);
    assert!(calls(&h, "zero").is_empty() && calls(&h, "toolchange_step").is_empty());
    h.get_by_label_contains("Only Z can change at a tool change");
    // A typed X value is refused too, and so is a typed Z: the helper
    // could not count it as Set Z for the new tool (code M2, UX L-1).
    double_click(&mut h, "work position -12.400");
    h.run_steps(2);
    assert!(h.query_all_by_value("-12.400").next().is_none(), "the X editor does not open");
    double_click(&mut h, "Z work position 1.500");
    h.run_steps(2);
    assert!(h.query_all_by_value("1.500").next().is_none(), "the Z editor does not open");
    assert!(calls(&h, "set_position").is_empty());
}

#[test]
fn park_waits_for_homing_like_the_corners() {
    // Park drives to machine coordinates: unhomed, it could hit the frame
    // (UX-M11).
    let mut m = machine("Idle");
    m.status.homed = false;
    let mut h = harness(Tab::Control, status(&m));
    // Plan 2026-12-16, B2: "Park and the four corners move into the
    // 'Go to…' pop-over"; B1 puts it below the fold.
    reveal(&mut h, "Go to…");
    h.get_by_label("Go to…").click();
    h.run_steps(2);
    assert!(h.get_by_label("Park").accesskit_node().is_disabled());
    h.get_by_label_contains("Park and corners are off");
}
