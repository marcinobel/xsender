//! Window tests for the wave-2 follow-ups of the program card, probing and
//! calibration (`docs/ui-plan-2026-12-16.md`, card S11): the fit-check
//! block's "Go to start" and "Move work zero", the fixed tool sensor's
//! start step, the probe keys, the agent Allow box while the position is
//! not trusted, the tool-change card in the narrow Shop floor layout and
//! the calibration helper's jog step.

mod common;
use common::*;
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;
use serde_json::{json, Value};
use xsender_core::state::{AlarmInfo, JobState, MachineState, PauseReason};
use xsender_ui::app::{App, Tab, APPROVAL_ARM};

type H = Harness<'static, App>;

const GCODE: &str = "G21 G90\nG0 X1 Y1\nG1 X10 F300\nG1 Y10\nM30";

/// The operations that move the machine, which the fit-check block must
/// not send without a click on its motion button.
const MOTION_OPS: [&str; 6] = ["goto", "goto_zero", "goto_corner", "park", "jog", "job_run"];

fn with_file(m: &MachineState) -> Value {
    let mut s = status(m);
    s["file"] = json!({
        "name": "part.nc", "path": "/tmp/part.nc", "revision": 7,
        "info": { "total_lines": 100, "estimated_seconds": 95.0, "tools": [1],
                  "bounds": { "min": [0.0, 0.0, -3.0], "max": [10.0, 10.0, 5.0] },
                  "invalid_lines": [], "unsupported": [] }
    });
    s
}

/// A fit check that the program passes the travel on X and on Y.
fn out_of_bounds_xy() -> Value {
    json!({ "ok": false, "blocking": [
        { "id": "out_of_bounds_x", "message": "X goes 12 mm past the right end" },
        { "id": "out_of_bounds_y", "message": "Y goes 4 mm past the back" },
    ], "warnings": [] })
}

fn out_of_bounds_x() -> Value {
    json!({ "ok": false, "blocking": [{ "id": "out_of_bounds_x", "message": "X goes 12 mm past the right end" }], "warnings": [] })
}

/// The window at `w`×`hh` on `tab` with `m` and a program loaded whose fit
/// check answered `dry`.
fn loaded_on(tab: Tab, m: &MachineState, dry: Value, w: f32, hh: f32) -> H {
    let mut h = harness_sized(tab, status(m), w, hh);
    {
        let mut s = h.state().be.shared.lock().unwrap();
        s.slots.insert("canned:file_text".into(), json!({ "text": GCODE, "revision": 7 }));
        s.slots.insert("canned:job_dry_run".into(), dry.clone());
        s.slots.insert("dry_run".into(), dry);
    }
    set_status(&mut h, with_file(m));
    h.run_steps(3);
    h
}

fn loaded(m: &MachineState, dry: Value) -> H {
    loaded_on(Tab::Control, m, dry, 1600.0, 1000.0)
}

/// Motion calls so far.
fn motion_calls(h: &H) -> Vec<(String, Value)> {
    recorded(h).into_iter().filter(|(op, _)| MOTION_OPS.contains(&op.as_str())).collect()
}

/// An alarm that may lose the position (1, hard limit), then Idle again:
/// the window's "position not trusted" mark is on (owner decision Q1).
fn distrust_position(h: &mut H, idle: Value) {
    let mut alarm = machine("Alarm");
    alarm.alarm = Some(AlarmInfo { code: 1, title: "Hard limit".into(), help: String::new() });
    set_status(h, status(&alarm));
    h.run_steps(2);
    set_status(h, idle);
    h.run_steps(3);
}

/// Fails with the control's name, not a query panic, when it is missing.
fn present(h: &H, label: &str) {
    assert!(h.query_by_label(label).is_some(), "no `{label}` in the window");
}

fn disabled(h: &H, label: &str) -> bool {
    present(h, label);
    h.get_by_label(label).accesskit_node().is_disabled()
}

// ---- C3b: the fit-check block ----------------------------------------------

