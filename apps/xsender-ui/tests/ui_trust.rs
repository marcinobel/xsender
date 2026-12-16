//! Position trust, one rule (`docs/ui-plan-2026-12-16.md`, card F1; owner
//! decision 2026-12-16: "the window locks every sideways move until a full
//! homing or 'I checked – run anyway'"): every path that moves X or Y waits
//! for the mark – buttons, keys, the DRO menu, the typed Go to panel,
//! Outline, "Measure tool length now" and the agent Allow box – and the mark
//! clears only on the daemon's count of full homings, so a single-axis
//! homing never clears it and a board that homes silently still does.

mod common;
use common::*;
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;
use serde_json::{json, Value};
use xsender_core::state::{AlarmInfo, ConnState, JobState, MachineState, PauseReason, PositionAlarms};
use xsender_core::config::{Config, TcStrategy, ToolChangeConfig};
use xsender_ui::app::{App, Tab, APPROVAL_ARM};
use xsender_ui::theme::{layout as metrics, ty};

type H = Harness<'static, App>;

/// Every operation that moves the machine.
const MOTION_OPS: [&str; 9] = ["goto", "goto_zero", "goto_corner", "park", "jog", "job_run", "job_outline", "tool_length_probe", "home"];

/// The reason every sideways move gives while the mark is on (alarm 2).
const HOME_FIRST: &str = "home first: the position may be wrong after alarm 2";

/// The state pill's text in the top bar.
fn pill(h: &H) -> String {
    let bar = rect_of(h, "Top bar").expand(0.5);
    let names: Vec<String> = h.query_all_by_role(Role::Status).filter(|n| bar.contains_rect(n.rect())).map(|n| n.accesskit_node().label().unwrap_or_default().to_string()).collect();
    assert_eq!(names.len(), 1, "one state pill in the top bar: {names:?}");
    names[0].clone()
}

/// Alarm `code`, with the daemon's count of full homings at `homings`.
fn alarm(code: u32, homings: u64) -> MachineState {
    let mut m = machine("Alarm");
    m.alarm = Some(AlarmInfo { code, title: "Alarm".into(), help: String::new() });
    m.full_homings = homings;
    m
}

/// Idle, with the homed flag and the daemon's count of full homings.
fn idle(homed: bool, homings: u64) -> MachineState {
    let mut m = machine("Idle");
    m.status.homed = homed;
    m.full_homings = homings;
    m
}

fn motion_calls(h: &H) -> Vec<(String, Value)> {
    recorded(h).into_iter().filter(|(op, _)| MOTION_OPS.contains(&op.as_str())).collect()
}

fn disabled(h: &H, label: &str) -> bool {
    assert!(h.query_by_label(label).is_some(), "no `{label}` in the window");
    h.get_by_label(label).accesskit_node().is_disabled()
}

/// A soft limit (alarm 2) unlocked: the board keeps its homed flag, so only
/// the mark holds the sideways moves back. `idle` is the status after it.
fn distrust(h: &mut H, idle: Value) {
    let homings = idle["machine"]["full_homings"].as_u64().unwrap_or(0);
    let mut a = status(&alarm(2, homings));
    a["file"] = idle["file"].clone();
    set_status(h, a);
    set_status(h, idle);
    h.run_steps(2);
    assert_eq!(pill(h), "Idle · not homed", "the mark is on");
}

fn with_file(m: &MachineState) -> Value {
    let mut s = status(m);
    s["file"] = json!({
        "name": "part.nc", "path": "/tmp/part.nc", "revision": 7,
        "info": { "total_lines": 100, "estimated_seconds": 95.0, "tools": [1],
                  "feed_range": [300.0, 1200.0], "spindle_range": [0.0, 0.0],
                  "bounds": { "min": [0.0, 0.0, -3.0], "max": [10.0, 10.0, 5.0] },
                  "invalid_lines": [], "unsupported": [] }
    });
    s
}

