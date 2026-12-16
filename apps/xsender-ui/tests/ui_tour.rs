//! UI tour: a tool, not a check. It draws the places in the window – every
//! tab and Tools, Settings and Info page, and the cards, dialogs, menus and
//! machine states below – to PNG files, for design reviews and audits. It
//! uses the same offline window as the other tests, with made-up machine
//! states, so it needs no simulator and moves nothing.
//!
//! Run it with `scripts/ui-tour.sh [out_dir]` (default `target/ui-tour`). It
//! is `test = false` in Cargo.toml, so the normal test run does not build it.
//!
//! Each scene checks a landmark (a heading, a dialog question or a selected
//! choice) before its picture, and every click checks that its control is
//! switched on. A scene that cannot be reached is listed at the end and fails
//! the run, so the tour does not silently draw the wrong screen. The tabs and
//! the Tools and Settings pages come from the window's own lists, so a new
//! one cannot be missed.

mod common;
use common::*;
use egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;
use serde_json::{json, Value};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::time::Duration;
use xsender_core::controller::Event;
use xsender_core::state::{AlarmInfo, ConnState, JobState, MachineState, PauseReason};
use xsender_ui::app::{App, Tab, APPROVAL_ARM, SETTINGS_PAGES, TOOL_PAGES};
use xsender_ui::backend::apply_event;

type H = Harness<'static, App>;

const WIDE: (f32, f32) = (1600.0, 1000.0);
const NARROW: (f32, f32) = (800.0, 900.0);
/// A small laptop screen, where other senders lose their Stop button.
const LAPTOP: (f32, f32) = (1366.0, 768.0);

/// The demo program the shots show (a star, 100 mm wide).
const STAR: &str = include_str!("../../../docs/samples/star.nc");
const STAR_REV: u64 = 7;

/// The Info tab's pages (private in the window; a renamed page fails its
/// scene, because the click finds no button).
const INFO_PAGES: [&str; 5] = ["Machine", "Statistics", "History", "Maintenance", "About"];

fn out_dir() -> PathBuf {
    let dir = std::env::var_os("UI_TOUR_OUT").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-tour"));
    std::fs::create_dir_all(&dir).expect("the tour folder can be made");
    dir
}

/// Collects the shots and the scenes that could not be reached.
struct Tour {
    taken: Vec<String>,
    failed: Vec<(String, String)>,
    only: Option<String>,
}

impl Tour {
    /// Runs one scene; a panic inside it (a label not found, a control
    /// switched off, a landmark missing) is recorded, and the tour goes on.
    fn scene(&mut self, name: &str, f: impl FnOnce(&mut Shots)) {
        if self.only.as_deref().is_some_and(|o| !name.contains(o)) {
            return;
        }
        let mut shots = Shots { prefix: name.to_string(), taken: vec![] };
        let r = catch_unwind(AssertUnwindSafe(|| f(&mut shots)));
        self.taken.append(&mut shots.taken);
        if let Err(e) = r {
            let msg = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
            self.failed.push((name.to_string(), msg));
        }
    }
}

struct Shots {
    prefix: String,
    taken: Vec<String>,
}

impl Shots {
    /// Draws the window as it is now to `<out>/<prefix>[-suffix].png`,
    /// without the mouse pointer (it would cover text).
    fn take(&mut self, h: &mut H, suffix: &str) {
        h.event(egui::Event::PointerGone);
        h.run_steps(4);
        let name = if suffix.is_empty() { self.prefix.clone() } else { format!("{}-{suffix}", self.prefix) };
        let img = h.render().unwrap_or_else(|e| panic!("render failed: {e}"));
        let path = out_dir().join(format!("{name}.png"));
        img.save(&path).unwrap_or_else(|e| panic!("save failed: {e}"));
        self.taken.push(name);
    }
}

// ---- Window and machine helpers -------------------------------------------

fn look(light: bool, shop_floor: bool) -> Value {
    json!({ "ui_light": light, "ui_density": if shop_floor { "shop_floor" } else { "comfortable" } })
}

fn dark() -> Value {
    look(false, false)
}

/// Settings for scenes with toasts: kept until closed (a timed one can expire
/// while the first picture is drawn) and not faded in (the fade follows the
/// wall clock, which the test window outruns).
fn toasts_kept() -> Value {
    json!({ "toast_mode": "until_closed", "reduce_motion": true })
}

/// A window of `size` on `tab`, with these xsender settings.
fn win(tab: Tab, st: Value, size: (f32, f32), cfg: Value) -> H {
    let mut h = harness_sized(tab, status(&machine("Idle")), size.0, size.1);
    patch_config(&mut h, cfg);
    {
        let mut s = h.state().be.shared.lock().unwrap();
        s.slots.insert("canned:file_text".into(), json!({ "text": STAR, "revision": STAR_REV }));
        s.slots.insert("canned:job_dry_run".into(), json!({ "ok": true, "blocking": [], "warnings": [] }));
        s.slots.insert("canned:recent_files".into(), json!(["/Users/me/cnc/sign.nc", "/Users/me/cnc/star.nc", "/Users/me/cnc/coaster-pocket.nc"]));
    }
    set_status(&mut h, st);
    h.run_steps(4);
    h
}

/// A machine somewhere over the stock, not at zero. `state` is the board's
/// word, with its substate after a colon ("Hold:0", "Door:1"), split the way
/// the status parser splits it.
fn placed(state: &str) -> MachineState {
    let (word, sub) = state.split_once(':').map_or((state, None), |(w, n)| (w, n.parse().ok()));
    let mut m = machine(word);
    m.status.substate = sub;
    m.status.mpos = [-180.0, -120.0, -12.0];
    m.status.wco = [-230.0, -170.0, -27.0];
    m.status.wpos = [50.0, 50.0, 15.0];
    m
}

/// The status with the star program loaded.
fn with_star(m: &MachineState) -> Value {
    let mut s = status(m);
    s["file"] = json!({
        "name": "star.nc", "path": "/Users/me/cnc/star.nc", "revision": STAR_REV,
        "info": { "total_lines": 117, "estimated_seconds": 312.0, "tools": [1],
                  "feed_range": [600.0, 900.0], "spindle_range": [0.0, 0.0],
                  "bounds": { "min": [2.447, -90.451, -1.0], "max": [97.553, 0.0, 5.0] },
                  "invalid_lines": [], "unsupported": [] }
    });
    s
}