#[test]
fn fit_problem_offers_go_to_start_first() {
    let mut h = loaded(&machine("Idle"), out_of_bounds_x());
    let go = get_within(&h, "Program panel", "Go to start");
    assert_eq!(go.accesskit_node().role(), Role::Button);
    let (go, zero, link) = (go.rect(), rect_of(&h, "Move work zero"), rect_of(&h, "Open Safety settings"));
    // Both fixes before the quiet link: on its row to the left, or above it.
    for (name, r) in [("Go to start", go), ("Move work zero", zero)] {
        assert!(r.max.y <= link.min.y + 0.5 || (r.max.x <= link.min.x && (r.center().y - link.center().y).abs() < 2.0), "{name} {r:?} comes before Open Safety settings {link:?}");
    }
    assert!(go.max.x <= zero.min.x || go.max.y <= zero.min.y + 0.5, "Go to start {go:?} comes first, before Move work zero {zero:?}");
    assert!(motion_calls(&h).is_empty(), "nothing moves before the click: {:?}", motion_calls(&h));
    h.get_by_label("Go to start").click();
    h.run_steps(2);
    assert_eq!(motion_calls(&h), vec![("goto_zero".to_string(), json!({ "axes": "XY" }))], "Go to start is the existing Go to XY0");
}

#[test]
fn go_to_start_shares_the_go_to_xy0_gate() {
    // The same gate as Control's Go to XY0 (`corner_gate`): a free machine,
    // homing, and a position the window trusts.
    let idle = machine("Idle");
    let mut not_homed = machine("Idle");
    not_homed.status.homed = false;
    for (name, m, distrust, on) in [("idle and homed", idle.clone(), false, true), ("not homed", not_homed, false, false), ("position not trusted", idle, true, false)] {
        let mut h = loaded(&m, out_of_bounds_x());
        if distrust {
            distrust_position(&mut h, with_file(&m));
        }
        reveal(&mut h, "Go to XY0");
        assert_eq!(!disabled(&h, "Go to XY0"), on, "{name}: Go to XY0");
        assert_eq!(!disabled(&h, "Go to start"), on, "{name}: Go to start follows Go to XY0");
        h.get_by_label("Go to start").click();
        h.run_steps(2);
        let want = if on { vec![("goto_zero".to_string(), json!({ "axes": "XY" }))] } else { vec![] };
        assert_eq!(motion_calls(&h), want, "{name}");
    }
}

#[test]
fn move_work_zero_reveals_set_zero() {
    // From another tab, and from a Control tab scrolled down to the coolant.
    for start in [Tab::Probe, Tab::Control] {
        let mut h = loaded_on(start, &machine("Idle"), out_of_bounds_x(), 1366.0, 768.0);
        if start == Tab::Control {
            reveal(&mut h, "Coolant off");
            let (card, set0) = (rect_of(&h, "Machine panel"), rect_of(&h, "Set 0 X"));
            assert!(!card.contains_rect(set0), "to begin with, Set 0 X {set0:?} is scrolled out of the card {card:?}");
        }
        present(&h, "Move work zero");
        reveal(&mut h, "Move work zero");
        assert!(h.query_by_label("Jog to the new start, then Set 0").is_none(), "{start:?}: the hint comes with the click");
        h.get_by_label("Move work zero").click();
        h.run_steps(6);
        assert_eq!(h.state().tab(), Tab::Control, "from {start:?}");
        let (card, set0) = (rect_of(&h, "Machine panel"), rect_of(&h, "Set 0 X"));
        assert!(card.contains_rect(set0), "from {start:?}: Set 0 X {set0:?} is in view in the card {card:?}");
        present(&h, "Jog to the new start, then Set 0");
        assert!(motion_calls(&h).is_empty(), "Move work zero only shows the way: {:?}", motion_calls(&h));
        assert!(calls(&h, "zero").is_empty(), "and sets no zero");
    }
}

#[test]
fn one_safety_settings_link_per_fit_list() {
    let h = loaded(&machine("Idle"), out_of_bounds_xy());
    for label in ["Open Safety settings", "Go to start", "Move work zero"] {
        assert_eq!(h.query_all_by_label(label).count(), 1, "one `{label}` for the whole list");
    }
    // Both messages still show, each once.
    for msg in ["· X goes 12 mm past the right end", "· Y goes 4 mm past the back"] {
        present(&h, msg);
    }
    let link = rect_of(&h, "Open Safety settings");
    for msg in ["· X goes 12 mm past the right end", "· Y goes 4 mm past the back"] {
        assert!(rect_of(&h, msg).max.y <= link.min.y + 0.5, "the link comes after the list ({msg})");
    }
}

// ---- A1b: the fixed tool sensor -----------------------------------------

/// The probe operations a start step may send.
const PROBE_OPS: [&str; 3] = ["probe", "toolchange_step", "tool_length_probe"];