/// A window with a program loaded whose fit check passes.
fn job_window(m: &MachineState) -> H {
    let mut h = harness(Tab::Control, status(m));
    {
        let mut s = h.state().be.shared.lock().unwrap();
        s.slots.insert("canned:file_text".into(), json!({ "text": "G21 G90\nG0 X1 Y1\nM30", "revision": 7 }));
        let fit = json!({ "ok": true, "blocking": [], "warnings": [] });
        s.slots.insert("canned:job_dry_run".into(), fit.clone());
        s.slots.insert("dry_run".into(), fit);
    }
    set_status(&mut h, with_file(m));
    h.run_steps(2);
    h
}

fn check_it(h: &mut H) {
    h.get_by_label("I checked – run anyway").click();
    h.run_steps(2);
}

// ---- How the mark clears ---------------------------------------------------

/// grblHAL `$HX` after alarm 3: the Home state shows, the homed flag stays
/// off and the daemon counts no full homing.
#[test]
fn single_axis_home_keeps_the_mark() {
    let mut h = harness(Tab::Control, status(&alarm(3, 4)));
    set_status(&mut h, status(&idle(false, 4)));
    assert_eq!(pill(&h), "Idle · not homed");
    let mut homing = idle(false, 4);
    homing.status.state = "Home".into();
    set_status(&mut h, status(&homing));
    set_status(&mut h, status(&idle(false, 4)));
    assert_eq!(pill(&h), "Idle · not homed", "one axis homed: the position is still not known");
}

/// Classic Grbl (the TTC450) after a soft limit: it sends no Home state and
/// its homed flag was on all along; the daemon's count of full homings is
/// the only sign of the `$H` that ended well.
#[test]
fn full_home_clears_the_mark_on_a_silent_board() {
    let mut h = harness(Tab::Control, status(&alarm(2, 4)));
    set_status(&mut h, status(&idle(true, 4)));
    assert_eq!(pill(&h), "Idle · not homed");
    set_status(&mut h, status(&idle(true, 5)));
    assert_eq!(pill(&h), "Idle", "a full homing clears the mark");
}

/// The homed flag coming back is no proof by itself (grblHAL: each axis
/// homed one by one); only a counted full homing is.
#[test]
fn the_homed_flag_alone_keeps_the_mark() {
    let mut h = harness(Tab::Control, status(&alarm(3, 0)));
    set_status(&mut h, status(&idle(false, 0)));
    set_status(&mut h, status(&idle(true, 0)));
    assert_eq!(pill(&h), "Idle · not homed");
    set_status(&mut h, status(&idle(true, 1)));
    assert_eq!(pill(&h), "Idle");
}

/// A lost link forgets the count seen last: a new link (or a new daemon)
/// may start from any number, and only a rise seen while linked counts.
#[test]
fn a_new_link_starts_the_count_afresh() {
    let mut h = harness(Tab::Control, status(&alarm(3, 7)));
    set_status(&mut h, status(&idle(false, 7)));
    let mut off = idle(false, 7);
    off.connection.state = ConnState::Disconnected;
    set_status(&mut h, status(&off));
    set_status(&mut h, status(&idle(false, 2)));
    set_status(&mut h, status(&idle(false, 9)));
    // 9 is above the 7 from before the link dropped, but nothing
    // was seen to rise on this link yet: 2 was its first count.
    assert_eq!(pill(&h), "Idle", "2 → 9 on the new link is a homing");
    set_status(&mut h, status(&alarm(3, 9)));
    set_status(&mut h, status(&idle(false, 9)));
    set_status(&mut h, status(&off));
    set_status(&mut h, status(&idle(false, 12)));
    assert_eq!(pill(&h), "Idle · not homed", "the first count of a new link is no homing");
}

// ---- Every sideways path waits for the mark ---------------------------------