fn job(state: &str, js: JobState, line: usize) -> MachineState {
    let mut m = placed(state);
    m.job.state = js;
    m.job.total_lines = 117;
    m.job.current_line = line;
    m.status.feed = 900.0;
    m
}

fn running() -> MachineState {
    job("Run", JobState::Running, 64)
}

fn paused(reason: PauseReason, state: &str) -> MachineState {
    let mut m = job(state, JobState::Paused, 64);
    m.job.pause_reason = Some(reason);
    m
}

fn alarm(code: u32, title: &str) -> MachineState {
    let mut m = placed("Alarm");
    m.alarm = Some(AlarmInfo { code, title: title.into(), help: String::new() });
    m
}

fn disconnected() -> MachineState {
    let mut m = placed("Idle");
    m.connection.state = ConnState::Disconnected;
    m.connection.target = None;
    m
}

fn a_axis() -> MachineState {
    let mut m = placed("Idle");
    m.connection.axes = Some("XYZA".into());
    m.status.a = Some(0.0);
    m.settings.insert(103, "35.556".into());
    m
}

fn grblhal() -> MachineState {
    let mut m = placed("Idle");
    m.status.pins = "XP".into();
    m.connection.firmware = Some(xsender_core::protocol::Firmware::GrblHal);
    m
}

fn slot(h: &H, key: &str, v: Value) {
    h.state().be.shared.lock().unwrap().slots.insert(key.into(), v);
}

/// Clicks the control with this exact name (the first, if several). It must
/// be switched on: a click on a control that is off does nothing, and the
/// picture would show the screen before the click.
fn click(h: &mut H, label: &str) {
    {
        let n = h.query_all_by_label(label).next().unwrap_or_else(|| panic!("no control named {label:?}"));
        assert!(!n.accesskit_node().is_disabled(), "{label:?} is switched off");
        n.click();
    }
    h.run_steps(4);
}

fn click_contains(h: &mut H, part: &str) {
    {
        let n = h.query_all_by_label_contains(part).next().unwrap_or_else(|| panic!("no control with {part:?} in its name"));
        assert!(!n.accesskit_node().is_disabled(), "{part:?} is switched off");
        n.click();
    }
    h.run_steps(4);
}

/// The landmark of a scene: some text with `part` in it is on screen
/// (section headings are drawn in capitals).
fn see(h: &H, part: &str) {
    let found = [part.to_string(), part.to_uppercase()].iter().any(|p| h.query_all_by_label_contains(p).next().is_some());
    assert!(found, "landmark {part:?} not on screen");
}

/// One of the choices or tabs named `labels` is the selected one.
fn selected(h: &H, labels: &[&str]) {
    let on = labels.iter().any(|l| h.query_all_by_label(l).any(|n| n.accesskit_node().toggled() == Some(Toggled::True) || n.accesskit_node().is_selected() == Some(true)));
    assert!(on, "{labels:?} is not selected");
}

/// The short label of a Tools page in its segmented switch. A page added to
/// the window fails here until the tour knows its label.
fn tool_label(page: &str) -> &'static str {
    match page {
        "Surfacing" => "Surface",
        "Outline" => "Outline",
        "Calibrate" => "Calibrate",
        "Tool change" => "Tool",
        "Rotary" => "Rotary",
        other => panic!("new Tools page {other:?}: add its switch label to the tour"),
    }
}

fn approvals(st: &mut Value, ops: &[&str]) {
    let all = ops.iter().enumerate().map(|(i, op)| match *op {
        "goto" => json!({ "id": 5 + i, "op": "goto", "summary": "go to X0 Y0 Z5", "args": { "x": 0.0, "y": 0.0, "z": 5.0 }, "age_s": 1.0, "state": "pending" }),
        other => json!({ "id": 5 + i, "op": other, "summary": "run star.nc", "args": {}, "age_s": 0.5, "state": "pending" }),
    });
    st["approvals"] = Value::Array(all.collect());
}

/// The approval dialog, first while Allow is still arming, then armed (the
/// delay runs on the wall clock, so the tour waits it out).
fn approval_shots(s: &mut Shots, h: &mut H) {
    h.run_steps(4);
    see(h, "Agent wants to");
    s.take(h, "arming");
    std::thread::sleep(APPROVAL_ARM + Duration::from_millis(200));
    h.run_steps(4);
    let allow = h.query_all_by_label("Allow").next().expect("the approval dialog has an Allow button");
    assert!(!allow.accesskit_node().is_disabled(), "Allow is not armed yet");
    s.take(h, "armed");
}

fn macros(h: &H) {
    let list = json!([
        { "name": "Probe Z", "description": "Touch plate under the bit", "gcode": "G91 G38.2 Z-30 F150\nG0 Z2\nG90" },
        { "name": "Go to safe height", "description": "Lift Z to the top", "gcode": "G53 G0 Z-1" },
        { "name": "Park", "description": "Lift and go to the back", "gcode": "G53 G0 Z-1\nG53 G0 Y-5" }
    ]);
    let mdi = json!([{ "name": "$G", "command": "$G" }, { "name": "$#", "command": "$#" }]);
    let mut s = h.state().be.shared.lock().unwrap();
    s.slots.insert("macros".into(), list.clone());
    s.slots.insert("canned:macro_list".into(), list);
    s.slots.insert("mdi".into(), mdi.clone());
    s.slots.insert("canned:mdi_list".into(), mdi);
    for (d, t) in [("out", "$G"), ("in", "[GC:G0 G54 G17 G21 G90 G94 M5 M9 T0 F0 S0]"), ("in", "ok"), ("out", "G0 X10"), ("in", "ok")] {
        s.console.push_back((d.into(), t.into()));
    }
}

fn probe_plan(h: &H) {
    let plan = json!({ "plate": "standard", "lines": ["G91 G21"], "path": [[0,0,0],[0,0,-15],[0,0,-13],[0,0,-16],[0,0,-14],[-15,0,-14],[-15,0,-21],[-7,0,-21]] });
    slot(h, "canned:probe_plan", plan.clone());
    slot(h, "probe_plan", plan);
}