fn probe_calls(h: &H) -> Vec<(String, Value)> {
    recorded(h).into_iter().filter(|(op, _)| PROBE_OPS.contains(&op.as_str())).collect()
}

fn pass_circuit_test(h: &mut H) {
    h.state().be.shared.lock().unwrap().slots.insert("canned:probe_test".into(), json!({ "triggered": true, "pins": "P" }));
    present(h, "Test circuit");
    h.get_by_label("Test circuit").click_accesskit();
    h.run_steps(2);
}

fn at_tool_change() -> MachineState {
    let mut m = machine("Idle");
    m.job.state = JobState::Paused;
    m.job.total_lines = 4;
    m.job.pause_reason = Some(PauseReason::ToolChange { tool: 2, line: 3 });
    m
}

/// A job waiting at a tool change with the helper's steps, at `w`×`hh`.
fn tool_change_sized(strategy: &str, steps: Value, (w, hh): (f32, f32)) -> H {
    let mut h = harness_sized(Tab::Control, status(&machine("Idle")), w, hh);
    h.state().be.shared.lock().unwrap().slots.insert("canned:file_text".into(), json!({ "text": "G21 G90\nM3 S12000\nT2 M6\nG0 X1\n", "revision": 7 }));
    let mut st = status(&at_tool_change());
    st["file"] = json!({ "name": "two-tools.nc", "revision": 7, "info": { "total_lines": 4 } });
    set_status(&mut h, st);
    {
        let mut s = h.state().be.shared.lock().unwrap();
        let t = json!({ "active": true, "tool": 2, "line": 3, "count": 1, "strategy": strategy, "steps": steps, "done": [] });
        s.slots.insert("canned:toolchange_status".into(), t.clone());
        s.slots.insert("tc".into(), t);
    }
    h.run_steps(4);
    h
}

const SENSOR_LINE: &str = "• Press the sensor by hand when you test the circuit.";
const CLIP_LINE: &str = "• Attach the clip to the bit.";

#[test]
fn fixed_sensor_step_uses_sensor_wording() {
    let mut h = tool_change_sized("fixed_sensor", json!(["probe_initial", "change", "probe_new"]), (1600.0, 1000.0));
    get_within(&h, "Tool change card", "Measure the old tool").click_accesskit();
    h.run_steps(3);
    assert!(probe_calls(&h).is_empty());
    present(&h, "Before probing");
    present(&h, SENSOR_LINE);
    assert!(h.query_by_label(CLIP_LINE).is_none(), "a wired sensor has no clip");
    present(&h, "! Circuit not tested yet – press Test circuit and press the sensor by hand first.");
    h.get_by_label("Start without testing…").click_accesskit();
    h.run_steps(3);
    present(&h, "Start without a tested circuit? If the sensor does not switch, the bit drives into it.");
    h.get_by_label("Cancel").click_accesskit();
    h.run_steps(3);
    get_within(&h, "Tool change card", "Measure the old tool").click_accesskit();
    h.run_steps(3);
    pass_circuit_test(&mut h);
    present(&h, "Circuit closed – the sensor works");
    h.get_by_label("Start probing").click_accesskit();
    h.run_steps(3);
    assert_eq!(probe_calls(&h), vec![("toolchange_step".to_string(), json!({ "step": "probe_initial" }))]);

    // A plate strategy keeps the plate's words.
    let mut h = tool_change_sized("flexible", json!(["probe_initial", "change", "probe_new"]), (1600.0, 1000.0));
    get_within(&h, "Tool change card", "Measure the old tool").click_accesskit();
    h.run_steps(3);
    present(&h, CLIP_LINE);
    assert!(h.query_by_label(SENSOR_LINE).is_none());
    present(&h, "! Circuit not tested yet – press Test circuit and touch the plate to the bit first.");
}

/// Settings › Tool change with the fixed tool sensor chosen.
fn sensor_settings() -> H {
    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    patch_config(&mut h, json!({ "toolchange": { "strategy": "fixed_sensor" } }));
    settings_page(&mut h, "Tool change");
    present(&h, "Measure tool length now");
    reveal(&mut h, "Measure tool length now");
    h
}