#[test]
fn go_to_x0_and_y0_buttons_wait_for_the_mark() {
    let mut h = harness(Tab::Control, status(&idle(true, 0)));
    distrust(&mut h, status(&idle(true, 0)));
    reveal(&mut h, "Go to X0");
    assert!(disabled(&h, "Go to X0") && disabled(&h, "Go to Y0") && disabled(&h, "Go to XY0"), "X0, Y0 and XY0 are off");
    assert!(!disabled(&h, "Go to Z0"), "straight up or down stays");
    // Said in a line, not only on hover.
    let line = format!("Go to X0, Y0 and XY0 are off: {HOME_FIRST}");
    assert!(h.query_by_label_contains(&line).is_some(), "the reason shows as a line: {line}");
    for b in ["Go to X0", "Go to Y0", "Go to XY0"] {
        h.get_by_label(b).click();
        h.run_steps(2);
    }
    assert!(motion_calls(&h).is_empty(), "{:?}", motion_calls(&h));
    h.get_by_label("Go to Z0").click();
    h.run_steps(2);
    assert_eq!(motion_calls(&h), vec![("goto_zero".to_string(), json!({ "axes": "Z" }))]);
    check_it(&mut h);
    reveal(&mut h, "Go to X0");
    assert!(!disabled(&h, "Go to X0") && !disabled(&h, "Go to Y0"), "the override opens them");
}

#[test]
fn go_to_keys_wait_for_the_mark() {
    let mut h = harness(Tab::Control, status(&idle(true, 0)));
    distrust(&mut h, status(&idle(true, 0)));
    for k in [egui::Key::A, egui::Key::S, egui::Key::F] {
        chord(&mut h, egui::Modifiers::SHIFT, k);
    }
    assert!(motion_calls(&h).is_empty(), "Go to X0, Y0 and XY0 keys move nothing: {:?}", motion_calls(&h));
    chord(&mut h, egui::Modifiers::SHIFT, egui::Key::D);
    assert_eq!(motion_calls(&h), vec![("goto_zero".to_string(), json!({ "axes": "Z" }))], "the Z key still works");
}

/// The menu item next to the axis letter `ax` (there may be a same-named
/// button elsewhere).
fn menu_item<'h>(h: &'h H, ax: &str, item: &'h str) -> egui_kittest::Node<'h> {
    let letter = h.get_by_label(ax).rect();
    h.get_all_by_label(item).min_by(|a, b| (a.rect().top() - letter.bottom()).abs().total_cmp(&(b.rect().top() - letter.bottom()).abs())).unwrap()
}

#[test]
fn dro_menu_go_to_waits_for_the_mark() {
    let mut h = harness(Tab::Control, status(&idle(true, 0)));
    distrust(&mut h, status(&idle(true, 0)));
    let menu_go = |h: &mut H, ax: &str| -> bool {
        reveal(h, ax);
        h.get_by_label(ax).click_secondary();
        h.run_steps(2);
        let name = format!("Go to {ax}0");
        let item = menu_item(h, ax, &name);
        let off = item.accesskit_node().is_disabled();
        item.click();
        h.run_steps(2);
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        off
    };
    for ax in ["X", "Y"] {
        assert!(menu_go(&mut h, ax), "menu Go to {ax}0 is off");
    }
    assert!(motion_calls(&h).is_empty(), "{:?}", motion_calls(&h));
    check_it(&mut h);
    assert!(!menu_go(&mut h, "X"), "the override opens it");
    assert_eq!(motion_calls(&h), vec![("goto_zero".to_string(), json!({ "axes": "X" }))]);
}

/// Types `v` into the Go to panel's field for `ax`.
fn type_goto(h: &mut H, ax: &str, v: &str) {
    let name = format!("Go to {ax}");
    h.get_by_role_and_label(Role::TextInput, &name).focus();
    h.run_steps(1);
    h.get_by_role_and_label(Role::TextInput, &name).type_text(v);
    h.run_steps(2);
}

