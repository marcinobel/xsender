//! States, alerts and the top bar (UI plan 2026-12-16, stream S1): the
//! lost-link banner, the "position not trusted" mark, a machine in inches,
//! the door, check and sleep states, the rejected-line button, error and
//! alarm notices, the top bar's Home and connection pill, the status bar's
//! work position, the approval buttons and the idle colour.

mod common;
use common::*;
use egui::accesskit::{HasPopup, Role};
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;
use serde_json::{json, Value};
use xsender_core::state::{AlarmInfo, ConnState, JobState, MachineState, PauseReason};
use xsender_ui::app::{App, Tab};
use xsender_ui::theme::T;

type H = Harness<'static, App>;

/// The state pill's text (its accessible name) in the top bar.
fn pill(h: &H) -> String {
    let bar = rect_of(h, "Top bar").expand(0.5);
    let names: Vec<String> = h.query_all_by_role(Role::Status).filter(|n| bar.contains_rect(n.rect())).map(|n| n.accesskit_node().label().unwrap_or_default().to_string()).collect();
    assert_eq!(names.len(), 1, "one state pill in the top bar: {names:?}");
    names[0].clone()
}

/// The titles of every alert on screen (the alert banner).
fn alerts(h: &H) -> Vec<String> {
    h.query_all_by_role(Role::Alert).map(|n| n.accesskit_node().label().unwrap_or_default().to_string()).collect()
}

/// The area of the card, bar or alert named `within` (an alert's title is
/// also a label inside it: take the alert).
fn area_of(h: &H, within: &str) -> Option<egui::Rect> {
    let bounds = |n: &egui_kittest::Node<'_>| n.accesskit_node().bounding_box().map(|b| egui::Rect::from_min_max(egui::pos2(b.x0 as f32, b.y0 as f32), egui::pos2(b.x1 as f32, b.y1 as f32)));
    let alert = h.query_all_by_role(Role::Alert).filter(|n| n.accesskit_node().label().as_deref() == Some(within)).find_map(|n| bounds(&n));
    alert.or_else(|| h.query_all_by_label(within).find_map(|n| bounds(&n))).map(|r| r.expand(0.5))
}

/// The control `label` inside `within`.
fn node_in<'h>(h: &'h H, within: &str, label: &str) -> Option<egui_kittest::Node<'h>> {
    let area = area_of(h, within)?;
    let want = label.to_string();
    h.query_all_by(move |n: &egui_kittest::kittest::AccessKitNode<'_>| {
        n.label().as_deref() == Some(want.as_str()) && n.bounding_box().is_some_and(|b| area.contains(egui::pos2(b.x0 as f32, b.y0 as f32)) && area.contains(egui::pos2(b.x1 as f32, b.y1 as f32)))
    })
    .next()
}

/// Whether the control `label` inside `within` is switched on; `None` when
/// it is not there.
fn enabled_in(h: &H, within: &str, label: &str) -> Option<bool> {
    node_in(h, within, label).map(|n| !n.accesskit_node().is_disabled())
}

/// Clicks the control `label` inside `within`.
fn click_in(h: &mut H, within: &str, label: &str) {
    node_in(h, within, label).unwrap_or_else(|| panic!("no {label:?} in {within:?}")).click();
    h.run_steps(2);
}


fn alarm(code: u32, title: &str) -> MachineState {
    let mut m = machine("Alarm");
    m.alarm = Some(AlarmInfo { code, title: title.into(), help: String::new() });
    m
}

/// Idle after an alarm that the board unlocked: core clears `homed` after
/// alarms 1, 3 and 6–10 (`controller.rs`), not after 2.
fn unlocked(homed: bool) -> MachineState {
    let mut m = machine("Idle");
    m.status.homed = homed;
    m
}

fn running() -> MachineState {
    let mut m = machine("Run");
    m.job.state = JobState::Running;
    m.job.total_lines = 200;
    m.job.current_line = 124;
    m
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
        s.slots.insert("canned:job_dry_run".into(), json!({ "ok": true, "blocking": [], "warnings": [] }));
    }
    set_status(&mut h, with_file(m));
    h.run_steps(2);
    h
}