fn firmware_rows() -> Value {
    json!([
        { "key": 0, "value": "10", "name": "Step pulse time", "unit": "µs", "kind": "decimal", "group": "Stepper", "changed": false },
        { "key": 6, "value": "0", "name": "Invert probe pin", "unit": "", "kind": "bool", "group": "Probing", "changed": false },
        { "key": 10, "value": "1", "name": "Status report options", "unit": "", "kind": "bitfield", "group": "General", "options": ["Position in machine coordinate", "Buffer state"], "changed": false },
        { "key": 20, "value": "1", "name": "Soft limits enable", "unit": "", "kind": "bool", "group": "Limits", "changed": false },
        { "key": 22, "value": "1", "name": "Homing cycle", "unit": "", "kind": "bool", "group": "Homing", "changed": false },
        { "key": 23, "value": "1", "name": "Homing direction invert", "unit": "", "kind": "axis_mask", "group": "Homing", "changed": false },
        { "key": 33, "value": "5000", "name": "Spindle PWM frequency", "unit": "Hz", "kind": "decimal", "group": "Spindle", "min": "0", "max": "100000", "changed": false },
        { "key": 100, "value": "800", "name": "X steps/mm", "unit": "step/mm", "kind": "decimal", "group": "X-axis", "changed": false },
        { "key": 110, "value": "3000", "name": "X max rate", "unit": "mm/min", "kind": "decimal", "group": "X-axis", "changed": false },
        { "key": 112, "value": "1200", "name": "Z max rate", "unit": "mm/min", "kind": "decimal", "group": "Z-axis", "min": "0", "max": "10000", "changed": true, "snapshot": "1500.000" },
        { "key": 130, "value": "300", "name": "X max travel", "unit": "mm", "kind": "decimal", "group": "X-axis", "changed": false },
        { "key": 395, "value": "0", "name": "Default spindle", "unit": "", "kind": "radio_buttons", "group": "Spindle", "options": ["PWM", "Huanyang VFD"], "changed": false }
    ])
}

fn info_slots(h: &H) {
    slot(h, "canned:stats", json!({ "jobs": 42, "completed": 38, "cancelled_or_failed": 4, "cutting_seconds": 75000.0, "average_seconds": 1785.0, "longest_seconds": 7200.0, "alarms": 6, "per_machine": [{ "machine": "tcp://192.168.5.1:23", "jobs": 42, "seconds": 75000.0 }] }));
    slot(h, "canned:machine_summary", json!({ "axes": "XYZ", "travel_mm": [460.0, 460.0, 80.0], "soft_limits": true, "hard_limits": false, "homing": true, "home_corner": "back right", "report_inches": false }));
    slot(h, "canned:history", json!([
        { "at": 1765000000, "kind": "job", "name": "sign.nc", "state": "completed", "seconds": 1800.0, "machine": "tcp://192.168.5.1:23" },
        { "at": 1765003600, "kind": "alarm", "name": "ALARM:2 Soft limit", "state": "alarm", "seconds": 0.0, "machine": "tcp://192.168.5.1:23" },
        { "at": 1765007200, "kind": "job", "name": "star.nc", "state": "stopped", "seconds": 120.0, "machine": "tcp://192.168.5.1:23" }
    ]));
    slot(h, "canned:maintenance_list", json!([
        { "task": { "name": "Grease rails", "description": "Lithium grease", "interval_hours": 10.0, "hours_since_reset": 12.0 }, "due": true },
        { "task": { "name": "Check belts", "description": "", "interval_hours": 50.0, "hours_since_reset": 5.0 }, "due": false }
    ]));
}

fn info_page(page: &str) -> H {
    let mut h = win(Tab::Info, with_star(&grblhal()), WIDE, dark());
    info_slots(&h);
    click(&mut h, page);
    selected(&h, &[page]);
    h
}

fn tc_state(h: &H, strategy: &str, steps: Value, done: Value) {
    let t = json!({ "active": true, "tool": 2, "line": 64, "count": 1, "strategy": strategy, "steps": steps, "done": done });
    slot(h, "canned:toolchange_status", t.clone());
    slot(h, "tc", t);
}

fn tool_change(size: (f32, f32), cfg: Value, strategy: &str, steps: Value, done: Value, spindle: bool) -> H {
    let mut m = paused(PauseReason::ToolChange { tool: 2, line: 64 }, "Idle");
    if spindle {
        m.status.accessories.spindle_cw = true;
        m.status.spindle_rpm = 12000.0;
    }
    let mut h = win(Tab::Control, with_star(&m), size, cfg);
    tc_state(&h, strategy, steps, done);
    h.run_steps(6);
    see(&h, "Tool change · T2");
    h
}

fn rotary_file(h: &mut H) {
    let mut st = status(&a_axis());
    st["file"] = json!({ "name": "cylinder.nc", "revision": 3, "info": { "total_lines": 9, "a_used": true, "y_used": false } });
    slot(h, "canned:file_text", json!({ "text": "(Cylinder Dia: 40)\nG21 G90\nG0 Z25\nG0 X0 A0\nG1 Z18 F500\nG91\nG1 X60 A-2160 F3000\nG90\nG0 Z25\nM30\n", "revision": 3 }));
    set_status(h, st);
    see(h, "Rotary file loaded");
}

fn click_role(h: &mut H, role: Role, label: &str) {
    {
        let n = h.get_by_role_and_label(role, label);
        assert!(!n.accesskit_node().is_disabled(), "{label:?} is switched off");
        n.click();
    }
    h.run_steps(4);
}

fn slug(s: &str) -> String {
    s.to_lowercase().replace(' ', "-")
}

// ---- The tour ---------------------------------------------------------------