#[test]
fn typed_go_to_with_x_or_y_waits_for_the_mark() {
    let mut h = harness(Tab::Control, status(&idle(true, 0)));
    distrust(&mut h, status(&idle(true, 0)));
    reveal(&mut h, "Go to…");
    h.get_by_label("Go to…").click();
    h.run_steps(2);
    type_goto(&mut h, "Z", "5");
    reveal(&mut h, "Go");
    assert!(!disabled(&h, "Go"), "Z alone stays");
    type_goto(&mut h, "X", "10");
    assert!(disabled(&h, "Go"), "X typed: Go waits");
    assert!(h.query_by_label_contains(&format!("Go is off: {HOME_FIRST}")).is_some(), "Go says why in a line");
    h.get_by_label("Go").click();
    h.run_steps(2);
    assert!(motion_calls(&h).is_empty(), "{:?}", motion_calls(&h));
    reveal(&mut h, "Park");
    assert!(disabled(&h, "Park") && disabled(&h, "Back left"), "Park and the corners wait too");
}

#[test]
fn outline_waits_for_the_mark() {
    let mut h = job_window(&idle(true, 0));
    distrust(&mut h, with_file(&idle(true, 0)));
    assert!(get_within(&h, "Program panel", "Outline").accesskit_node().is_disabled(), "Outline traces sideways");
    get_within(&h, "Program panel", "Outline").click();
    h.run_steps(2);
    assert!(calls(&h, "job_outline").is_empty());
    check_it(&mut h);
    get_within(&h, "Program panel", "Outline").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "job_outline").len(), 1, "the override opens it");
}

#[test]
fn measure_tool_length_now_waits_for_the_mark() {
    let mut h = harness(Tab::Settings, status(&idle(true, 0)));
    patch_config(&mut h, json!({ "toolchange": { "strategy": "fixed_sensor" } }));
    settings_page(&mut h, "Tool change");
    distrust(&mut h, status(&idle(true, 0)));
    reveal(&mut h, "Measure tool length now");
    assert!(disabled(&h, "Measure tool length now"), "the sensor is a machine position");
    h.get_by_label("Measure tool length now").click_accesskit();
    h.run_steps(3);
    assert!(h.query_by_label("Before probing").is_none(), "no start step opens");
    assert!(motion_calls(&h).is_empty());
}

// ---- Homing switches -------------------------------------------------------

/// A machine without homing switches (`$22=0`) is never homed; the daemon
/// lifts to the safe height above the work zero and goes (H4). Go to XY0
/// and Go to start work there; Park and the corners do not.
#[test]
fn go_to_xy0_needs_no_homing_switches() {
    let mut m = idle(false, 0);
    m.settings.insert(22, "0".into());
    let mut h = harness(Tab::Control, status(&m));
    reveal(&mut h, "Go to…");
    h.get_by_label("Go to…").click();
    h.run_steps(2);
    reveal(&mut h, "Go to XY0");
    assert!(!disabled(&h, "Go to XY0") && !disabled(&h, "Go to X0"), "Go to XY0 and X0 lift above the work zero");
    reveal(&mut h, "Park");
    assert!(disabled(&h, "Park") && disabled(&h, "Back left"), "machine positions need homing");
    reveal(&mut h, "Go to XY0");
    h.get_by_label("Go to XY0").click();
    h.run_steps(2);
    assert_eq!(motion_calls(&h), vec![("goto_zero".to_string(), json!({ "axes": "XY" }))]);
}

/// With switches (`$22=1`) but not homed the daemon refuses every sideways
/// go-to (H4): the window says so before the click.
#[test]
fn go_to_x0_waits_for_homing_on_a_machine_with_switches() {
    let mut h = harness(Tab::Control, status(&idle(false, 0)));
    reveal(&mut h, "Go to X0");
    assert!(disabled(&h, "Go to X0") && disabled(&h, "Go to Y0") && disabled(&h, "Go to XY0"));
    assert!(!disabled(&h, "Go to Z0"));
    assert!(h.query_by_label_contains("Go to X0, Y0 and XY0 are off: home the machine first").is_some(), "says why in a line");
}

// ---- The agent Allow box -----------------------------------------------------