fn inches() -> MachineState {
    let mut m = machine("Idle");
    m.settings.insert(13, "1".into());
    m
}

// ---- A5: lost link during a job ----

const STILL_MOVING: &str = "The machine may still be moving through the lines it already has. Use its emergency stop if it is unsafe.";

fn lose_link(h: &mut H) {
    let mut m = running();
    m.connection.state = ConnState::Disconnected;
    set_status(h, status(&m));
}

#[test]
fn lost_link_banner_names_the_machine_stop() {
    let mut h = harness(Tab::Control, status(&running()));
    lose_link(&mut h);
    assert!(alerts(&h).contains(&"Connection lost during a job".to_string()), "alerts: {:?}", alerts(&h));
    assert!(h.query_by_label(STILL_MOVING).is_some(), "the banner says the machine may still move");
}

/// The test window with one step = one second of window time.
fn harness_seconds(tab: Tab, status: Value) -> H {
    let cfg = serde_json::to_value(test_config()).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(1600.0, 1000.0)).with_step_dt(1.0).build_eframe(move |cc| {
        let be = xsender_ui::backend::Backend::offline(cc.egui_ctx.clone());
        {
            let mut s = be.shared.lock().unwrap();
            s.status = Some(status);
            s.slots.insert("config".into(), cfg.clone());
            s.slots.insert("canned:config_get".into(), cfg);
        }
        App::with_backend(&cc.egui_ctx, be, tab, None)
    });
    h.run_steps(3);
    h
}

#[test]
fn lost_link_banner_stays_until_acknowledged() {
    let mut h = harness_seconds(Tab::Control, status(&running()));
    lose_link(&mut h);
    h.run_steps(61);
    assert!(h.query_by_label(STILL_MOVING).is_some(), "still shown after 60 s: {:?}", alerts(&h));
    // Linked again, the warning is still true for the lines that ran blind.
    set_status(&mut h, status(&machine("Idle")));
    assert!(alerts(&h).contains(&"Connection lost during a job".to_string()), "still shown after a new link: {:?}", alerts(&h));
    assert!(h.query_by_label("Dismiss").is_none(), "no quiet Dismiss");
    // A pointer click spans two one-second frames here: too long for egui.
    h.get_by_label("I understand").click_accesskit();
    h.run_steps(2);
    assert!(!alerts(&h).contains(&"Connection lost during a job".to_string()), "gone after the click: {:?}", alerts(&h));
}

// ---- A6: position not trusted ----

#[test]
fn alarm_3_marks_position_not_trusted() {
    for (code, title, homed) in [(3, "Reset while in motion", false), (1, "Hard limit", false), (2, "Soft limit", true), (6, "Homing fail", false), (11, "Homing required", false)] {
        let mut h = harness(Tab::Control, status(&alarm(code, title)));
        set_status(&mut h, status(&unlocked(homed)));
        assert_eq!(pill(&h), "Idle · not homed", "alarm {code}");
        assert_eq!(h.state().rail_color(), T.warn, "alarm {code}: the rail is amber");
        assert!(alerts(&h).contains(&format!("After alarm {code}")), "alarm {code}: {:?}", alerts(&h));
    }
    // Alarms that do not lose position leave no mark.
    for (code, title) in [(4, "Probe fail"), (5, "Probe fail")] {
        let mut h = harness(Tab::Control, status(&alarm(code, title)));
        set_status(&mut h, status(&machine("Idle")));
        assert_eq!(pill(&h), "Idle", "alarm {code}");
    }
}

