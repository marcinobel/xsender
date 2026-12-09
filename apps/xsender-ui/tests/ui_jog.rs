//! Window tests: jog pad, presets, step sizes, hold-to-jog, keyboard jogging.

mod common;
use common::*;
use egui::{Event, Key, Modifiers, PointerButton};
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use std::time::Duration;
use xsender_core::state::{AlarmInfo, ConnState, JobState, MachineState};
use xsender_ui::app::Tab;

type H = egui_kittest::Harness<'static, xsender_ui::app::App>;

fn h() -> H {
    let mut m = machine("Idle");
    m.status.mpos = [-150.0, -150.0, -20.0];
    harness(Tab::Control, status(&m))
}

/// A hold delay no test run can reach, so a press stays a press.
const NEVER_MS: u64 = 3_600_000;

/// Sets the hold-to-jog delay. The window reads it every frame, so a test
/// holds with `NEVER_MS` (no real-time race) and then sets 0 to let the
/// held press turn continuous on the next frame.
fn hold_delay(h: &mut H, ms: u64) {
    patch_config(h, json!({ "jog_hold_ms": ms }));
}

/// Presses the primary button on `pos` (and keeps it down).
fn press_at(h: &mut H, pos: egui::Pos2) {
    h.event(Event::PointerMoved(pos));
    h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

/// Holds the primary button on `pos` past the hold delay: no continuous
/// jog while the delay runs, then one once it is over.
fn hold_until_continuous(h: &mut H, pos: egui::Pos2) {
    hold_delay(h, NEVER_MS);
    press_at(h, pos);
    h.run_steps(3);
    assert!(calls(h, "jog_continuous").is_empty(), "no continuous jog before the hold delay");
    hold_delay(h, 0);
    h.run_steps(2);
}

#[test]
fn pad_buttons_step_in_every_direction() {
    let mut h = h();
    // Default preset "normal": 5 mm XY, 2 mm Z, 3000 mm/min.
    for (label, want) in [
        ("Jog X plus", json!({ "x": 5.0 })),
        ("Jog Y minus", json!({ "y": -5.0 })),
        ("Jog X plus, Y plus", json!({ "x": 5.0, "y": 5.0 })),
        ("Jog X minus, Y minus", json!({ "x": -5.0, "y": -5.0 })),
        ("Jog Z plus", json!({ "z": 2.0 })),
        ("Jog Z minus", json!({ "z": -2.0 })),
    ] {
        h.get_by_label(label).click();
        h.run_steps(2);
        let mut j = last(&h, "jog");
        assert_eq!(j["feed"], json!(3000.0), "{label}");
        j.as_object_mut().unwrap().retain(|k, _| k != "feed" && k != "wait");
        assert_eq!(j, want, "{label}");
    }
    // Stop jog is only live while something jogs.
    assert!(h.get_by_label("Stop jog").accesskit_node().is_disabled(), "nothing to stop when idle");
    let mut m = machine("Jog");
    m.status.mpos = [-150.0, -150.0, -20.0];
    set_status(&mut h, status(&m));
    h.get_by_label("Stop jog").click();
    h.run_steps(2);
    last(&h, "jog_stop");
}

#[test]
fn presets_and_step_inputs_change_the_jog() {
    let mut h = h();
    // "Rapid" is also the rapid-override row label; the preset is the button.
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Rapid").click();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "jog": { "active": "rapid" } } }));
    h.get_by_label("Jog X plus").click();
    h.run_steps(2);
    assert_eq!(last(&h, "jog")["x"], json!(20.0));
    assert_eq!(last(&h, "jog")["feed"], json!(5000.0));
    h.get_by_label("Precise").click();
    h.run_steps(2);
    assert_eq!(h.state().jog_steps(), (0.5, 0.1, 500.0));
    // The step ladders set XY and Z on their own; the preset then reads Custom.
    assert!(h.query_by_label("Jog preset changed by hand").is_none());
    h.get_by_label("XY step 10 mm").click();
    h.run_steps(2);
    assert_eq!(h.state().jog_steps().0, 10.0);
    assert!(h.get_by_label("XY step 10 mm").accesskit_node().toggled() == Some(egui::accesskit::Toggled::True), "the chip shows it is on");
    h.get_by_label("Z step 0.01 mm").click();
    h.run_steps(2);
    assert!((h.state().jog_steps().1 - 0.01).abs() < 1e-9);
    h.get_by_label("Jog preset changed by hand");
    h.get_by_label("Jog X plus").click();
    h.run_steps(2);
    assert_eq!(last(&h, "jog")["x"], json!(10.0));
}

#[test]
fn step_and_feed_fields_do_not_change_on_drag() {
    let mut h = h();
    let before = h.state().jog_steps();
    let r = h.get_by_label("Custom XY step").rect();
    let (from, to) = (r.center(), r.center() + egui::vec2(120.0, 0.0));
    h.event(Event::PointerMoved(from));
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(1);
    h.event(Event::PointerMoved(to));
    h.run_steps(1);
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert_eq!(h.state().jog_steps(), before, "a drag over the step field is not a new step");
}

#[test]
fn holding_a_button_jogs_until_release() {
    let mut h = h();
    let pos = h.get_by_label("Jog X plus").rect().center();
    hold_until_continuous(&mut h, pos);
    assert_eq!(calls(&h, "jog_continuous"), vec![json!({ "x": 1.0, "feed": 3000.0 })]);
    // The keepalive goes every 200 ms of real time while held (a sleep can
    // only run long, so this cannot race).
    std::thread::sleep(Duration::from_millis(250));
    h.run_steps(2);
    assert!(!calls(&h, "jog_keepalive").is_empty(), "keepalive while held");
    h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    last(&h, "jog_stop");
    assert!(calls(&h, "jog").is_empty(), "a hold is not also a step");
}

#[test]
fn keyboard_tap_steps_and_hold_jogs_continuously() {
    let mut h = h();
    chord(&mut h, Modifiers::SHIFT, Key::ArrowRight);
    assert_eq!(last(&h, "jog")["x"], json!(5.0));
    chord(&mut h, Modifiers::SHIFT, Key::PageDown);
    assert_eq!(last(&h, "jog")["z"], json!(-2.0));
    clear(&h);
    hold_delay(&mut h, NEVER_MS);
    h.key_down_modifiers(Modifiers::SHIFT, Key::ArrowUp);
    h.run_steps(3);
    assert!(calls(&h, "jog_continuous").is_empty(), "no continuous jog before the hold delay");
    hold_delay(&mut h, 0);
    assert_eq!(calls(&h, "jog_continuous"), vec![json!({ "y": 1.0, "feed": 3000.0 })]);
    h.key_up_modifiers(Modifiers::SHIFT, Key::ArrowUp);
    h.run_steps(2);
    last(&h, "jog_stop");
    assert!(calls(&h, "jog").is_empty());
}

#[test]
fn keyboard_diagonals_and_presets_are_bindable() {
    let mut h = h();
    patch_config(&mut h, json!({ "shortcuts": { "jog_xp_ym": "Shift+3", "jog_stop": "Shift+0" } }));
    chord(&mut h, Modifiers::SHIFT, Key::Num3);
    let j = last(&h, "jog");
    assert_eq!((j["x"].clone(), j["y"].clone()), (json!(5.0), json!(-5.0)));
    chord(&mut h, Modifiers::SHIFT, Key::Num0);
    last(&h, "jog_stop");
    // Shift+V/C/X pick a preset, Shift+Z cycles.
    chord(&mut h, Modifiers::SHIFT, Key::V);
    assert_eq!(h.state().jog_steps().0, 20.0);
    chord(&mut h, Modifiers::SHIFT, Key::X);
    assert_eq!(h.state().jog_steps().0, 0.5);
    chord(&mut h, Modifiers::SHIFT, Key::Z);
    assert_eq!(h.state().jog_steps().0, 20.0, "precise → rapid");
}

#[test]
fn inch_mode_converts_jog_steps() {
    let mut h = h();
    patch_config(&mut h, json!({ "units": "inch" }));
    // The XY step reads in inches but is sent in mm.
    h.get_by_label("Jog X plus").click();
    h.run_steps(2);
    assert_eq!(last(&h, "jog")["x"], json!(5.0));
    h.get_by_role_and_label(egui::accesskit::Role::Button, "in");
}

#[test]
fn continuous_jog_stops_when_the_pointer_leaves_the_key() {
    let mut h = h();
    let key = h.get_by_label("Jog X plus").rect();
    hold_until_continuous(&mut h, key.center());
    assert_eq!(calls(&h, "jog_continuous"), vec![json!({ "x": 1.0, "feed": 3000.0 })]);
    // The pill names the jog while it runs.
    h.get_by_label("Jogging X+");
    // Still pressed, but off the key: the jog stops and nothing steps.
    h.event(Event::PointerMoved(key.center() + egui::vec2(0.0, key.height() * 3.0)));
    h.run_steps(2);
    last(&h, "jog_stop");
    assert!(calls(&h, "jog").is_empty());
    assert!(h.query_by_label("Jogging X+").is_none());
}

#[test]
fn a_short_press_that_leaves_the_key_is_not_a_step() {
    let mut h = h();
    // However slow the test machine, the press stays shorter than the delay.
    hold_delay(&mut h, NEVER_MS);
    let key = h.get_by_label("Jog Y plus").rect();
    h.event(Event::PointerMoved(key.center()));
    h.event(Event::PointerButton { pos: key.center(), button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(1);
    let away = key.center() + egui::vec2(0.0, key.height() * 3.0);
    h.event(Event::PointerMoved(away));
    h.event(Event::PointerButton { pos: away, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert!(calls(&h, "jog").is_empty() && calls(&h, "jog_continuous").is_empty(), "{:?}", recorded(&h));
}

#[test]
fn losing_window_focus_stops_a_continuous_jog() {
    let mut h = h();
    let pos = h.get_by_label("Jog Z plus").rect().center();
    hold_until_continuous(&mut h, pos);
    assert_eq!(calls(&h, "jog_continuous"), vec![json!({ "z": 1.0, "feed": 3000.0 })]);
    // What the window backend sends when another app takes focus.
    h.input_mut().focused = false;
    h.event(Event::WindowFocused(false));
    h.run_steps(2);
    last(&h, "jog_stop");
}

#[test]
fn touch_preset_sets_a_longer_hold_delay() {
    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    settings_page(&mut h, "Jogging");
    h.run_steps(2);
    h.get_by_label("Touch preset").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "jog_hold_ms": 600 } }));
}

/// The node named `label` that sits left of `control` on its row (the
/// closest by centre line).
fn row_label_of(h: &egui_kittest::Harness<'static, xsender_ui::app::App>, label: &str, control: egui::Rect) -> egui::Rect {
    h.query_all_by_label(label)
        .map(|n| n.rect())
        .filter(|r| r.max.x <= control.min.x && control.min.x - r.max.x < 120.0)
        .min_by(|a, b| (a.center().y - control.center().y).abs().total_cmp(&(b.center().y - control.center().y).abs()))
        .unwrap_or_else(|| panic!("no `{label}` left of {control:?}"))
}

#[test]
fn jog_row_labels_sit_level_with_their_controls() {
    let h = h();
    for (label, control) in [("XY", "XY step 0.01 mm"), ("Z", "Z step 0.01 mm"), ("Custom", "Custom XY step"), ("Feed", "Jog feed")] {
        let c = h.get_by_label(control).rect();
        let l = row_label_of(&h, label, c);
        assert!((l.center().y - c.center().y).abs() <= 1.0, "{label} {l:?} is not level with {control} {c:?}");
    }
}

#[test]
fn jog_feed_shows_whole_or_tenth_units() {
    let mut h = h();
    // mm: whole mm/min.
    let v = h.get_by_label("Jog feed").accesskit_node().numeric_value();
    assert_eq!(v, Some(3000.0));
    // inch: 3000 mm/min is 118.1 in/min, not 118.11023622047244.
    patch_config(&mut h, json!({ "units": "inch" }));
    let v = h.get_by_label("Jog feed").accesskit_node().numeric_value();
    assert_eq!(v, Some(118.1));
}

#[test]
fn a_mouse_tap_on_a_jog_key_sends_one_step() {
    // A real tap: the press and the release in separate frames, as a mouse
    // or touch screen gives them (the accessibility click has no press).
    let mut h = h();
    hold_delay(&mut h, NEVER_MS);
    let pos = h.get_by_label("Jog X plus").rect().center();
    h.event(Event::PointerMoved(pos));
    h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(1);
    h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(3);
    assert_eq!(calls(&h, "jog").len(), 1, "one tap, one step (H5)");
    assert_eq!(last(&h, "jog")["x"], json!(5.0));
    // A press and release in one frame (a fast tap at a low frame rate) is
    // still one step.
    clear(&h);
    h.get_by_label("Jog X plus").click();
    h.run_steps(3);
    assert_eq!(calls(&h, "jog").len(), 1);
}

/// Every default key that jogs, goes to zero, homes or sets zero, and the
/// call it makes on a free machine.
fn motion_keys() -> Vec<(Modifiers, Key, &'static str)> {
    let (shift, ctrl) = (Modifiers::SHIFT, Modifiers::CTRL);
    let mut keys: Vec<(Modifiers, Key, &'static str)> = [Key::ArrowRight, Key::ArrowLeft, Key::ArrowUp, Key::ArrowDown, Key::PageUp, Key::PageDown].into_iter().map(|k| (shift, k, "jog")).collect();
    keys.extend([(ctrl, Key::Num6, "jog"), (ctrl, Key::Num4, "jog"), (ctrl | Modifiers::ALT, Key::H, "home")]);
    keys.extend([Key::A, Key::S, Key::D, Key::F].into_iter().map(|k| (shift, k, "goto_zero")));
    // Go to A0 is a console line.
    keys.push((shift, Key::T, "console_send"));
    keys.extend([Key::Q, Key::W, Key::E, Key::Y].into_iter().map(|k| (shift, k, "zero")));
    keys
}

/// The jog pad (with A), and the go-to, corner, Park, home and zero buttons.
const MOTION_BUTTONS: [&str; 26] = [
    "Jog X plus", "Jog X minus", "Jog Y plus", "Jog Y minus", "Jog X plus, Y plus", "Jog X minus, Y plus", "Jog X plus, Y minus", "Jog X minus, Y minus",
    "Jog Z plus", "Jog Z minus", "Jog A plus", "Jog A minus",
    "Go to X0", "Go to XY0", "Go to…", "Park", "Back left", "Back right", "Front left", "Front right",
    "Home X", "Home all", "Set 0 X", "Set 0 Y", "Zero all", "Set 0 A",
];

const MOTION_OPS: [&str; 9] = ["jog", "jog_continuous", "home", "goto_zero", "goto", "goto_corner", "park", "zero", "console_send"];

/// A machine with an A axis in the controller state `state`.
fn with_a(state: &str) -> MachineState {
    let mut m = machine(state);
    m.status.a = Some(0.0);
    m.status.mpos = [-150.0, -150.0, -20.0];
    m
}

#[test]
fn every_motion_key_and_button_works_on_a_free_machine() {
    // The positive control for the lock test below: the same keys and
    // buttons do move an idle machine.
    let mut h = harness(Tab::Control, status(&with_a("Idle")));
    for (mods, key, op) in motion_keys() {
        clear(&h);
        chord(&mut h, mods, key);
        assert_eq!(calls(&h, op).len(), 1, "{mods:?}+{key:?} makes one {op} call: {:?}", recorded(&h));
    }
    for b in MOTION_BUTTONS {
        assert!(!h.get_by_label(b).accesskit_node().is_disabled(), "{b} is on when the machine is free");
    }
}

/// Busy machines: (name, machine). Every one locks all motion – except
/// homing in Alarm, which is how an alarm is cleared (checked in the test).
fn busy_machines() -> Vec<(&'static str, MachineState)> {
    let mut running = with_a("Run");
    running.job.state = JobState::Running;
    running.job.total_lines = 10;
    running.job.current_line = 3;
    let mut off = with_a("Idle");
    off.connection.state = ConnState::Disconnected;
    // An alarm with no code on a machine without homing ($22=0): Home all
    // is no way out there, so it stays off like every other motion.
    let mut no_homing = with_a("Alarm");
    no_homing.settings.insert(22, "0".into());
    vec![("a running job", running), ("Alarm", with_a("Alarm")), ("Alarm, homing off", no_homing), ("Door", with_a("Door")), ("Hold", with_a("Hold:0")), ("disconnected", off)]
}

#[test]
fn home_all_is_the_way_out_of_an_alarm_homing_clears() {
    // Home all follows the same rule as the top bar's Home and the alarm
    // banner (`gate::can_home`, code L-4); every other motion stays off.
    let mut m = with_a("Alarm");
    m.alarm = Some(AlarmInfo { code: 11, title: "Homing required".into(), help: String::new() });
    let mut h = harness(Tab::Control, status(&m));
    h.run_steps(2);
    for b in MOTION_BUTTONS.iter().filter(|b| **b != "Home all") {
        if let Some(n) = h.query_by_label(b) {
            assert!(n.accesskit_node().is_disabled(), "alarm 11: {b} is off");
        }
    }
    // The reason line names only what is off.
    h.get_by_label_contains("Home X, Y, Z are off");
    assert!(h.query_by_label_contains("Home, jogging").is_none(), "the line does not say Home all is off");
    h.get_by_label("Home all").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "home"), vec![json!({})], "Home all homes every axis");
}