#[test]
fn measure_tool_length_now_asks_for_circuit_test_first() {
    let mut h = sensor_settings();
    h.get_by_label("Measure tool length now").click_accesskit();
    h.run_steps(3);
    assert!(probe_calls(&h).is_empty(), "the start step first: {:?}", probe_calls(&h));
    present(&h, "Before probing");
    present(&h, SENSOR_LINE);
    assert!(h.query_by_label("Start probing").is_none(), "no one-click start while the circuit is untested");
    // Untested: two deliberate steps.
    h.get_by_label("Start without testing…").click_accesskit();
    h.run_steps(3);
    assert!(probe_calls(&h).is_empty(), "the first step only asks");
    h.get_by_label("Yes, start probing").click_accesskit();
    h.run_steps(3);
    assert_eq!(probe_calls(&h), vec![("tool_length_probe".to_string(), json!({}))]);
    // Tested: one click, and a new test each time the step opens.
    clear(&h);
    reveal(&mut h, "Measure tool length now");
    h.get_by_label("Measure tool length now").click_accesskit();
    h.run_steps(3);
    assert!(h.query_by_label("Start probing").is_none(), "the last test does not count again");
    pass_circuit_test(&mut h);
    h.get_by_label("Start probing").click_accesskit();
    h.run_steps(3);
    assert_eq!(probe_calls(&h), vec![("tool_length_probe".to_string(), json!({}))]);
}

#[test]
fn measure_tool_length_now_start_follows_the_free_machine() {
    let mut h = sensor_settings();
    h.get_by_label("Measure tool length now").click_accesskit();
    h.run_steps(3);
    pass_circuit_test(&mut h);
    set_status(&mut h, status(&machine("Run")));
    h.run_steps(3);
    let start = h.get_by_label("Start probing");
    assert!(start.accesskit_node().is_disabled(), "Start waits for a free machine");
    start.click();
    h.run_steps(3);
    assert!(probe_calls(&h).is_empty(), "{:?}", probe_calls(&h));
}

// ---- A1c: the probe keys ------------------------------------------------

#[test]
fn probe_key_opens_the_tab_step() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    patch_config(&mut h, json!({ "shortcuts": { "probe_start": "Ctrl+P", "probe_confirm": "Ctrl+Enter" } }));
    // A passed test from before does not count for the step the key opens.
    h.state().be.shared.lock().unwrap().slots.insert("probe_test".into(), json!({ "triggered": true, "pins": "P" }));
    chord(&mut h, egui::Modifiers::CTRL, egui::Key::P);
    assert_eq!(h.state().tab(), Tab::Probe);
    assert_eq!(h.query_all_by_label("Before probing").count(), 1);
    present(&h, "! Circuit not tested yet – press Test circuit and touch the plate to the bit first.");
    assert!(h.query_by_label("Start probing").is_none(), "a fresh step, with no test");
    chord(&mut h, egui::Modifiers::CTRL, egui::Key::Enter);
    assert!(probe_calls(&h).is_empty(), "untested: the confirm key does not probe");
}

// ---- A6b: the Allow box while the position is not trusted ----------------

fn request(id: u64, op: &str, args: Value) -> Value {
    json!({ "id": id, "op": op, "summary": format!("{op} {args}"), "args": args, "age_s": 1.0, "state": "pending" })
}

/// The Allow box for `op` with `args`, after the arm delay, with the
/// position mark on or off. Returns whether Allow is on, and clicks it.
fn allow_for(op: &str, args: Value, distrust: bool) -> (bool, Vec<Value>) {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    if distrust {
        distrust_position(&mut h, status(&machine("Idle")));
    }
    let mut st = status(&machine("Idle"));
    st["approvals"] = json!([request(4, op, args)]);
    set_status(&mut h, st);
    h.run_steps(2);
    std::thread::sleep(APPROVAL_ARM + std::time::Duration::from_millis(80));
    h.run_steps(2);
    let on = !h.get_by_label("Allow").accesskit_node().is_disabled();
    h.get_by_label("Allow").click();
    h.run_steps(2);
    (on, calls(&h, "approve"))
}

/// The requests that move sideways or run the program.
fn sideways() -> Vec<(&'static str, Value)> {
    vec![
        ("job_run", json!({})),
        ("goto", json!({ "x": 10.0, "y": 0.0 })),
        ("goto", json!({ "y": 5.0, "z": 5.0 })),
        ("goto_zero", json!({ "axes": "XY" })),
        ("goto_zero", json!({ "axes": "x" })),
        ("goto_zero", json!({})),
        ("goto_corner", json!({ "corner": "back_left" })),
        ("park", json!({})),
    ]
}