/// Plan card F1 (`docs/ui-plan-2026-12-16.md` 8a): "The mark clears only
/// on proof of a full homing: core keeps a counter of completed full
/// homings (`$H` acknowledged, or a Home → Idle with the homed flag on
/// grblHAL), exposed in status; the window clears when it goes up. A
/// single-axis homing never clears it." The Home state and the homed flag
/// alone no longer clear it (`ui_trust` has those cases).
#[test]
fn homing_clears_the_mark() {
    let homed = |count: u64, flag: bool| {
        let mut m = unlocked(flag);
        m.full_homings = count;
        m
    };
    let mut h = harness(Tab::Control, status(&alarm(3, "Reset while in motion")));
    set_status(&mut h, status(&homed(0, false)));
    assert_eq!(pill(&h), "Idle · not homed");
    let mut home = homed(0, false);
    home.status.state = "Home".into();
    set_status(&mut h, status(&home));
    set_status(&mut h, status(&homed(1, true)));
    assert_eq!(pill(&h), "Idle", "a full homing seen in the reports clears it");
    // A classic Grbl board is silent while homing: the daemon counts the
    // `$H` that its `ok` ended.
    let mut again = alarm(3, "Reset while in motion");
    again.full_homings = 1;
    set_status(&mut h, status(&again));
    set_status(&mut h, status(&homed(1, false)));
    assert_eq!(pill(&h), "Idle · not homed");
    set_status(&mut h, status(&homed(2, true)));
    assert_eq!(pill(&h), "Idle", "the count of full homings going up clears it");
}

#[test]
fn mark_survives_a_lost_link() {
    let mut h = harness(Tab::Control, status(&alarm(3, "Reset while in motion")));
    set_status(&mut h, status(&unlocked(false)));
    let mut off = unlocked(false);
    off.connection.state = ConnState::Disconnected;
    set_status(&mut h, status(&off));
    set_status(&mut h, status(&unlocked(false)));
    assert_eq!(pill(&h), "Idle · not homed", "a new link does not make the position right");
}

#[test]
fn run_anyway_clears_the_mark_and_runs_nothing_by_itself() {
    let mut h = job_window(&alarm(3, "Reset while in motion"));
    set_status(&mut h, with_file(&unlocked(false)));
    assert!(h.query_by_label("Dismiss").is_none(), "the mark is not dismissed in passing");
    h.get_by_label("I checked – run anyway").click();
    h.run_steps(2);
    assert_eq!(pill(&h), "Idle");
    assert!(!alerts(&h).contains(&"After alarm 3".to_string()), "{:?}", alerts(&h));
    assert!(calls(&h, "job_run").is_empty(), "the override runs nothing");
    assert!(calls(&h, "home").is_empty());
}

#[test]
fn banner_home_now_homes() {
    let mut h = harness(Tab::Control, status(&alarm(3, "Reset while in motion")));
    set_status(&mut h, status(&unlocked(false)));
    assert_eq!(pill(&h), "Idle · not homed");
    clear(&h);
    assert_eq!(enabled_in(&h, "After alarm 3", "Home now"), Some(true));
    click_in(&mut h, "After alarm 3", "Home now");
    assert_eq!(calls(&h, "home"), vec![json!({})]);
    assert_eq!(pill(&h), "Idle · not homed", "the mark waits for the homing itself");
}

// ---- A7: a machine that reports in inches ----

#[test]
fn inch_machine_pill_and_banner() {
    let h = harness(Tab::Control, status(&inches()));
    assert_eq!(pill(&h), "Inches – will not move");
    assert_eq!(h.state().rail_color(), T.warn);
    assert!(alerts(&h).contains(&"Machine reports in inches".to_string()), "{:?}", alerts(&h));
    assert_eq!(enabled_in(&h, "Machine reports in inches", "Send $13=0"), Some(true));
}