fn request(id: u64, op: &str, args: Value) -> Value {
    json!({ "id": id, "op": op, "summary": format!("{op} {args}"), "args": args, "age_s": 1.0, "state": "pending" })
}

/// Whether Allow is on for `op` with `args` on `m`, after the arm delay,
/// with the mark on when `distrusted`; clicks it and returns the approvals.
fn allow_for(m: &MachineState, op: &str, args: Value, distrusted: bool) -> (bool, Vec<Value>) {
    let mut h = harness(Tab::Control, status(m));
    if distrusted {
        distrust(&mut h, status(m));
    }
    let mut st = status(m);
    st["approvals"] = json!([request(4, op, args)]);
    set_status(&mut h, st);
    std::thread::sleep(APPROVAL_ARM + std::time::Duration::from_millis(80));
    h.run_steps(2);
    let on = !h.get_by_label("Allow").accesskit_node().is_disabled();
    h.get_by_label("Allow").click();
    h.run_steps(2);
    (on, calls(&h, "approve"))
}

#[test]
fn allow_off_for_outline_and_tool_length_while_not_trusted() {
    for (op, args) in [("job_outline", json!({ "style": "square" })), ("tool_length_probe", json!({}))] {
        assert_eq!(allow_for(&idle(true, 0), op, args.clone(), true), (false, vec![]), "{op}: Allow off while not trusted");
        assert_eq!(allow_for(&idle(true, 0), op, args.clone(), false), (true, vec![json!({ "id": 4 })]), "{op}: Allow on when trusted");
    }
}

/// `settings_set` 13=0 is the way out of inches: its Allow is not shut by
/// the inches it fixes (it moves nothing).
#[test]
fn settings_set_can_be_allowed_on_a_machine_in_inches() {
    let mut inch = idle(true, 0);
    inch.settings.insert(13, "1".into());
    assert_eq!(allow_for(&inch, "settings_set", json!({ "key": 13, "value": "0" }), false), (true, vec![json!({ "id": 4 })]));
    // A move stays shut.
    assert_eq!(allow_for(&inch, "goto", json!({ "z": 5.0 }), false), (false, vec![]));
}

// ---- Smaller items of the card ---------------------------------------------

#[test]
fn fit_reads_not_checked_while_not_trusted() {
    let mut h = job_window(&idle(true, 0));
    assert!(h.query_by_label("Fits the machine").is_some());
    distrust(&mut h, with_file(&idle(true, 0)));
    assert!(h.query_by_label("Fits the machine").is_none(), "no all-clear on a position that may be wrong");
    assert!(h.query_by_label("Fit not checked – home first").is_some());
    // In alarm too.
    let mut a = with_file(&alarm(1, 0));
    a["file"] = with_file(&idle(true, 0))["file"].clone();
    set_status(&mut h, a);
    assert!(h.query_by_label("Fit not checked – home first").is_some(), "in alarm");
}

fn stopped_at(line: usize) -> MachineState {
    let mut m = idle(true, 0);
    m.job.state = JobState::Stopped;
    m.job.total_lines = 100;
    m.job.current_line = line;
    m
}

#[test]
fn run_from_line_cancel_restores_the_start_line() {
    let mut run = idle(true, 0);
    run.status.state = "Run".into();
    run.job.state = JobState::Running;
    run.job.total_lines = 100;
    run.job.current_line = 40;
    let mut h = job_window(&run);
    set_status(&mut h, with_file(&stopped_at(40)));
    h.run_steps(2);
    h.get_by_label("Run from line 30…").click();
    h.run_steps(2);
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    let card = rect_of(&h, "Program panel");
    assert!(!h.query_all_by_label("Run from line 30").any(|n| card.contains_rect(n.rect())), "Cancel left the start line at 30: the Run button names it");
    get_within(&h, "Program panel", "Run").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "job_run"), vec![json!({ "start_line": null })], "Cancel left the start line as it was");
}