#[test]
fn jog_pad_hold_to_jog_and_motion_keys_are_locked_while_the_machine_is_busy() {
    for (name, m) in busy_machines() {
        let mut h = harness(Tab::Control, status(&m));
        // Buttons: shown off, and a click does nothing. Home all in Alarm
        // follows the home key and the top bar's Home (code L-4, see
        // `home_all_is_the_way_out_of_an_alarm_homing_clears`).
        for b in MOTION_BUTTONS {
            // Only while Home is really the way out (`gate::can_home`, the
            // test's own oracle): an alarm with no code and homing off
            // ($22) keeps Home all off as well (code L5).
            if name == "Alarm" && b == "Home all" && xsender_ui::app::gate::can_home(&m).allowed() {
                continue;
            }
            let Some(n) = h.query_by_label(b) else { continue };
            assert!(n.accesskit_node().is_disabled(), "{name}: {b} is off");
            n.click();
            h.run_steps(2);
        }
        // Hold to jog: no step and no continuous jog, however long.
        hold_delay(&mut h, 0);
        reveal(&mut h, "Jog X plus");
        let pos = h.get_by_label("Jog X plus").rect().center();
        press_at(&mut h, pos);
        h.run_steps(3);
        h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        h.run_steps(2);
        // A held jog key too.
        h.key_down_modifiers(Modifiers::SHIFT, Key::ArrowUp);
        h.run_steps(3);
        h.key_up_modifiers(Modifiers::SHIFT, Key::ArrowUp);
        h.run_steps(2);
        // Every motion key, and Zero all's key (it must not even ask).
        for (mods, key, _) in motion_keys() {
            // Homing is how an alarm is cleared: the home key stays on in
            // Alarm when no job is being sent (checked below).
            if name == "Alarm" && key == Key::H {
                continue;
            }
            chord(&mut h, mods, key);
        }
        chord(&mut h, Modifiers::SHIFT, Key::R);
        assert!(h.query_by_label("Set work zero for all axes here?").is_none(), "{name}: Zero all does not ask");
        for op in MOTION_OPS {
            assert!(calls(&h, op).is_empty(), "{name}: no {op}: {:?}", calls(&h, op));
        }
        if name == "Alarm" {
            chord(&mut h, Modifiers::CTRL | Modifiers::ALT, Key::H);
            assert_eq!(calls(&h, "home"), vec![json!({})], "Alarm: the home key homes");
        }
    }
}

#[test]
fn stop_jog_has_room_around_it() {
    // The direction keys stay live during a jog: missing Stop jog by a few
    // pixels must not start another one (UX-M8).
    let h = h();
    let stop = h.get_by_label("Stop jog").rect();
    for k in ["Jog X minus", "Jog X plus", "Jog Y plus", "Jog Y minus"] {
        let r = h.get_by_label(k).rect();
        let gap = (r.min.x - stop.max.x).max(stop.min.x - r.max.x).max(r.min.y - stop.max.y).max(stop.min.y - r.max.y);
        assert!(gap >= 12.0 - 0.5, "{k} is {gap} px from Stop jog");
    }
}