#[test]
fn inch_machine_gates_motion() {
    let mut h = job_window(&inches());
    let why = "the machine reports in inches";
    assert_eq!(enabled_in(&h, "Program panel", "Run"), Some(false), "Run");
    let card = rect_of(&h, "Program panel");
    let lines: Vec<String> = h.query_all_by_label_contains("off: the machine reports in inches").filter(|n| card.contains_rect(n.rect())).map(|n| n.accesskit_node().value().unwrap_or_default().to_string()).collect();
    assert!(lines.iter().any(|l| l.starts_with("Run")), "Run says why: {lines:?}");
    // Plan 2026-12-16, B1: "a group that is off folds to one line" – Go
    // to is off, so it folds to one row with no buttons, and that row says
    // why.
    assert!(h.query_by_label("Go to X0").is_none(), "Go to folds away");
    h.get_by_label_contains("Go to, Park and Home are off: the machine reports in inches – send $13=0 first");
    assert_eq!(enabled_in(&h, "Machine panel", "Jog X plus"), Some(false), "jog");
    assert!(h.query_by_label_contains(&format!("Jogging is off: {why}")).is_some(), "jogging says why");
    assert_eq!(enabled_in(&h, "Top bar", "Home"), Some(false), "Home");
    h.get_by_label("Jog X plus").click();
    h.run_steps(2);
    assert!(calls(&h, "jog").is_empty(), "Jog X plus sends nothing");
    get_within(&h, "Top bar", "Home").click();
    h.run_steps(2);
    assert!(calls(&h, "home").is_empty() && calls(&h, "job_run").is_empty());
    // Stopping still works.
    get_within(&h, "Top bar", "Stop now").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "soft_reset"), vec![json!({})]);
}

#[test]
fn send_13_0_asks_then_sends() {
    let mut h = harness(Tab::Control, status(&inches()));
    assert_eq!(enabled_in(&h, "Machine reports in inches", "Send $13=0"), Some(true));
    h.get_by_label("Send $13=0").click();
    h.run_steps(3);
    assert!(calls(&h, "settings_set").is_empty(), "asks first");
    h.get_by_label("Keep inches").click();
    h.run_steps(2);
    assert!(calls(&h, "settings_set").is_empty(), "the safe answer sends nothing");
    h.get_by_label("Send $13=0").click();
    h.run_steps(3);
    h.get_by_label("Switch to mm").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "settings_set"), vec![json!({ "key": 13, "value": "0" })]);
}

// ---- B3a: the top bar's Home ----

#[test]
fn top_bar_home_does_not_move_with_chips() {
    let plain = harness(Tab::Control, status(&machine("Idle")));
    let before = get_within(&plain, "Top bar", "Home").rect();
    let mut m = machine("Idle");
    m.status.accessories.spindle_cw = true;
    m.status.spindle_rpm = 18000.0;
    let mut st = status(&m);
    st["policy"]["agent_confirm_motion"] = json!(false);
    let mut cfg = test_config();
    cfg.rotary.enabled = true;
    let chips = harness_with_config(Tab::Control, st, 1600.0, 1000.0, cfg);
    assert!(chips.query_by_label_contains("Rotary on").is_some(), "the rotary chip shows");
    let after = get_within(&chips, "Top bar", "Home").rect();
    assert_eq!(before, after, "Home moved when the chips came");
}

// ---- B4: work position in the status bar ----

fn placed() -> MachineState {
    let mut m = machine("Idle");
    m.status.wpos = [50.0, 0.0, 4.984];
    m.status.mpos = [-190.0, -40.0, -35.016];
    m
}

#[test]
fn status_bar_shows_work_position() {
    let h = harness(Tab::Control, status(&placed()));
    let bar = h.state().layout_rects().status_bar.expand(0.5);
    for label in ["WPos", "50.000 0.000 4.984", "MPos", "-190.000 -40.000 -35.016"] {
        let n = h.query_by_label(label).unwrap_or_else(|| panic!("no {label:?} in the window"));
        assert!(bar.contains_rect(n.rect()), "{label} {:?} is in the status bar {bar:?}", n.rect());
    }
    let (w, mp) = (rect_of(&h, "50.000 0.000 4.984"), rect_of(&h, "-190.000 -40.000 -35.016"));
    assert!(w.max.x < mp.min.x, "WPos {w:?} comes before MPos {mp:?}");
}

#[test]
fn hidden_panel_still_shows_work_position() {
    let mut h = harness(Tab::Control, status(&placed()));
    h.get_by_label("Hide panel").click();
    h.run_steps(3);
    assert!(h.query_by_label_contains("X work position").is_none(), "the DRO is hidden");
    assert!(h.query_by_label("50.000 0.000 4.984").is_some(), "the status bar still has the work position");
}

// ---- C1, E8a: the safety door ----