#[test]
fn allow_off_for_run_while_position_not_trusted() {
    for (op, args) in sideways() {
        assert_eq!(allow_for(op, args.clone(), true), (false, vec![]), "{op} {args}: Allow is off while the position is not trusted");
        // The same request with a trusted position is allowed as before.
        assert_eq!(allow_for(op, args.clone(), false), (true, vec![json!({ "id": 4 })]), "{op} {args}: Allow on with a trusted position");
    }
}

#[test]
fn allow_on_for_z_moves_while_not_trusted() {
    // Only Z, a jog and homing: the ways to get clear and home.
    for (op, args) in [("goto", json!({ "z": 5.0 })), ("goto_zero", json!({ "axes": "Z" })), ("jog", json!({ "x": 10.0 })), ("home", json!({}))] {
        assert_eq!(allow_for(op, args.clone(), true), (true, vec![json!({ "id": 4 })]), "{op} {args}: Allow stays on");
    }
}

// ---- F9: the tool-change card in the narrow Shop floor layout -----------

/// A job waiting at a tool change in the stacked Shop floor layout at
/// 800×`hh`, with the "position not trusted" banner when `banner`.
fn narrow_shop_floor_tool_change(hh: f32, banner: bool) -> H {
    let mut h = harness_sized(Tab::Control, status(&machine("Idle")), 800.0, hh);
    patch_config(&mut h, json!({ "ui_density": "shop_floor" }));
    h.run_steps(4);
    if banner {
        distrust_position(&mut h, status(&machine("Idle")));
    }
    let mut st = status(&at_tool_change());
    st["file"] = json!({ "name": "two-tools.nc", "revision": 7, "info": { "total_lines": 4 } });
    set_status(&mut h, st);
    {
        let mut s = h.state().be.shared.lock().unwrap();
        let t = json!({ "active": true, "tool": 2, "line": 3, "count": 1, "steps": ["change"], "done": [] });
        s.slots.insert("canned:toolchange_status".into(), t.clone());
        s.slots.insert("tc".into(), t);
    }
    h.run_steps(6);
    h
}

#[test]
fn toolchange_card_narrow_shop_floor_draws() {
    // The stacked Shop floor layout leaves the card little height; while a
    // banner comes in (here the "position not trusted" one) the card asked
    // egui for a negative height, a panic in debug builds.
    let h = narrow_shop_floor_tool_change(1000.0, true);
    // The title shows in the card and in the program card's pause line.
    assert!(h.query_all_by_label("Tool change · T2 · line 3").count() >= 1, "no `Tool change · T2 · line 3` in the window");
    // With the banner the card is still drawn inside the window, with the
    // one thing to do now (it keeps a least height).
    assert!(h.query_by_label("Tool change card").is_some(), "with a banner the card is drawn");
    let card = rect_of(&h, "Tool change card");
    let window = h.ctx.content_rect();
    assert!(window.contains_rect(card), "with a banner the card {card:?} is inside the window {window:?}");
    let changed = get_within(&h, "Tool change card", "I changed the tool");
    assert!(card.contains_rect(changed.rect()), "with a banner I changed the tool {:?} is inside the card {card:?}", changed.rect());
    // Without a banner the card is drawn, inside the window, with the one
    // thing to do now.
    let h = narrow_shop_floor_tool_change(900.0, false);
    assert!(h.query_by_label("Tool change card").is_some(), "the card is drawn");
    let card = rect_of(&h, "Tool change card");
    let window = h.ctx.content_rect();
    assert!(window.contains_rect(card), "the card {card:?} is inside the window {window:?}");
    let changed = get_within(&h, "Tool change card", "I changed the tool");
    assert!(card.contains_rect(changed.rect()), "I changed the tool {:?} is inside the card {card:?}", changed.rect());
}

// ---- A2c: the calibration helper's jog step ------------------------------

#[test]
fn helper_jog_step_ignores_drag() {
    let mut m = machine("Idle");
    m.status.mpos = [-150.0, -150.0, -50.0];
    let mut h = harness(Tab::Tools, status(&m));
    h.get_by_label("Calibrate").click();
    h.run_steps(2);
    h.get_by_label("Movement tuning…").click();
    h.run_steps(2);
    drag_field(&mut h, "step");
    h.get_by_label("Helper jog X+").click();
    h.run_steps(2);
    assert_eq!(last(&h, "jog"), json!({ "feed": 1000.0, "x": 1.0 }), "a drag changed the jog step");
}