/// The program card's state words follow the pill: no "Running" while the
/// link is down or the door is open.
#[test]
fn program_card_state_word_follows_the_pill() {
    let mut run = idle(true, 0);
    run.status.state = "Run".into();
    run.job.state = JobState::Running;
    run.job.total_lines = 100;
    run.job.current_line = 40;
    let mut h = job_window(&run);
    assert!(h.query_by_label_contains("Running · line 40/100").is_some());
    let mut door = run.clone();
    door.status.state = "Door".into();
    door.status.substate = Some(1);
    set_status(&mut h, with_file(&door));
    assert!(h.query_by_label_contains("Door open · line 40/100").is_some(), "door open");
    let mut off = run.clone();
    off.connection.state = ConnState::Disconnected;
    set_status(&mut h, with_file(&off));
    assert!(h.query_by_label_contains("Running · line").is_none(), "no Running without a link");
    assert!(h.query_by_label_contains("Disconnected · line 40/100").is_some());
}

/// Redo of Set Z probes the plate: the plate's gate holds it, as it holds
/// the step's own button (a job in relative moves would go on from the
/// plate).
#[test]
fn redo_of_set_z_follows_the_plate_gate() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    let mut m = machine("Idle");
    m.job.state = JobState::Paused;
    m.job.total_lines = 4;
    m.job.pause_reason = Some(PauseReason::ToolChange { tool: 2, line: 3 });
    m.modal = Some("G0 G54 G17 G21 G91 G94 M5 M9 T2 F0 S0".into());
    let mut st = status(&m);
    st["file"] = json!({ "name": "two-tools.nc", "revision": 7, "info": { "total_lines": 4 } });
    set_status(&mut h, st);
    {
        let mut s = h.state().be.shared.lock().unwrap();
        let t = json!({ "active": true, "tool": 2, "line": 3, "count": 1, "strategy": "pause", "steps": ["change", "set_z"], "done": ["change", "set_z"] });
        s.slots.insert("canned:toolchange_status".into(), t.clone());
        s.slots.insert("tc".into(), t);
    }
    h.run_steps(4);
    let redo = get_within(&h, "Tool change card", "Redo previous step");
    assert!(redo.accesskit_node().is_disabled(), "Redo of Set Z waits like Probe the work surface");
}

#[test]
fn sleep_says_reset_then_home_or_unlock() {
    let h = harness(Tab::Control, status(&machine("Sleep")));
    assert_eq!(pill(&h), "Sleep – reset, then home");
    let mut m = machine("Sleep");
    m.settings.insert(22, "0".into());
    let h = harness(Tab::Control, status(&m));
    assert_eq!(pill(&h), "Sleep – reset, then unlock", "no homing switches");
}

/// The shop floor density's banner buttons are at least a control high.
#[test]
fn shop_floor_banner_buttons_are_control_high() {
    let mut h = harness(Tab::Control, status(&idle(true, 0)));
    patch_config(&mut h, json!({ "ui_density": "shop_floor" }));
    h.run_steps(4);
    distrust(&mut h, status(&idle(true, 0)));
    let min = metrics::current().control_h;
    let banner = h.query_all_by_role(Role::Alert).find(|n| n.accesskit_node().label().as_deref() == Some("After alarm 2")).expect("the banner").rect().expand(0.5);
    for b in ["Home now", "I checked – run anyway"] {
        let r = h.get_all_by_label(b).map(|n| n.rect()).find(|r| banner.contains_rect(*r)).unwrap_or_else(|| panic!("no {b} in the banner"));
        assert!(r.height() >= min - 0.5, "{b} is {} high, under {min}", r.height());
    }
}

/// Tool change settings: the position rows and the first-tool choice are
/// not cut at the card's edge.
#[test]
fn tool_change_settings_rows_are_not_cut() {
    let mut h = harness_sized(Tab::Settings, status(&idle(true, 0)), 1366.0, 768.0);
    patch_config(&mut h, json!({ "toolchange": { "strategy": "fixed_sensor", "move_to_manual": true } }));
    settings_page(&mut h, "Tool change");
    let cut = clipped_in(&h, "Machine panel");
    assert!(cut.is_empty(), "cut at the edge: {cut:?}");
}