const DOOR_TEXT: &str = "Door open – motion and spindle stopped. Close the door, then Resume.";

fn door(sub: i32) -> MachineState {
    let mut m = machine("Door");
    m.status.substate = Some(sub);
    m
}

#[test]
fn door_open_banner() {
    let h = harness(Tab::Control, status(&door(1)));
    assert!(alerts(&h).contains(&"Safety door open".to_string()), "{:?}", alerts(&h));
    assert!(h.query_by_label(DOOR_TEXT).is_some());
}

#[test]
fn resume_on_only_when_door_closed() {
    let mut h = harness(Tab::Control, status(&door(1)));
    assert_eq!(enabled_in(&h, "Safety door open", "Resume"), Some(false), "door open: Resume is off");
    click_in(&mut h, "Safety door open", "Resume");
    assert!(calls(&h, "cycle_start").is_empty());
    set_status(&mut h, status(&door(0)));
    assert_eq!(enabled_in(&h, "Safety door closed", "Resume"), Some(true), "Door:0: Resume is on");
    click_in(&mut h, "Safety door closed", "Resume");
    assert_eq!(calls(&h, "cycle_start"), vec![json!({})]);
}

#[test]
fn door_pill_reads_door_open() {
    for m in [door(1), machine("Door:1"), door(2)] {
        let h = harness(Tab::Control, status(&m));
        assert_eq!(pill(&h), "Door open", "{}", m.status.state);
    }
    let h = harness(Tab::Control, status(&door(0)));
    assert_eq!(pill(&h), "Door closed");
}

// ---- C4: rejected line ----

#[test]
fn rejected_line_top_button_says_skip_line() {
    let mut m = running();
    m.job.state = JobState::Paused;
    m.status.state = "Idle".into();
    m.job.pause_reason = Some(PauseReason::Error { code: 25, line: 4, text: "Repeated word".into() });
    let mut h = harness(Tab::Control, status(&m));
    assert_eq!(enabled_in(&h, "Top bar", "Resume"), None, "no Resume in the top bar");
    assert_eq!(enabled_in(&h, "Top bar", "Skip line…"), Some(true));
    get_within(&h, "Top bar", "Skip line…").click();
    h.run_steps(3);
    assert!(calls(&h, "job_resume").is_empty(), "the first click only asks");
    assert!(h.query_by_label_contains("answer \"Yes, skip it\" in the program card").is_some(), "it says where the question is");
}

// ---- C5: errors and alarms in notices ----

const ERROR_NEXT: &str = "That action did not finish. Check the machine and the cause, then try again.";

#[test]
fn error_banner_has_action_line() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    patch_config(&mut h, json!({ "toast_mode": "off" }));
    h.state().be.shared.lock().unwrap().toast("Probe failed: no contact", true);
    h.run_steps(2);
    assert!(alerts(&h).contains(&"Error".to_string()), "{:?}", alerts(&h));
    assert!(h.query_by_label(ERROR_NEXT).is_some(), "the banner says what it means and what to do");
}

/// An error notice in the list only (its pop-up already gone).
fn notice(h: &mut H, text: &str) {
    {
        let mut s = h.state().be.shared.lock().unwrap();
        s.toast(text, true);
        s.toasts.clear();
    }
    h.run_steps(3);
}

fn open_notices(h: &mut H) {
    h.get_by_label_contains("Notifications,").click();
    h.run_steps(3);
}

#[test]
fn old_alarm_notice_marked_cleared() {
    // In the alarm: the notice says what to do, and is not cleared.
    let mut h = harness(Tab::Control, status(&alarm(1, "Hard limit")));
    notice(&mut h, "Alarm 1: Hard limit");
    open_notices(&mut h);
    assert!(h.query_all_by_label("Alarm 1: Hard limit").next().is_some());
    assert!(h.query_by_label("cleared").is_none(), "alarm 1 is still on");
    assert!(h.query_by_label("Motion stopped. A limit was hit. Unlock, then jog away from the limit slowly before you do anything else.").is_some(), "consequence and action");
    // The alarm is over: the same notice reads cleared.
    set_status(&mut h, status(&machine("Idle")));
    assert!(h.query_by_label("cleared").is_some(), "the old alarm reads cleared");
    // Errors get their next step in the list too.
    notice(&mut h, "Probe failed: no contact");
    assert!(h.query_by_label(ERROR_NEXT).is_some());
}