#[test]
fn tour() {
    let only = std::env::var("UI_TOUR_ONLY").ok();
    let mut t = Tour { taken: vec![], failed: vec![], only: only.clone() };

    // A. Machine and connection states, Control tab, wide dark window.
    t.scene("a01-disconnected-connect-card", |s| {
        let mut h = win(Tab::Control, status(&disconnected()), WIDE, dark());
        see(&h, "Connect a machine");
        s.take(&mut h, "");
        click(&mut h, "USB");
        see(&h, "Baud");
        s.take(&mut h, "usb");
        click_contains(&mut h, "Baud");
        see(&h, "115200");
        s.take(&mut h, "baud-list");
    });
    t.scene("a02-daemon-waiting", |s| {
        let mut h = win(Tab::Control, status(&placed("Idle")), WIDE, dark());
        {
            let mut sh = h.state().be.shared.lock().unwrap();
            sh.status = None;
            sh.daemon_error = Some("connect: No such file or directory".into());
        }
        h.run_steps(3);
        see(&h, "Waiting for the xsender daemon");
        s.take(&mut h, "");
    });
    t.scene("a03-idle-no-program", |s| {
        let mut h = win(Tab::Control, status(&placed("Idle")), WIDE, dark());
        see(&h, "No program loaded");
        s.take(&mut h, "");
    });
    t.scene("a04-idle-program-loaded", |s| {
        let mut h = win(Tab::Control, with_star(&placed("Idle")), WIDE, dark());
        see(&h, "Fits the machine");
        s.take(&mut h, "");
    });
    t.scene("a05-running", |s| {
        let mut h = win(Tab::Control, with_star(&running()), WIDE, dark());
        see(&h, "Running · line");
        s.take(&mut h, "");
    });
    t.scene("a06-held", |s| {
        let mut h = win(Tab::Control, with_star(&job("Hold:0", JobState::Running, 64)), WIDE, dark());
        see(&h, "Resume");
        s.take(&mut h, "");
    });
    t.scene("a07-paused-by-you", |s| {
        let mut h = win(Tab::Control, with_star(&paused(PauseReason::User, "Hold:0")), WIDE, dark());
        see(&h, "Paused by you");
        s.take(&mut h, "");
    });
    t.scene("a08-paused-line-rejected", |s| {
        let m = paused(PauseReason::Error { code: 25, line: 64, text: "Repeated word".into() }, "Idle");
        let mut h = win(Tab::Control, with_star(&m), WIDE, dark());
        see(&h, "was rejected");
        s.take(&mut h, "");
        click_contains(&mut h, "Skip this line");
        see(&h, "Yes, skip it");
        s.take(&mut h, "skip-ask");
    });
    t.scene("a09-paused-program-pause", |s| {
        let mut h = win(Tab::Control, with_star(&paused(PauseReason::ProgramPause { line: 64 }, "Idle")), WIDE, dark());
        see(&h, "Program paused at line");
        s.take(&mut h, "");
    });
    t.scene("a10-stopping", |s| {
        let mut h = win(Tab::Control, with_star(&job("Run", JobState::Stopping, 64)), WIDE, dark());
        see(&h, "Stopping the job");
        s.take(&mut h, "");
    });
    t.scene("a11-job-finished", |s| {
        // The summary follows the end of a job this window saw running.
        let mut h = win(Tab::Control, with_star(&running()), WIDE, dark());
        set_status(&mut h, with_star(&job("Idle", JobState::Completed, 117)));
        see(&h, "Job finished");
        s.take(&mut h, "");
    });
    t.scene("a12-job-stopped", |s| {
        // The summary follows the end of a job this window saw running.
        let mut h = win(Tab::Control, with_star(&running()), WIDE, dark());
        set_status(&mut h, with_star(&job("Idle", JobState::Stopped, 64)));
        see(&h, "Job stopped");
        s.take(&mut h, "");
    });
    for (n, code, title) in [("a13-alarm-soft-limit", 2, "Soft limit"), ("a14-alarm-homing-required", 11, "Homing required"), ("a15-alarm-hard-limit", 1, "Hard limit")] {
        t.scene(n, |s| {
            let mut h = win(Tab::Control, with_star(&alarm(code, title)), WIDE, dark());
            see(&h, &format!("Alarm {code} – {title}"));
            s.take(&mut h, "");
        });
    }
    t.scene("a16-alarm-follow-up", |s| {
        let mut h = win(Tab::Control, with_star(&alarm(3, "Reset while in motion")), WIDE, dark());
        let mut m = placed("Idle");
        m.status.homed = false;
        set_status(&mut h, with_star(&m));
        see(&h, "After alarm 3");
        s.take(&mut h, "");
    });
    for (n, st, mark) in [("a17-door-open", "Door:1", "Door open"), ("a18-homing", "Home", "Homing"), ("a19-check-mode", "Check", "Check"), ("a20-sleep", "Sleep", "Sleep"), ("a21-jogging", "Jog", "Jogging")] {
        t.scene(n, |s| {
            let mut h = win(Tab::Control, with_star(&placed(st)), WIDE, dark());
            // The state pill's own word: "Home", "Check" and "Jog" are also
            // buttons and headings elsewhere on the screen.
            assert!(h.query_by_role_and_label(Role::Status, mark).is_some(), "the state pill does not read {mark:?}");
            s.take(&mut h, "");
        });
    }
    t.scene("a22-connecting", |s| {
        let mut m = disconnected();
        m.connection.state = ConnState::Connecting;
        let mut h = win(Tab::Control, status(&m), WIDE, dark());
        h.state().be.shared.lock().unwrap().busy.insert("connect".into(), std::time::Instant::now());
        h.run_steps(3);
        see(&h, "Connecting");
        s.take(&mut h, "");
    });
    t.scene("a23-lost-link-during-job", |s| {
        let mut h = win(Tab::Control, with_star(&running()), WIDE, dark());
        let mut m = running();
        m.connection.state = ConnState::Disconnected;
        set_status(&mut h, with_star(&m));
        see(&h, "Connection lost during a job");
        s.take(&mut h, "");
    });
    t.scene("a24-error-banner", |s| {
        let mut h = win(Tab::Control, with_star(&placed("Idle")), WIDE, json!({ "toast_mode": "off" }));
        h.state().be.shared.lock().unwrap().toast("Probe failed: no contact within 30 mm", true);
        h.run_steps(3);
        see(&h, "Probe failed");
        s.take(&mut h, "");
    });
    t.scene("a25-toasts", |s| {
        let mut h = win(Tab::Control, with_star(&placed("Idle")), WIDE, toasts_kept());
        {
            let mut sh = h.state().be.shared.lock().unwrap();
            sh.toast("Program loaded: star.nc", false);
            sh.toast_ok("Z zeroed");
            sh.toast_error("Probe failed: no contact within 30 mm", "G38.2 Z-30 F150 ended without a touch (ALARM:5)");
        }
        h.run_steps(3);
        see(&h, "Pop-up notifications");
        s.take(&mut h, "");
    });
    t.scene("a26-notifications", |s| {
        let mut h = win(Tab::Control, with_star(&placed("Idle")), WIDE, json!({ "toast_mode": "off" }));
        {
            let mut sh = h.state().be.shared.lock().unwrap();
            apply_event(&mut sh, Event::Alarm { code: 2, title: "Soft limit".into(), help: String::new() });
            apply_event(&mut sh, Event::Message { text: "Maintenance due: Grease rails".into() });
            apply_event(&mut sh, Event::Job { state: JobState::Completed, message: None });
        }
        h.run_steps(4);
        click_contains(&mut h, "Notifications,");
        see(&h, "Clear all");
        s.take(&mut h, "");
    });
    t.scene("a27-approval-move", |s| {
        let mut st = with_star(&placed("Idle"));
        approvals(&mut st, &["goto"]);
        let mut h = win(Tab::Control, st, WIDE, dark());
        approval_shots(s, &mut h);
    });
    t.scene("a28-approval-two-requests", |s| {
        let mut st = with_star(&placed("Idle"));
        approvals(&mut st, &["goto", "job_run"]);
        let mut h = win(Tab::Control, st, WIDE, dark());
        see(&h, "Request 1 of 2");
        approval_shots(s, &mut h);
    });
    t.scene("a28b-approval-not-a-move", |s| {
        let mut st = with_star(&placed("Idle"));
        approvals(&mut st, &["job_run"]);
        let mut h = win(Tab::Control, st, WIDE, dark());
        see(&h, "Agent wants to:");
        approval_shots(s, &mut h);
    });
    t.scene("a29-all-mode-chips", |s| {
        let mut m = a_axis();
        m.status.accessories.spindle_cw = true;
        m.status.spindle_rpm = 18000.0;
        let mut st = with_star(&m);
        st["policy"]["agent_confirm_motion"] = json!(false);
        st["policy"]["block_out_of_bounds"] = json!(false);
        let mut h = win(Tab::Control, st, WIDE, json!({ "rotary": { "enabled": true } }));
        see(&h, "Agents may move");
        s.take(&mut h, "");
    });
    t.scene("a30-distance-view", |s| {
        let mut h = win(Tab::Control, with_star(&running()), WIDE, dark());
        click(&mut h, "Big progress");
        see(&h, "Distance view");
        s.take(&mut h, "");
    });
    t.scene("a31-panel-hidden", |s| {
        let mut h = win(Tab::Control, with_star(&placed("Idle")), WIDE, dark());
        click(&mut h, "Hide panel");
        see(&h, "Show panel");
        s.take(&mut h, "");
    });
    t.scene("a32-connection-menu", |s| {
        let mut h = win(Tab::Control, with_star(&placed("Idle")), WIDE, dark());
        click_contains(&mut h, "127.0.0.1:23");
        see(&h, "Disconnect");
        s.take(&mut h, "");
    });
    t.scene("a33-disconnect-during-job", |s| {
        let mut h = win(Tab::Control, with_star(&running()), WIDE, dark());
        click_contains(&mut h, "127.0.0.1:23");
        click(&mut h, "Disconnect");
        see(&h, "Disconnect while a job runs?");
        s.take(&mut h, "");
    });
    t.scene("a34-close-window-ask", |s| {
        let mut h = win(Tab::Control, with_star(&running()), WIDE, dark());
        h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
        h.run_steps(3);
        see(&h, "Close xsender?");
        s.take(&mut h, "");
    });
    t.scene("a35-laptop-1366x768", |s| {
        let mut h = win(Tab::Control, with_star(&running()), LAPTOP, dark());
        see(&h, "Running · line");
        s.take(&mut h, "running");
        let mut h = win(Tab::Control, with_star(&placed("Idle")), LAPTOP, dark());
        see(&h, "Fits the machine");
        s.take(&mut h, "idle");
    });

    // B. Control tab parts.
    t.scene("b01-go-to-panel", |s| {
        let mut h = win(Tab::Control, with_star(&placed("Idle")), WIDE, dark());
        click(&mut h, "Go to…");
        see(&h, "Relative to here");
        s.take(&mut h, "");
    });
    t.scene("b02-zero-all-ask", |s| {
        let mut h = win(Tab::Control, with_star(&placed("Idle")), WIDE, toasts_kept());
        click(&mut h, "Zero all");
        see(&h, "Yes, set zero");
        s.take(&mut h, "");
        click(&mut h, "Yes, set zero");
        see(&h, "Undo");
        s.take(&mut h, "undo-toast");
    });
    t.scene("b03-big-dro", |s| {
        let mut h = win(Tab::Control, with_star(&placed("Idle")), WIDE, dark());
        click(&mut h, "Big DRO");
        selected(&h, &["Big DRO"]);
        s.take(&mut h, "");
    });
    t.scene("b03b-work-offset-list", |s| {
        let mut h = win(Tab::Control, with_star(&placed("Idle")), WIDE, dark());
        click_contains(&mut h, "Work offset");
        see(&h, "G59");
        s.take(&mut h, "");
    });
    t.scene("b04-lower-panel-spindle", |s| {
        let mut h = win(Tab::Control, with_star(&placed("Idle")), WIDE, dark());
        reveal(&mut h, "Mist");
        s.take(&mut h, "");
    });
    t.scene("b05-overrides-while-running", |s| {
        let mut m = running();
        m.status.accessories.spindle_cw = true;
        m.status.spindle_rpm = 12000.0;
        let mut h = win(Tab::Control, with_star(&m), WIDE, dark());
        reveal(&mut h, "Feed override");
        s.take(&mut h, "");
    });
    t.scene("b06-stop-spindle-ask", |s| {
        let mut m = running();
        m.status.accessories.spindle_cw = true;
        m.status.spindle_rpm = 12000.0;
        let mut h = win(Tab::Control, with_star(&m), WIDE, dark());
        reveal(&mut h, "Stop spindle");
        click(&mut h, "Stop spindle");
        see(&h, "Stop the spindle while the job runs?");
        s.take(&mut h, "");
    });
    t.scene("b07-laser-mode", |s| {
        let mut m = placed("Idle");
        m.settings.insert(32, "1".into());
        let mut h = win(Tab::Control, with_star(&m), WIDE, dark());
        reveal(&mut h, "Test fire");
        s.take(&mut h, "");
    });
    t.scene("b08-four-axis", |s| {
        let mut h = win(Tab::Control, with_star(&a_axis()), WIDE, dark());
        see(&h, "Jog A plus");
        s.take(&mut h, "");
    });
    t.scene("b09-inch-machine-warning", |s| {
        let mut m = placed("Idle");
        m.settings.insert(13, "1".into());
        let mut h = win(Tab::Control, with_star(&m), WIDE, dark());
        see(&h, "reports in inches");
        s.take(&mut h, "");
    });
    t.scene("b10-rotary-file-prompt", |s| {
        let mut h = win(Tab::Control, status(&a_axis()), WIDE, dark());
        rotary_file(&mut h);
        s.take(&mut h, "");
        click(&mut h, "Run without rotary…");
        see(&h, "Yes, run without rotary");
        s.take(&mut h, "run-without-ask");
    });
    t.scene("b11-four-axis-file-on-y-port", |s| {
        // A program that moves A and Y, on a 3-axis board: the rotary would
        // sit on the Y port.
        let mut h = win(Tab::Control, status(&placed("Idle")), WIDE, json!({ "rotary": { "enabled": true } }));
        let mut st = status(&placed("Idle"));
        st["file"] = json!({ "name": "wrap.nc", "revision": 3, "info": { "total_lines": 9, "a_used": true, "y_used": true } });
        set_status(&mut h, st);
        see(&h, "4-axis file loaded");
        s.take(&mut h, "");
    });

    // C. Program card.
    t.scene("c01-program-actions-menu", |s| {
        let mut h = win(Tab::Control, with_star(&placed("Idle")), WIDE, dark());
        click(&mut h, "More program actions");
        see(&h, "Reload");
        s.take(&mut h, "");
    });
    t.scene("c02-program-editor", |s| {
        let mut h = win(Tab::Control, with_star(&placed("Idle")), WIDE, dark());
        click(&mut h, "More program actions");
        click(&mut h, "Edit");
        see(&h, "Find next");
        s.take(&mut h, "");
    });
    t.scene("c03-fit-check-blocks", |s| {
        let mut h = win(Tab::Control, status(&placed("Idle")), WIDE, dark());
        slot(&h, "canned:job_dry_run", json!({ "ok": false, "blocking": [{ "id": "out_of_bounds_x", "message": "X goes 12 mm past the right end" }], "warnings": [{ "id": "spindle", "message": "No spindle speed in the program" }] }));
        set_status(&mut h, with_star(&placed("Idle")));
        see(&h, "blocks the run");
        s.take(&mut h, "");
    });
    t.scene("c04-program-with-problems", |s| {
        let mut st = with_star(&placed("Idle"));
        st["file"]["info"]["invalid_lines"] = json!([{ "line": 4, "text": "G1 X1 X2" }]);
        st["file"]["info"]["unsupported"] = json!([{ "line": 5, "text": "G81" }]);
        let mut h = win(Tab::Control, st, WIDE, dark());
        see(&h, "need a look");
        s.take(&mut h, "");
    });
    t.scene("c05-run-from-line-ask", |s| {
        let mut h = win(Tab::Control, with_star(&placed("Idle")), WIDE, dark());
        h.get_by_role_and_label(Role::SpinButton, "Start at line").set_value_accesskit(30.0);
        h.run_steps(3);
        click(&mut h, "Run from line 30");
        see(&h, "Run from line 30?");
        s.take(&mut h, "");
    });
    t.scene("c06-outline-style-list", |s| {
        let mut h = win(Tab::Control, with_star(&placed("Idle")), WIDE, dark());
        click_contains(&mut h, "Outline style");
        see(&h, "Detailed");
        s.take(&mut h, "");
    });

    // D. 3D view.
    t.scene("d01-view-options", |s| {
        let mut h = win(Tab::Control, with_star(&placed("Idle")), WIDE, dark());
        click(&mut h, "View options");
        see(&h, "Lightweight mode");
        s.take(&mut h, "");
    });
    t.scene("d02-top-view", |s| {
        let mut h = win(Tab::Control, with_star(&running()), WIDE, dark());
        click(&mut h, "Top");
        selected(&h, &["Top"]);
        s.take(&mut h, "");
    });

    // E. Probe tab.
    t.scene("e01-probe", |s| {
        let mut h = win(Tab::Probe, with_star(&placed("Idle")), WIDE, dark());
        probe_plan(&h);
        h.run_steps(3);
        see(&h, "Probe preview");
        s.take(&mut h, "z");
        click(&mut h, "XYZ");
        selected(&h, &["XYZ"]);
        s.take(&mut h, "xyz");
        // The offline window does not echo settings back: set the plate as
        // the daemon would after the click.
        patch_config(&mut h, json!({ "probe": { "plate": "probe3d" } }));
        see(&h, "Tip diameter");
        s.take(&mut h, "3d-probe");
    });
    t.scene("e02-probe-confirm", |s| {
        let mut h = win(Tab::Probe, with_star(&placed("Idle")), WIDE, dark());
        probe_plan(&h);
        h.run_steps(3);
        click(&mut h, "Probe…");
        see(&h, "Before probing");
        s.take(&mut h, "untested");
        click(&mut h, "Start without testing…");
        see(&h, "Start without a tested circuit?");
        s.take(&mut h, "untested-ask");
        click(&mut h, "Cancel");
        click(&mut h, "Probe…");
        slot(&h, "canned:probe_test", json!({ "triggered": true, "pins": "P" }));
        click(&mut h, "Test circuit");
        see(&h, "Start probing");
        s.take(&mut h, "tested");
    });
    t.scene("e03-probe-off-in-alarm", |s| {
        let mut h = win(Tab::Probe, with_star(&alarm(2, "Soft limit")), WIDE, dark());
        probe_plan(&h);
        h.run_steps(3);
        see(&h, "Probing is off");
        s.take(&mut h, "");
    });

    // F. Macros and console.
    t.scene("f01-macros", |s| {
        let mut h = win(Tab::Macros, with_star(&placed("Idle")), WIDE, dark());
        macros(&h);
        h.run_steps(3);
        see(&h, "Run Park");
        s.take(&mut h, "");
        click(&mut h, "More actions for Park");
        see(&h, "Delete…");
        s.take(&mut h, "menu");
    });
    t.scene("f01b-macro-delete-ask", |s| {
        let mut h = win(Tab::Macros, with_star(&placed("Idle")), WIDE, dark());
        macros(&h);
        h.run_steps(3);
        click(&mut h, "More actions for Park");
        click(&mut h, "Delete…");
        see(&h, "Yes, delete");
        s.take(&mut h, "");
    });
    t.scene("f02-macro-edit", |s| {
        let mut h = win(Tab::Macros, with_star(&placed("Idle")), WIDE, dark());
        macros(&h);
        h.run_steps(3);
        click(&mut h, "More actions for Park");
        click(&mut h, "Edit");
        see(&h, "Edit macro");
        s.take(&mut h, "");
        click(&mut h, "Insert…");
        see(&h, "Work position X");
        s.take(&mut h, "insert-menu");
    });
    t.scene("f03-macro-bar-and-console", |s| {
        let mut h = win(Tab::Control, with_star(&placed("Idle")), WIDE, json!({ "macro_bar": true }));
        macros(&h);
        h.run_steps(3);
        see(&h, "Quick macro Park");
        s.take(&mut h, "");
    });
    t.scene("f04-console-popout", |s| {
        let mut h = win(Tab::Control, with_star(&placed("Idle")), WIDE, dark());
        macros(&h);
        click(&mut h, "Pop out");
        assert!(h.query_all_by_label("Pop out").next().is_none(), "the console did not pop out");
        s.take(&mut h, "");
    });
    t.scene("f05-console-send-during-job", |s| {
        let mut h = win(Tab::Control, with_star(&running()), WIDE, dark());
        macros(&h);
        {
            let field = h.get_by_role_and_label(Role::TextInput, "Console command");
            field.focus();
            field.type_text("G0 X10");
        }
        h.run_steps(2);
        click(&mut h, "Send");
        see(&h, "Send anyway");
        s.take(&mut h, "");
    });

    // G. Tools pages, from the window's own list.
    for page in TOOL_PAGES {
        t.scene(&format!("g-tools-{}", slug(page)), |s| {
            let (m, cfg) = if page == "Rotary" { (a_axis(), json!({ "rotary": { "show_tab": true } })) } else { (placed("Idle"), dark()) };
            let mut h = win(Tab::Tools, with_star(&m), WIDE, cfg);
            // Opened directly: "Outline" is also a motion button in the
            // program card. The switch must then show the page as selected.
            h.state_mut().open_page(page);
            h.run_steps(3);
            selected(&h, &[tool_label(page)]);
            s.take(&mut h, "");
            match page {
                "Surfacing" => {
                    slot(&h, "canned:surfacing_generate", json!({ "gcode": "(xsender surfacing)\nG21 G90\nG0 Z5\nG0 X0 Y0\nG1 Z-0.5 F300\nG1 X300 F1500\nG1 Y20\nG1 X0\nG1 Y40\nG1 X300\nG0 Z5\nM30\n", "loaded": false }));
                    click(&mut h, "Preview");
                    see(&h, "Copy G-code");
                    s.take(&mut h, "preview");
                }
                "Calibrate" => {
                    click(&mut h, "Movement tuning…");
                    see(&h, "Work it out");
                    s.take(&mut h, "movement-tuning");
                    click(&mut h, "XY squaring…");
                    see(&h, "Check squareness");
                    s.take(&mut h, "both-windows");
                }
                "Rotary" => {
                    for sub in ["Zero", "Make a job"] {
                        click(&mut h, sub);
                        selected(&h, &[sub]);
                        s.take(&mut h, &slug(sub));
                    }
                }
                _ => {}
            }
        });
    }

    // H. Tool change card.
    let std_steps = || json!(["probe_initial", "manual_location", "change", "probe_new"]);
    t.scene("h01-tool-change-start", |s| {
        let mut h = tool_change(WIDE, dark(), "standard", std_steps(), json!([]), false);
        s.take(&mut h, "");
    });
    t.scene("h02-tool-change-spindle-on", |s| {
        let mut h = tool_change(WIDE, dark(), "standard", std_steps(), json!(["probe_initial", "manual_location"]), true);
        see(&h, "spindle is on");
        s.take(&mut h, "");
    });
    t.scene("h03-tool-change-done", |s| {
        let mut h = tool_change(WIDE, dark(), "standard", std_steps(), std_steps(), false);
        s.take(&mut h, "");
    });
    t.scene("h04-tool-change-pause-set-z", |s| {
        let mut h = tool_change(WIDE, dark(), "pause", json!(["change", "set_z"]), json!(["change"]), false);
        s.take(&mut h, "");
    });

    // I. Settings pages, from the window's own list, through the page picker
    // as a person uses it ("Tool change" is also a Tools page).
    for page in SETTINGS_PAGES {
        t.scene(&format!("i-settings-{}", slug(page)), |s| {
            let mut h = win(Tab::Settings, with_star(&placed("Idle")), WIDE, dark());
            slot(&h, "settings", firmware_rows());
            settings_page(&mut h, page);
            s.take(&mut h, "");
        });
    }
    for (strategy, mark) in [("flexible", "Flexible re-zero"), ("fixed_sensor", "Tool sensor"), ("code", "Before the change")] {
        t.scene(&format!("i-settings-tool-change-{strategy}"), |s| {
            let mut h = win(Tab::Settings, with_star(&placed("Idle")), WIDE, json!({ "toolchange": { "strategy": strategy } }));
            settings_page(&mut h, "Tool change");
            see(&h, mark);
            s.take(&mut h, "");
        });
    }
    t.scene("i-settings-firmware-asks", |s| {
        let mut h = win(Tab::Settings, with_star(&placed("Idle")), WIDE, dark());
        slot(&h, "settings", firmware_rows());
        settings_page(&mut h, "Firmware");
        click(&mut h, "Restore firmware defaults…");
        see(&h, "Restore every firmware setting");
        s.take(&mut h, "restore");
        click(&mut h, "Keep my settings");
        click(&mut h, "Soft limits enable on or off");
        see(&h, "not applied");
        s.take(&mut h, "pending-change");
        click_role(&mut h, Role::Tab, "Control");
        see(&h, "Discard and leave");
        s.take(&mut h, "leave-guard");
    });
    t.scene("i-settings-search", |s| {
        let mut h = win(Tab::Settings, with_star(&placed("Idle")), WIDE, dark());
        {
            let f = h.get_by_role_and_label(Role::TextInput, "Search settings");
            f.focus();
            f.type_text("jog");
        }
        h.run_steps(3);
        see(&h, "Show the shortcuts");
        s.take(&mut h, "");
    });
    t.scene("i-settings-safety-turn-off-ask", |s| {
        let mut h = win(Tab::Settings, with_star(&placed("Idle")), WIDE, dark());
        settings_page(&mut h, "Safety");
        click(&mut h, "Ask me before an agent moves the machine");
        see(&h, "Turn off?");
        s.take(&mut h, "");
    });
    t.scene("i-settings-reset-preferences-ask", |s| {
        let mut h = win(Tab::Settings, with_star(&placed("Idle")), WIDE, dark());
        settings_page(&mut h, "General");
        reveal(&mut h, "Reset preferences…");
        click(&mut h, "Reset preferences…");
        reveal(&mut h, "Yes, reset preferences");
        s.take(&mut h, "");
    });
    t.scene("i-settings-keyboard-map", |s| {
        let mut h = win(Tab::Settings, with_star(&placed("Idle")), WIDE, dark());
        settings_page(&mut h, "Keyboard");
        click(&mut h, "Keyboard map");
        selected(&h, &["Keyboard map"]);
        s.take(&mut h, "");
    });

    // J. Machine info tab.
    for p in INFO_PAGES {
        t.scene(&format!("j-info-{}", slug(p)), |s| {
            let mut h = info_page(p);
            s.take(&mut h, "");
        });
    }
    for (power, mark) in [("Sleep", "Put the controller to sleep?"), ("Reboot", "Restart the controller?")] {
        t.scene(&format!("j-info-{}-ask", slug(power)), |s| {
            let mut h = info_page("Machine");
            reveal(&mut h, power);
            click(&mut h, power);
            see(&h, mark);
            s.take(&mut h, "");
        });
    }
    t.scene("j-info-clear-history-ask", |s| {
        let mut h = info_page("History");
        click(&mut h, "Clear jobs");
        see(&h, "Clear for good?");
        s.take(&mut h, "");
    });

    // K. Narrow (stacked, tablet) layout: states, and every tab from the
    // window's own list.
    for (n, m) in [("k-narrow-idle", placed("Idle")), ("k-narrow-running", running()), ("k-narrow-alarm", alarm(2, "Soft limit")), ("k-narrow-disconnected", disconnected())] {
        t.scene(n, |s| {
            let st = if m.connection.state == ConnState::Connected { with_star(&m) } else { status(&m) };
            let mut h = win(Tab::Control, st, NARROW, dark());
            s.take(&mut h, "");
        });
    }
    for tab in Tab::ALL.into_iter().chain([Tab::Console]) {
        t.scene(&format!("k-narrow-tab-{}", slug(tab.label())), |s| {
            let mut h = win(tab, with_star(&placed("Idle")), NARROW, dark());
            macros(&h);
            probe_plan(&h);
            info_slots(&h);
            h.run_steps(3);
            selected(&h, &[tab.label(), tab.short_label()]);
            s.take(&mut h, "");
        });
    }
    t.scene("k-narrow-approval", |s| {
        let mut st = with_star(&placed("Idle"));
        approvals(&mut st, &["goto"]);
        let mut h = win(Tab::Control, st, NARROW, dark());
        approval_shots(s, &mut h);
    });
    t.scene("k-narrow-tool-change", |s| {
        let mut h = tool_change(NARROW, dark(), "standard", std_steps(), json!(["probe_initial"]), false);
        s.take(&mut h, "");
    });

    // L. Every tab wide, the light look and shop-floor density.
    for tab in Tab::ALL {
        t.scene(&format!("l-wide-tab-{}", slug(tab.label())), |s| {
            let mut h = win(tab, with_star(&placed("Idle")), WIDE, dark());
            macros(&h);
            probe_plan(&h);
            info_slots(&h);
            h.run_steps(3);
            selected(&h, &[tab.label(), tab.short_label()]);
            s.take(&mut h, "");
        });
    }
    for (n, m) in [("l-light-idle", placed("Idle")), ("l-light-running", running()), ("l-light-alarm", alarm(2, "Soft limit"))] {
        t.scene(n, |s| {
            let mut h = win(Tab::Control, with_star(&m), WIDE, look(true, false));
            s.take(&mut h, "");
        });
    }
    t.scene("l-light-approval", |s| {
        let mut st = with_star(&placed("Idle"));
        approvals(&mut st, &["goto"]);
        let mut h = win(Tab::Control, st, WIDE, look(true, false));
        approval_shots(s, &mut h);
    });
    t.scene("l-light-settings", |s| {
        let mut h = win(Tab::Settings, with_star(&placed("Idle")), WIDE, look(true, false));
        settings_page(&mut h, "Safety");
        s.take(&mut h, "");
    });
    t.scene("l-shop-floor-running", |s| {
        let mut h = win(Tab::Control, with_star(&running()), WIDE, look(false, true));
        s.take(&mut h, "wide");
        let mut h = win(Tab::Control, with_star(&running()), NARROW, look(false, true));
        s.take(&mut h, "narrow");
    });
    t.scene("l-shop-floor-idle", |s| {
        let mut h = win(Tab::Control, with_star(&placed("Idle")), WIDE, look(false, true));
        s.take(&mut h, "");
    });

    let dir = out_dir();
    let index = match &only {
        Some(o) => format!("index-{}.txt", o.replace(['/', '\\'], "_")),
        None => "index.txt".to_string(),
    };
    std::fs::write(dir.join(&index), t.taken.join("\n") + "\n").expect("index can be written");
    println!("tour: {} shots in {}", t.taken.len(), dir.display());
    for (n, e) in &t.failed {
        println!("tour: NOT REACHED {n}: {e}");
    }
    assert!(t.failed.is_empty(), "{} scenes not reached: {:?}", t.failed.len(), t.failed.iter().map(|f| &f.0).collect::<Vec<_>>());
    assert!(!t.taken.is_empty(), "no shot taken (UI_TOUR_ONLY={only:?} matches no scene)");
}