/// The Big DRO's machine caption is the same caption as the DRO's other
/// captions ("MACHINE").
#[test]
fn big_dro_caption_reads_like_the_others() {
    let mut h = harness(Tab::Control, status(&idle(true, 0)));
    let (plain, caps) = (h.query_all_by_label("Machine").count(), h.query_all_by_label("MACHINE").count());
    h.get_by_label("Big DRO").click();
    h.run_steps(3);
    assert_eq!(h.query_all_by_label("Machine").count(), plain, "no plain-case caption added");
    assert!(h.query_all_by_label("MACHINE").count() > caps, "the Big DRO's caption is MACHINE");
}

/// Text shapes whose text is `text`: their font family.
fn families_of(h: &H, text: &str) -> Vec<egui::FontFamily> {
    fn walk(s: &egui::Shape, text: &str, out: &mut Vec<egui::FontFamily>) {
        match s {
            egui::Shape::Text(t) if t.galley.text() == text => out.extend(t.galley.job.sections.iter().map(|s| s.format.font_id.family.clone())),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, text, out)),
            _ => {}
        }
    }
    let mut out = vec![];
    for c in &h.output().shapes {
        walk(&c.shape, text, &mut out);
    }
    out
}

/// Emphasis is weight (plan E): the lost-link banner's warning line is
/// drawn in the semibold family, not a no-op `.strong()`.
#[test]
fn emphasised_lines_use_the_semibold_family() {
    let mut run = machine("Run");
    run.job.state = JobState::Running;
    let mut h = harness(Tab::Control, status(&run));
    run.connection.state = ConnState::Disconnected;
    set_status(&mut h, status(&run));
    let still = "The machine may still be moving through the lines it already has. Use its emergency stop if it is unsafe.";
    let fam = families_of(&h, still);
    assert!(!fam.is_empty(), "the warning is drawn");
    assert!(fam.iter().all(|f| *f == ty::semibold()), "{fam:?}");
}

// ---- Alarms the window never sees as a state ---------------------------------

/// The TTC450 stopped while it homes: `ALARM:8`, then the board unlocks
/// itself and reports Idle at a position nobody knows. No frame shows the
/// Alarm state; the daemon's count of alarms that may lose the position
/// (`position_alarms`) is what sets the mark.
#[test]
fn an_alarm_the_board_unlocks_by_itself_marks_the_position() {
    let mut h = harness(Tab::Control, status(&idle(true, 1)));
    set_status(&mut h, status(&idle(true, 1)));
    assert_eq!(pill(&h), "Idle");
    let mut after = idle(false, 1);
    after.interruptions = 1;
    after.position_alarms = PositionAlarms { count: 1, last: Some(8) };
    set_status(&mut h, status(&after));
    assert_eq!(pill(&h), "Idle · not homed", "alarm 8 came and went between two frames");
    assert!(h.query_all_by_label_contains("After alarm 8").next().is_some(), "the banner names the alarm");
    let mut homed = after.clone();
    homed.status.homed = true;
    homed.full_homings = 2;
    set_status(&mut h, status(&homed));
    assert_eq!(pill(&h), "Idle", "a full homing clears it");
    set_status(&mut h, status(&homed));
    assert_eq!(pill(&h), "Idle", "the same count again is no new alarm");
}

/// Classic Grbl (the TTC450) homes straight from Alarm and says nothing
/// while it homes: the first frame after the `ok` can still show the
/// alarm from before, with the count of full homings already up. That
/// frame ends the mark; it must not set it again and use up the rise.
#[test]
fn a_silent_board_homing_from_alarm_clears_the_mark() {
    let mut h = harness(Tab::Control, status(&alarm(2, 4)));
    set_status(&mut h, status(&alarm(2, 4)));
    let mut stale = alarm(2, 5);
    stale.status.homed = true;
    set_status(&mut h, status(&stale));
    set_status(&mut h, status(&stale));
    set_status(&mut h, status(&idle(true, 5)));
    assert_eq!(pill(&h), "Idle", "the homing ended the old alarm's mark");

    // The other order: the count rises on the first Idle frame.
    let mut h = harness(Tab::Control, status(&alarm(2, 4)));
    set_status(&mut h, status(&alarm(2, 4)));
    set_status(&mut h, status(&idle(true, 5)));
    assert_eq!(pill(&h), "Idle", "the count rose on an Idle frame");
}