// ---- C6: check and sleep ----

#[test]
fn check_pill_explains_and_offers_exit() {
    let mut h = harness(Tab::Control, status(&machine("Check")));
    assert_eq!(pill(&h), "Check mode – nothing moves");
    click_in(&mut h, "Check mode", "Leave check mode");
    assert_eq!(calls(&h, "console_send"), vec![json!({ "line": "$C" })]);
    // While a checked job runs, leaving would end it mid-way.
    let mut m = running();
    m.status.state = "Check".into();
    set_status(&mut h, status(&m));
    assert_eq!(enabled_in(&h, "Check mode", "Leave check mode"), Some(false));
}

#[test]
fn sleep_pill_offers_reset() {
    let mut h = harness(Tab::Control, status(&machine("Sleep")));
    // Plan card F1: 'Sleep wording "reset, then home (or unlock)"'; this
    // machine homes ($22=1).
    assert_eq!(pill(&h), "Sleep – reset, then home");
    click_in(&mut h, "Controller asleep", "Reset");
    assert_eq!(calls(&h, "soft_reset"), vec![json!({})]);
}

// ---- E9: idle is neutral ----

#[test]
fn idle_pill_and_rail_are_neutral() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    assert_eq!(pill(&h), "Idle");
    assert_eq!(h.state().rail_color(), T.dim, "Idle is grey");
    let mut done = machine("Idle");
    done.job.state = JobState::Completed;
    set_status(&mut h, status(&done));
    assert_eq!(h.state().rail_color(), T.dim, "Idle after a job is grey too");
    set_status(&mut h, status(&running()));
    assert_eq!(h.state().rail_color(), T.accent, "a running job keeps its colour");
}

// ---- F1: approval with two requests ----

fn jog_request(id: u64) -> Value {
    json!({ "id": id, "op": "jog", "summary": "jog X+10", "args": { "x": 10.0 }, "age_s": 1.0, "state": "pending" })
}

#[test]
fn deny_all_sits_next_to_deny() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    let mut st = status(&machine("Idle"));
    st["approvals"] = json!([jog_request(1), jog_request(2)]);
    set_status(&mut h, st);
    let x = |l: &str| rect_of(&h, l).min.x;
    let (deny, all, allow) = (x("Deny"), x("Deny all"), x("Allow"));
    assert!(deny < all && all < allow, "Deny {deny} < Deny all {all} < Allow {allow}");
}

// ---- F2: the connection pill opens a menu ----

#[test]
fn connection_pill_has_menu_caret() {
    let h = harness(Tab::Control, status(&machine("Idle")));
    let n = h.get_by_label_contains("127.0.0.1:23");
    assert_eq!(n.accesskit_node().role(), Role::Button);
    assert_eq!(n.accesskit_node().has_popup(), Some(HasPopup::Menu), "the pill says it opens a menu");
}

// ---- F3: no tip that repeats the empty program card ----

#[test]
fn no_tip_banner_when_empty_card_visible() {
    let h = harness(Tab::Control, status(&machine("Idle")));
    assert!(h.query_by_label("No program loaded").is_some(), "the empty card shows");
    assert!(!alerts(&h).contains(&"Tip".to_string()), "no tip repeats it: {:?}", alerts(&h));
    // Other tips still come.
    let h = harness(Tab::Control, status(&unlocked(false)));
    assert!(alerts(&h).contains(&"Tip".to_string()), "{:?}", alerts(&h));
    assert!(h.query_by_label_contains("The machine is not homed.").is_some());
}


// ---- A6 through the program card and the Go to block ----
// These two need one hook each in files of other streams (`run_gate` in
// `src/app/job.rs`, the Go to block in `src/app/control.rs`).

#[test]
fn run_is_off_until_home_or_override() {
    let mut h = job_window(&alarm(3, "Reset while in motion"));
    set_status(&mut h, with_file(&unlocked(false)));
    assert_eq!(enabled_in(&h, "Program panel", "Run"), Some(false), "Run waits for a homing");
    // Owner decision 2026-12-16 locks Outline too, for the same reason, so
    // the Run line names both (`outline_shares_run_reason`).
    assert!(h.query_by_label_contains("Run and Outline are off: home first").is_some(), "Run says why");
    node_in(&h, "Program panel", "Run").expect("Run").click();
    h.run_steps(2);
    chord(&mut h, egui::Modifiers::SHIFT, egui::Key::Enter);
    assert!(calls(&h, "job_run").is_empty(), "no run while the position is not trusted");
    // The person checked the machine: Run is one click away again.
    h.get_by_label("I checked – run anyway").click();
    h.run_steps(2);
    assert_eq!(enabled_in(&h, "Program panel", "Run"), Some(true));
    node_in(&h, "Program panel", "Run").expect("Run").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "job_run"), vec![json!({ "start_line": null })]);
}

#[test]
fn go_to_xy_off_while_not_trusted() {
    // Alarm 2 leaves the board's homed flag on: only the mark knows.
    let mut h = harness(Tab::Control, status(&alarm(2, "Soft limit")));
    set_status(&mut h, status(&unlocked(true)));
    // Go to sits below the jog pad, and Park and the corners in its Go to…
    // panel (UI plan B1, B2): bring them into view as a person would.
    reveal(&mut h, "Go to…");
    h.get_by_label("Go to…").click();
    h.run_steps(2);
    reveal(&mut h, "Back left");
    assert_eq!(enabled_in(&h, "Machine panel", "Go to XY0"), Some(false), "Go to XY0 follows the corners");
    assert_eq!(enabled_in(&h, "Machine panel", "Back left"), Some(false), "corners");
    assert_eq!(enabled_in(&h, "Machine panel", "Go to Z0"), Some(true), "straight up or down stays");
    h.get_by_label("Go to XY0").click();
    h.run_steps(2);
    assert!(calls(&h, "goto_zero").is_empty());
    h.get_by_label("I checked – run anyway").click();
    h.run_steps(2);
    assert_eq!(enabled_in(&h, "Machine panel", "Go to XY0"), Some(true), "the override opens it again");
}

/// The new state words, at the narrowest wide layout with every chip on:
/// nothing in the top bar sits on anything else, and Stop now works.
#[test]
fn new_state_words_fit_the_compact_top_bar() {
    // Each case: the states the window sees, in order.
    let cases = [vec![alarm(3, "Reset while in motion"), unlocked(false)], vec![machine("Check")], vec![machine("Sleep")], vec![inches()], vec![door(1)]];
    for (i, states) in cases.iter().enumerate() {
        let mut cfg = test_config();
        cfg.rotary.enabled = true;
        let chips = |m: &MachineState| {
            let mut st = status(m);
            st["policy"]["agent_confirm_motion"] = json!(false);
            st
        };
        let mut h = harness_with_config(Tab::Control, chips(&states[0]), 900.0, 768.0, cfg);
        for m in &states[1..] {
            set_status(&mut h, chips(m));
        }
        h.run_steps(2);
        let bar = rect_of(&h, "Top bar").expand(0.5);
        let shown: Vec<(String, egui::Rect)> = h
            .query_all_by_role(Role::Button)
            .chain(h.query_all_by_role(Role::Status))
            .map(|n| (n.accesskit_node().label().unwrap_or_default().to_string(), n.rect()))
            .filter(|(_, r)| bar.contains_rect(*r))
            .collect();
        for (a, ra) in &shown {
            for (b, rb) in &shown {
                assert!(a == b || !ra.intersect(*rb).is_positive(), "case {i} ({}): {a} {ra:?} overlaps {b} {rb:?}", pill(&h));
            }
        }
        get_within(&h, "Top bar", "Stop now").click();
        h.run_steps(2);
        assert_eq!(calls(&h, "soft_reset"), vec![json!({})], "case {i}");
    }
}