/// After that homing a new alarm still sets the mark: one that comes
/// after the board left the Alarm state, and one that comes before any
/// Idle frame (the board counts a new interruption).
#[test]
fn a_new_alarm_after_a_homing_from_alarm_marks_again() {
    let mut h = harness(Tab::Control, status(&alarm(2, 4)));
    let mut stale = alarm(2, 5);
    stale.status.homed = true;
    set_status(&mut h, status(&stale));
    set_status(&mut h, status(&idle(true, 5)));
    assert_eq!(pill(&h), "Idle");
    set_status(&mut h, status(&alarm(1, 5)));
    set_status(&mut h, status(&idle(true, 5)));
    assert_eq!(pill(&h), "Idle · not homed", "a new alarm after the board left Alarm");

    let mut h = harness(Tab::Control, status(&alarm(2, 4)));
    set_status(&mut h, status(&stale));
    let mut again = alarm(1, 5);
    again.interruptions = 1;
    set_status(&mut h, status(&again));
    set_status(&mut h, status(&idle(true, 5)));
    assert_eq!(pill(&h), "Idle · not homed", "a new alarm before any Idle frame");
}

// ---- Agent tool-change steps that move to a machine X/Y ----------------------

/// Whether Allow is on for the agent's `toolchange_step` `step` on a homed,
/// idle machine with tool-change strategy `strategy`, the mark on when
/// `distrusted`.
fn allow_tc_step(strategy: TcStrategy, step: &str, distrusted: bool) -> bool {
    let m = idle(true, 0);
    let cfg = Config { toolchange: ToolChangeConfig { strategy, ..Default::default() }, ..test_config() };
    let mut h = harness_with_config(Tab::Control, status(&m), 1600.0, 1000.0, cfg);
    if distrusted {
        distrust(&mut h, status(&m));
    }
    let mut st = status(&m);
    st["approvals"] = json!([request(4, "toolchange_step", json!({ "step": step }))]);
    set_status(&mut h, st);
    std::thread::sleep(APPROVAL_ARM + std::time::Duration::from_millis(80));
    h.run_steps(2);
    !disabled(&h, "Allow")
}

/// The daemon's `manual_location` goes to the change position (G53 X Y),
/// and with the fixed sensor every measuring step first goes to the sensor
/// (G53 X Y): each is a machine position and waits for the mark. On a
/// plate (Flexible) the measuring steps move only Z, and the plate and
/// zero steps move nothing sideways: they stay open.
#[test]
fn allow_off_for_tool_change_steps_that_go_sideways_while_not_trusted() {
    use TcStrategy::{FixedSensor, Flexible};
    let sideways = [(FixedSensor, "manual_location"), (Flexible, "manual_location"), (FixedSensor, "probe_initial"), (FixedSensor, "probe_length"), (FixedSensor, "probe_new")];
    for (strategy, step) in sideways {
        assert!(!allow_tc_step(strategy, step, true), "{strategy:?} {step}: Allow off while not trusted");
        assert!(allow_tc_step(strategy, step, false), "{strategy:?} {step}: Allow on when trusted");
    }
    let z_only = [(Flexible, "probe_initial"), (Flexible, "probe_new"), (FixedSensor, "probe_plate"), (FixedSensor, "zero_here"), (FixedSensor, "change")];
    for (strategy, step) in z_only {
        assert!(allow_tc_step(strategy, step, true), "{strategy:?} {step}: no sideways move, Allow stays on");
    }
}
