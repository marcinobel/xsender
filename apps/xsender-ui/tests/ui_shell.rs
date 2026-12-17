//! Window shell: the safety cluster in every layout and tab, the state pill
//! and rail, the alert banner, pop-up placement, the agent approval dialog,
//! file drop, the collapsed panel rail, the narrow Console tab, the daemon
//! card and the window title.

mod common;
use common::*;
use egui::accesskit::Role;
use egui::Key;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{json, Value};
use xsender_core::state::{AlarmInfo, ConnState, JobState, MachineState, PauseReason};
use xsender_ui::app::{Tab, APPROVAL_ARM};
use xsender_ui::theme::T;
use xsender_ui::viewport::VIEW_NAME;

const SAFETY: [&str; 3] = ["Hold", "Stop job", "Stop now"];

fn running() -> MachineState {
    let mut m = machine("Run");
    m.job.state = JobState::Running;
    m.job.total_lines = 200;
    m.job.current_line = 124;
    m.job.remaining_seconds = Some(190.0);
    m
}

#[test]
fn safety_cluster_sits_in_the_action_bar_in_the_narrow_layout() {
    let h = harness_sized(Tab::Control, status(&running()), 800.0, 900.0);
    let cards = [("program", rect_of(&h, "Program panel")), ("machine", rect_of(&h, "Machine panel"))];
    let bar = h.state().layout_rects().action_bar;
    for label in SAFETY {
        let r = rect_of(&h, label);
        assert!(bar.expand(0.5).contains_rect(r), "{label} {r:?} is in the action bar {bar:?}");
        for (card, c) in cards {
            assert!(!r.intersects(c), "{label} {r:?} overlaps the {card} card {c:?}");
        }
    }
}

#[test]
fn safety_cluster_is_in_the_top_bar_on_every_tab() {
    for tab in Tab::ALL {
        let h = harness(tab, status(&running()));
        let bar = h.state().layout_rects().top_bar;
        for label in SAFETY {
            // Info lists a "Hold" input pin too; take the top bar's button.
            let r = get_within(&h, "Top bar", label).rect();
            assert!(bar.expand(0.5).contains_rect(r), "{tab:?}: {label} {r:?} outside the top bar");
        }
    }
}

#[test]
fn tab_order_follows_the_safety_cluster_left_to_right() {
    let mut h = harness(Tab::Control, status(&running()));
    let xs: Vec<f32> = SAFETY.iter().map(|l| rect_of(&h, l).min.x).collect();
    assert!(xs[0] < xs[1] && xs[1] < xs[2], "Hold, Stop job, Stop now from left to right: {xs:?}");
    h.get_by_label("Hold").focus();
    h.run_steps(1);
    h.key_press(Key::Tab);
    h.run_steps(2);
    assert!(h.get_by_label("Stop job").is_focused(), "Tab goes from Hold to Stop job");
    h.key_press(Key::Tab);
    h.run_steps(2);
    assert!(h.get_by_label("Stop now").is_focused(), "then to Stop now");
}

#[test]
fn hold_and_stops_call_the_right_operations() {
    let mut h = harness(Tab::Control, status(&running()));
    for (label, op) in [("Hold", "feed_hold"), ("Stop job", "job_stop"), ("Stop now", "soft_reset")] {
        h.get_by_label(label).click();
        h.run_steps(2);
        assert_eq!(calls(&h, op), vec![json!({})], "{label}");
    }
    // At rest Stop job is gone. Hold stays enabled: a feed hold is always
    // safe, also between a move starting and the next status report (UX-09).
    set_status(&mut h, status(&machine("Idle")));
    assert!(!h.get_by_label("Hold").accesskit_node().is_disabled());
    h.get_by_label("Hold").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "feed_hold").len(), 2);
    assert!(h.query_by_label("Stop job").is_none());
    h.get_by_label("Stop now");
    // Disconnected: Hold is off.
    let mut off = machine("Idle");
    off.connection.state = ConnState::Disconnected;
    set_status(&mut h, status(&off));
    assert!(h.get_by_label("Hold").accesskit_node().is_disabled());
}

/// Every controller state and job state the window can meet while
/// connected: (name, machine).
fn every_machine_state() -> Vec<(String, MachineState)> {
    let mut out: Vec<(String, MachineState)> = ["Idle", "Run", "Hold:0", "Jog", "Home", "Check", "Sleep", "Tool", "Door:1", "Door:0", ""]
        .into_iter()
        .map(|st| (format!("controller {st:?}"), machine(st)))
        .collect();
    let mut alarm = machine("Alarm");
    alarm.alarm = Some(AlarmInfo { code: 2, title: "Soft limit".into(), help: String::new() });
    out.push(("Alarm".into(), alarm.clone()));
    alarm.job.state = JobState::Running;
    out.push(("Alarm during a job".into(), alarm));
    out.push(("a running job".into(), running()));
    let mut held = running();
    held.status.state = "Hold:0".into();
    out.push(("a held job".into(), held));
    for (name, reason, st) in [
        ("paused job", PauseReason::User, "Hold:0"),
        ("tool-change pause", PauseReason::ToolChange { tool: 2, line: 9 }, "Idle"),
        ("error pause", PauseReason::Error { code: 25, line: 4, text: "Repeated word".into() }, "Idle"),
    ] {
        let mut m = running();
        m.job.state = JobState::Paused;
        m.job.pause_reason = Some(reason);
        m.status.state = st.into();
        out.push((name.into(), m));
    }
    let mut stopping = running();
    stopping.job.state = JobState::Stopping;
    out.push(("a stopping job".into(), stopping));
    out
}

/// Every chip the top bar can show on: rotary mode, "Agents may move" and
/// the spindle badge.
fn with_every_chip(m: &MachineState) -> (Value, xsender_core::config::Config) {
    let mut m = m.clone();
    m.status.accessories.spindle_cw = true;
    m.status.spindle_rpm = 18000.0;
    let mut st = status(&m);
    st["policy"]["agent_confirm_motion"] = json!(false);
    let mut cfg = test_config();
    cfg.rotary.enabled = true;
    (st, cfg)
}

#[test]
fn stop_now_stays_in_the_window_at_mid_widths_with_every_chip_on() {
    // The wide layout starts at 900 px; the right group (state pill,
    // safety cluster, bell) gets its room first, the rest gives way.
    for (w, hh) in [(900.0, 768.0), (1024.0, 768.0), (1180.0, 800.0), (1280.0, 800.0)] {
        for (name, m) in every_machine_state() {
            let (st, cfg) = with_every_chip(&m);
            let mut h = harness_with_config(Tab::Control, st, w, hh, cfg);
            h.run_steps(2);
            for chip in ["Rotary on", "Agents may move"] {
                assert!(h.query_by_label_contains(chip).is_some() || h.query_by_label_contains("modes on").is_some(), "{w}, {name}: the {chip} chip (or the folded chip) shows");
            }
            live_button(&h, "Top bar", "Stop now");
            // Every top-bar button and the state pill (a status, UX N-L3)
            // is inside the window and on its own: nothing is drawn over
            // the safety buttons, or under them.
            let window = h.ctx.content_rect();
            let bar = rect_of(&h, "Top bar").expand(0.5);
            let buttons: Vec<(String, egui::Rect)> = h
                .query_all_by_role(Role::Button)
                .chain(h.query_all_by_role(Role::Status))
                .map(|n| (n.accesskit_node().label().unwrap_or_default().to_string(), n.rect()))
                .filter(|(_, r)| bar.contains_rect(*r) || (r.intersects(bar) && r.height() < 60.0))
                .collect();
            h.get_by_label_contains("Notifications");
            for (label, r) in &buttons {
                assert!(window.contains_rect(*r), "{w}, {name}: {label} {r:?} is inside the window");
                for (other, o) in &buttons {
                    if label != other {
                        assert!(!r.intersect(*o).is_positive(), "{w}, {name}: {label} {r:?} overlaps {other} {o:?}");
                    }
                }
            }
            get_within(&h, "Top bar", "Stop now").click();
            h.run_steps(2);
            assert_eq!(calls(&h, "soft_reset"), vec![json!({})], "{w}, {name}: Stop now works");
        }
    }
}

#[test]
fn hold_keeps_its_slot_in_every_state() {
    // Hold (or Resume / Continue job) and Stop now never move, and Stop
    // job always has its own slot: reaching for Hold by habit never lands
    // on Stop job when a job starts (UX-M1).
    for (w, hh, bar) in [(1600.0, 1000.0, "Top bar"), (1024.0, 768.0, "Top bar"), (800.0, 900.0, "Safety actions")] {
        let mut first: Option<egui::Rect> = None;
        let mut stop_job: Option<egui::Rect> = None;
        let mut stop_now: Option<egui::Rect> = None;
        for (name, m) in every_machine_state() {
            let (st, cfg) = with_every_chip(&m);
            let mut h = harness_with_config(Tab::Control, st, w, hh, cfg);
            h.run_steps(2);
            // UI plan C4: the top-bar button reads "Skip line…" for a
            // rejected-line pause, same action – in the same slot.
            let lead = ["Hold", "Resume", "Continue job", "Skip line…"]
                .iter()
                .find_map(|l| h.query_all_by_label(l).find(|n| rect_of(&h, bar).contains_rect(n.rect())).map(|n| n.rect()))
                .unwrap_or_else(|| panic!("{w}, {name}: no Hold, Resume, Continue job or Skip line… in {bar}"));
            let now = get_within(&h, bar, "Stop now").rect();
            assert_eq!(*first.get_or_insert(lead), lead, "{w}, {name}: the first slot moved");
            assert_eq!(*stop_now.get_or_insert(now), now, "{w}, {name}: Stop now moved");
            if let Some(job) = h.query_all_by_label("Stop job").find(|n| rect_of(&h, bar).contains_rect(n.rect())).map(|n| n.rect()) {
                assert_eq!(*stop_job.get_or_insert(job), job, "{w}, {name}: Stop job moved");
                assert!(!job.intersects(lead), "{w}, {name}: Stop job sits on the first slot");
            }
        }
        let (lead, job) = (first.unwrap(), stop_job.expect("a job state shows Stop job"));
        assert!(job.min.x - lead.max.x >= 12.0 - 0.5, "{w}: 12 px between the first slot and Stop job");
    }
}

#[test]
fn stop_now_is_a_live_button_in_every_machine_state() {
    for (w, hh, bar) in [(1600.0, 1000.0, "Top bar"), (800.0, 900.0, "Safety actions")] {
        for (name, m) in every_machine_state() {
            let mut h = harness_sized(Tab::Control, status(&m), w, hh);
            live_button(&h, bar, "Stop now");
            get_within(&h, bar, "Stop now").click();
            h.run_steps(2);
            assert_eq!(calls(&h, "soft_reset"), vec![json!({})], "{w}×{hh}, {name}: one click, one soft reset");
        }
    }
    // Disconnected there is nothing to reset: Stop now is off and says why.
    let mut off = running();
    off.connection.state = ConnState::Disconnected;
    let mut h = harness(Tab::Control, status(&off));
    assert!(get_within(&h, "Top bar", "Stop now").accesskit_node().is_disabled());
    get_within(&h, "Top bar", "Stop now").click();
    h.run_steps(2);
    assert!(calls(&h, "soft_reset").is_empty());
}

#[test]
fn hold_and_stop_job_keep_a_12_px_gap() {
    let h = harness(Tab::Control, status(&running()));
    let hold = get_within(&h, "Top bar", "Hold").rect();
    let stop = get_within(&h, "Top bar", "Stop job").rect();
    assert!(stop.min.x - hold.max.x >= 12.0 - 0.5, "Hold {hold:?} and Stop job {stop:?} are closer than 12 px (UX-08)");
}

#[test]
fn top_bar_resume_resumes_a_paused_job() {
    let mut m = running();
    m.job.state = JobState::Paused;
    m.status.state = "Hold:0".into();
    m.job.pause_reason = Some(PauseReason::User);
    let mut h = harness(Tab::Control, status(&m));
    h.get_by_label("Resume").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "job_resume").len(), 1);
    assert!(calls(&h, "cycle_start").is_empty(), "a paused job resumes through the job, not cycle start");
}

#[test]
fn tool_change_pause_reads_in_the_pill_rail_and_title() {
    let mut m = running();
    m.job.state = JobState::Paused;
    m.status.state = "Idle".into();
    m.job.pause_reason = Some(PauseReason::ToolChange { tool: 2, line: 40 });
    let mut st = status(&m);
    st["file"] = json!({ "name": "sign.nc", "revision": 3 });
    let h = harness(Tab::Control, st);
    h.get_by_role_and_label(Role::Status, "Paused · tool change T2");
    assert_eq!(h.state().rail_color(), T.warn);
    assert_eq!(h.state().title(), "sign.nc – Paused · tool change T2 – xsender");
}

#[test]
fn rail_follows_the_state() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    // UI plan E9 (owner decision Q3): "Grey pill and rail for Idle".
    assert_eq!(h.state().rail_color(), T.dim);
    set_status(&mut h, status(&running()));
    // The pill reads (and announces) the state word only; the percent is in
    // the chip next to it, once (VD-17, UX-L3).
    h.get_by_role_and_label(Role::Status, "Running");
    assert!(h.query_by_role_and_label(Role::Status, "Running 62 %").is_none());
    h.get_by_label("62 % · 00:03:10 left");
    assert_eq!(h.state().rail_color(), T.accent);
    set_status(&mut h, status(&machine("Alarm")));
    assert_eq!(h.state().rail_color(), T.err);
}

#[test]
fn alarm_banner_offers_the_one_right_action() {
    let mut m = machine("Alarm");
    m.alarm = Some(AlarmInfo { code: 11, title: "Homing required".into(), help: String::new() });
    let mut h = harness(Tab::Control, status(&m));
    h.get_by_role_and_label(Role::Alert, "Alarm 11 – Homing required");
    assert!(h.query_by_label("Unlock").is_none());
    h.get_by_label("Home now").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "home"), vec![json!({})], "home all axes");
    // An alarm while a job is still being sent: Home waits (L4).
    let mut busy = m.clone();
    busy.job.state = JobState::Running;
    set_status(&mut h, status(&busy));
    assert!(h.get_by_label("Home now").accesskit_node().is_disabled());
    clear(&h);
    h.get_by_label("Home now").click();
    h.run_steps(2);
    assert!(calls(&h, "home").is_empty(), "no Home now during a job");
    // An alarm homing does not clear: Unlock.
    m.alarm = Some(AlarmInfo { code: 5, title: "Probe fail: no contact".into(), help: String::new() });
    set_status(&mut h, status(&m));
    assert!(h.query_by_label("Home now").is_none());
    h.get_by_label("Unlock").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "unlock"), vec![json!({})]);
    // Details opens the Info tab.
    h.get_by_label("Details").click();
    h.run_steps(2);
    assert_eq!(h.state().tab(), Tab::Info);
}

#[test]
fn a_reset_in_motion_says_to_home_and_keeps_saying_it() {
    // Stop now during a move gives alarm 3: the position may be lost. The
    // banner shows the controller's text and offers Home, not a bare
    // Unlock (UX-M4); the top bar's Home agrees (L-8).
    let mut m = machine("Alarm");
    m.alarm = Some(AlarmInfo { code: 3, title: "Reset while in motion".into(), help: "The controller was reset during a move, so position may be lost. Re-home to be safe.".into() });
    let mut h = harness(Tab::Control, status(&m));
    h.get_by_role_and_label(Role::Alert, "Alarm 3 – Reset while in motion");
    h.get_by_label("The controller was reset during a move, so position may be lost. Re-home to be safe.");
    assert!(h.query_by_label("Unlock").is_none(), "Unlock is not the one next step");
    h.get_by_label("Home now").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "home"), vec![json!({})]);
    assert!(!get_within(&h, "Top bar", "Home").accesskit_node().is_disabled());
    // Unlocked another way (console $X): the follow-up stays until it homes.
    let mut idle = machine("Idle");
    idle.status.homed = false;
    set_status(&mut h, status(&idle));
    h.get_by_role_and_label(Role::Alert, "After alarm 3");
    h.get_by_label("The reset stopped a move, so the position may be lost. Home before running.");
    // Plan card F1 (`docs/ui-plan-2026-12-16.md` 8a): "The mark clears
    // only on proof of a full homing: core keeps a counter of completed full
    // homings ... the window clears when it goes up." The homing shows as
    // the Home state and the daemon's count going up.
    set_status(&mut h, status(&machine("Home")));
    let mut homed = machine("Idle");
    homed.full_homings = 1;
    set_status(&mut h, status(&homed));
    assert!(h.query_by_label("After alarm 3").is_none(), "homing ends the follow-up");

    // A hard limit: the top bar's Home and the Home key wait for Unlock.
    let mut m = machine("Alarm");
    m.alarm = Some(AlarmInfo { code: 1, title: "Hard limit triggered".into(), help: String::new() });
    let mut h = harness(Tab::Control, status(&m));
    assert!(get_within(&h, "Top bar", "Home").accesskit_node().is_disabled(), "Home does not clear a hard limit");
    chord(&mut h, egui::Modifiers::CTRL | egui::Modifiers::ALT, Key::H);
    assert!(calls(&h, "home").is_empty());
    // Homing switched off ($22=0): homing cannot clear alarm 3 either.
    let mut m = machine("Alarm");
    m.settings.insert(22, "0".into());
    m.alarm = Some(AlarmInfo { code: 3, title: "Reset while in motion".into(), help: String::new() });
    let h = harness(Tab::Control, status(&m));
    h.get_by_label("Unlock");
    assert!(h.query_by_label("Home now").is_none());
}

#[test]
fn errors_reach_the_banner_when_pop_ups_are_off() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    patch_config(&mut h, json!({ "toast_mode": "off" }));
    h.state().be.shared.lock().unwrap().toast("Probe failed: no contact", true);
    h.run_steps(2);
    assert!(h.state().be.shared.lock().unwrap().toasts.is_empty(), "no pop-up");
    h.get_by_role_and_label(Role::Alert, "Error");
    h.get_by_label("Probe failed: no contact");
    h.get_by_label("Dismiss").click();
    h.run_steps(2);
    assert!(h.query_by_label("Probe failed: no contact").is_none());
}

#[test]
fn connection_lost_during_a_job_offers_reconnect() {
    let mut h = harness(Tab::Control, status(&running()));
    let mut m = running();
    m.connection.state = ConnState::Disconnected;
    set_status(&mut h, status(&m));
    h.get_by_role_and_label(Role::Alert, "Connection lost during a job");
    h.get_by_label("Reconnect").click();
    h.run_steps(2);
    assert_eq!(last(&h, "connect"), json!({ "tcp": "127.0.0.1:23" }));
}

#[test]
fn a_tip_shows_once_and_can_be_dismissed() {
    // UI plan F3: "Tip: No program loaded" is not shown when the program
    // card shows its empty state, so the not-homed tip stands in for it.
    let mut m = machine("Idle");
    m.status.homed = false;
    let mut h = harness(Tab::Control, status(&m));
    h.get_by_role_and_label(Role::Alert, "Tip");
    h.get_by_label("The machine is not homed. Positions and limits are only right after homing.");
    h.get_by_label("Got it").click();
    h.run_steps(2);
    assert!(h.query_by_role_and_label(Role::Alert, "Tip").is_none());
}

#[test]
fn toasts_sit_below_the_view_toolbar() {
    for (w, hh) in [(1600.0, 1000.0), (1000.0, 800.0)] {
        let mut h = harness_sized(Tab::Control, status(&machine("Idle")), w, hh);
        {
            let mut s = h.state().be.shared.lock().unwrap();
            s.toast("Program loaded", false);
            s.toast("Probe failed", true);
        }
        h.run_steps(3);
        let toasts = rect_of(&h, "Pop-up notifications");
        let bar = rect_of(&h, "View toolbar");
        assert!(!toasts.intersects(bar), "{w}×{hh}: toasts {toasts:?} overlap the toolbar {bar:?}");
        for card in ["Program panel", "Machine panel"] {
            let c = rect_of(&h, card);
            assert!(!toasts.intersects(c), "{w}×{hh}: toasts {toasts:?} overlap {card} {c:?}");
        }
        h.get_by_label("Error:");
        h.get_by_label("Info:");
    }
}

fn with_approvals(m: &MachineState, list: Value) -> Value {
    let mut st = status(m);
    st["approvals"] = list;
    st
}

fn jog_request(id: u64) -> Value {
    json!({ "id": id, "op": "jog", "summary": "jog X+10", "args": { "x": 10.0 }, "age_s": 1.0, "state": "pending" })
}

#[test]
fn approval_focuses_deny_and_arms_allow_after_a_moment() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    set_status(&mut h, with_approvals(&machine("Idle"), json!([jog_request(5)])));
    h.get_by_role_and_label(Role::AlertDialog, "Agent wants to move the machine");
    assert!(h.get_by_label("Deny").is_focused(), "Deny has the focus when it opens");
    assert!(h.state().viewport().preview_drawn, "ghost target in the view");
    // Too early: nothing happens.
    h.get_by_label("Allow").click();
    h.run_steps(2);
    assert!(calls(&h, "approve").is_empty(), "Allow before the arm delay records nothing");
    std::thread::sleep(APPROVAL_ARM + std::time::Duration::from_millis(80));
    h.run_steps(2);
    h.get_by_label("Allow").click();
    h.run_steps(2);
    assert_eq!(last(&h, "approve"), json!({ "id": 5 }));
}

#[test]
fn approval_enter_denies_and_allow_waits_for_a_free_machine() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    set_status(&mut h, with_approvals(&machine("Idle"), json!([jog_request(7), jog_request(8)])));
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(calls(&h, "deny"), vec![json!({ "id": 7 })], "Enter denies once");
    assert!(calls(&h, "job_run").is_empty());
    // Several requests: Deny all.
    h.get_by_label("Deny all").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "deny").len(), 3);
    // A busy machine never gets Allow.
    set_status(&mut h, with_approvals(&running(), json!([jog_request(9)])));
    std::thread::sleep(APPROVAL_ARM + std::time::Duration::from_millis(80));
    h.run_steps(2);
    assert!(h.get_by_label("Allow").accesskit_node().is_disabled());
    h.key_press_modifiers(egui::Modifiers::SHIFT, Key::Enter);
    h.run_steps(2);
    assert!(calls(&h, "approve").is_empty());
    assert!(calls(&h, "job_run").is_empty(), "Shift+Enter in the dialog never runs the job");
}

#[derive(Debug)]
struct Dropped(std::path::PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        Ok(vec![])
    }
}

#[test]
fn dropping_a_file_loads_it_unless_a_job_runs() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    h.input_mut().dropped_files.push(std::sync::Arc::new(Dropped("/jobs/sign.nc".into())));
    h.run_steps(2);
    assert_eq!(last(&h, "file_load"), json!({ "path": "/jobs/sign.nc" }));
    clear(&h);
    set_status(&mut h, status(&running()));
    h.input_mut().dropped_files.push(std::sync::Arc::new(Dropped("/jobs/box.nc".into())));
    // One more frame: a new pop-up stack is sized before it shows.
    h.run_steps(3);
    assert!(calls(&h, "file_load").is_empty(), "refused while a job runs");
    h.get_by_label("Stop the job before opening another program");
}

#[test]
fn collapsed_panel_is_an_icon_rail_with_one_click_tabs() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    h.get_by_label("Hide panel").click();
    h.run_steps(3);
    h.get_by_label("Show panel");
    h.get_by_label("Open Probe").click();
    h.run_steps(3);
    assert_eq!(h.state().tab(), Tab::Probe);
    h.get_by_role_and_label(Role::Tab, "Probe");
}

#[test]
fn narrow_layout_has_a_console_tab_and_a_pop_out_button() {
    let mut h = harness_sized(Tab::Control, status(&machine("Idle")), 800.0, 900.0);
    h.get_by_role_and_label(Role::Tab, "Console").click();
    h.run_steps(3);
    assert_eq!(h.state().tab(), Tab::Console);
    h.get_by_role_and_label(Role::TextInput, "Console command");
    // Pop out sits in the tab (the view toolbar has no Console button in
    // this layout: it wrapped onto a row of its own, VD-10).
    assert!(h.query_by_role_and_label(Role::Button, "Console").is_none());
    h.get_by_role_and_label(Role::Button, "Pop out").click();
    h.run_steps(3);
    assert!(h.state().console_popout(), "the console has its own window");
    assert!(h.query_by_role_and_label(Role::Tab, "Console").is_some());
}

#[test]
fn viewport_is_named_and_not_a_tab_stop() {
    let h = harness(Tab::Control, status(&machine("Idle")));
    let focusable = |label: &str, role: Role| h.get_by_role_and_label(role, label).accesskit_node().data().supports_action(egui::accesskit::Action::Focus);
    assert!(focusable("Stop now", Role::Button), "buttons take focus (the check below means something)");
    assert!(!focusable(VIEW_NAME, Role::Canvas), "Tab skips the 3D view");
}

#[test]
fn daemon_card_explains_and_retries() {
    let h = harness(Tab::Control, status(&machine("Idle")));
    h.state().be.shared.lock().unwrap().daemon_error = Some("connect: No such file or directory".into());
    let mut h = h;
    h.run_steps(3);
    h.get_by_role_and_label(Role::Heading, "Waiting for the xsender daemon");
    h.get_by_label("Copy command");
    h.get_by_label("Retry").click();
    h.run_steps(2);
}

#[test]
fn window_title_names_file_and_state() {
    let mut st = status(&machine("Idle"));
    st["file"] = json!({ "name": "box.nc", "revision": 1 });
    let h = harness(Tab::Control, st);
    assert_eq!(h.state().title(), "box.nc – Idle – xsender");
}

#[test]
fn error_copy_is_plain() {
    use xsender_ui::backend::{humanize, op_label};
    assert_eq!(op_label("job_run"), "Run job");
    assert_eq!(op_label("macro_save"), "Macro save");
    assert_eq!(humanize("connect: Connection refused (os error 61)"), "Nothing answered at that address. Check the address and that the machine is on.");
    assert_eq!(humanize("pre-run check failed: X leaves the travel"), "Pre-run check failed.");
    // The advice of a stop that did not work is the message.
    let gone = "the link broke before the machine was seen at rest (write failed: broken pipe); it can still move, so use its emergency button";
    assert_eq!(humanize(gone), "The link broke before the machine was seen at rest (write failed: broken pipe); it can still move, so use its emergency button.");
}

#[test]
fn tool_change_card_sits_below_the_toolbar_and_toasts_clear_it() {
    let mut m = running();
    m.job.state = JobState::Paused;
    m.status.state = "Idle".into();
    m.job.pause_reason = Some(PauseReason::ToolChange { tool: 2, line: 9 });
    for (w, hh) in [(1600.0, 1000.0), (1000.0, 800.0)] {
        let mut h = harness_sized(Tab::Control, status(&machine("Idle")), w, hh);
        {
            let mut s = h.state().be.shared.lock().unwrap();
            s.slots.insert("canned:file_text".into(), json!({ "text": "T2 M6\nG0 X1\n", "revision": 7 }));
            let t = json!({ "active": true, "tool": 2, "line": 9, "steps": ["probe_initial", "manual_location", "change", "probe_new"], "done": [] });
            s.slots.insert("canned:toolchange_status".into(), t.clone());
            s.slots.insert("tc".into(), t);
        }
        let mut st = status(&m);
        st["file"] = json!({ "name": "two-tools.nc", "revision": 7, "info": { "total_lines": 20 } });
        set_status(&mut h, st);
        h.state().be.shared.lock().unwrap().toast("Tool change: insert tool 2", false);
        h.run_steps(3);
        let card = rect_of(&h, "Tool change card");
        let bar = rect_of(&h, "View toolbar");
        let toasts = rect_of(&h, "Pop-up notifications");
        assert_no_overlap(&[("tool change card", card), ("view toolbar", bar), ("toasts", toasts)]);
        assert!(card.min.y >= bar.max.y, "{w}×{hh}: the card {card:?} starts under the toolbar {bar:?}");
        // The card's own buttons stay reachable.
        let hide = get_within(&h, "Tool change card", "Hide steps").rect();
        assert!(!hide.intersects(toasts) && !hide.intersects(bar), "{w}×{hh}: Hide steps {hide:?} is covered");
        // Centred in the view when there is room, not pinned to its top;
        // never past the docked console (it scrolls its steps instead).
        let r = h.state().layout_rects();
        let floor = if r.console.is_positive() { r.console.min.y } else { r.status_bar.min.y };
        assert!(card.max.y <= floor, "{w}×{hh}: the card {card:?} runs past {floor}");
        if floor - bar.max.y > card.height() + 80.0 {
            assert!(card.min.y > bar.max.y + 40.0, "{w}×{hh}: the card {card:?} hugs the toolbar {bar:?}");
        }
    }
}

#[test]
fn shop_floor_shows_the_key_under_each_safety_label() {
    let mut h = harness(Tab::Control, status(&running()));
    let shortcut = |h: &egui_kittest::Harness<'static, xsender_ui::app::App>, label: &str| {
        h.get_by_role_and_label(Role::Button, label).accesskit_node().data().keyboard_shortcut().map(str::to_string)
    };
    for label in SAFETY {
        assert_eq!(shortcut(&h, label), None, "Comfortable has no key hint on {label}");
    }
    patch_config(&mut h, json!({ "ui_density": "shop_floor" }));
    h.run_steps(2);
    assert_eq!(shortcut(&h, "Hold").as_deref(), Some("Ctrl+8"));
    // A bare Escape stops the job only when pressed twice (UX-M2).
    assert_eq!(shortcut(&h, "Stop job").as_deref(), Some("Esc ×2"));
    assert_eq!(shortcut(&h, "Stop now").as_deref(), Some("Ctrl+X"));
    // The buttons still work and keep their plain names.
    h.get_by_role_and_label(Role::Button, "Stop now").click();
    h.run_steps(2);
    assert_eq!(last(&h, "soft_reset"), json!({}));
    // A hint names only a key that would run: unbound or switched-off
    // actions fall through, and with shortcuts off only the deliberate
    // safety chords still count.
    patch_config(&mut h, json!({ "shortcuts": { "hold_toggle": "" }, "shortcuts_disabled": ["job_stop"] }));
    assert_eq!(shortcut(&h, "Hold"), None, "feed_hold has no default chord");
    assert_eq!(shortcut(&h, "Stop job"), None);
    patch_config(&mut h, json!({ "shortcuts": { "feed_hold": "F9" }, "shortcuts_disabled": [], "shortcuts_enabled": false }));
    assert_eq!(shortcut(&h, "Hold").as_deref(), Some("F9"));
    assert_eq!(shortcut(&h, "Stop job"), None, "a bare Escape does not run with shortcuts off");
    assert_eq!(shortcut(&h, "Stop now").as_deref(), Some("Ctrl+X"));
    // Paused: the Resume button names its key.
    patch_config(&mut h, json!({ "shortcuts_enabled": true, "shortcuts": { "hold_toggle": "Ctrl+8" } }));
    let mut m = running();
    m.job.state = JobState::Paused;
    m.status.state = "Hold:0".into();
    set_status(&mut h, status(&m));
    assert_eq!(shortcut(&h, "Resume").as_deref(), Some("Ctrl+8"));
}

#[test]
fn shop_floor_key_hints_fit_in_the_narrow_action_bar() {
    let mut h = harness_sized(Tab::Control, status(&running()), 800.0, 900.0);
    patch_config(&mut h, json!({ "ui_density": "shop_floor" }));
    h.run_steps(2);
    let bar = h.state().layout_rects().action_bar.expand(0.5);
    for label in SAFETY {
        let b = h.get_by_role_and_label(Role::Button, label);
        assert!(b.accesskit_node().data().keyboard_shortcut().is_some(), "{label} has a key hint");
        assert!(bar.contains_rect(b.rect()), "{label} {:?} inside the action bar {bar:?}", b.rect());
    }
}

fn goto_request(id: u64) -> Value {
    json!({ "id": id, "op": "goto", "summary": "goto {\"x\":0,\"y\":0,\"z\":5} (machine at work X48.736, state Idle)", "args": { "x": 0.0, "y": 0.0, "z": 5.0 }, "age_s": 1.0, "state": "pending" })
}

#[test]
fn approval_reads_in_plain_words_and_keeps_the_raw_call_in_details() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    set_status(&mut h, with_approvals(&machine("Idle"), json!([goto_request(3)])));
    h.get_by_role_and_label(Role::AlertDialog, "Agent wants to move the machine");
    h.get_by_label("Action");
    h.get_by_label("Go to");
    // Work coordinates are said out loud.
    h.get_by_label("Target (work, mm)");
    h.get_by_label("From (work, mm)");
    // The agent's raw summary waits behind a collapsed Details.
    let summary = "goto {\"x\":0,\"y\":0,\"z\":5} (machine at work X48.736, state Idle)";
    assert!(h.query_by_label(summary).is_none(), "the raw summary is not the first thing shown");
    h.get_by_label("Details").click();
    h.run_steps(3);
    h.get_by_label(summary);
    // A go-to lifts first: the dialog says the path, and that the distance
    // is a straight line (UX-29).
    h.get_by_label("Path");
    h.get_by_label("Lifts to the safe height, then moves in X and Y, then Z");
    h.get_by_label("Straight-line distance");
}

#[test]
fn the_keyboard_never_allows_an_agent_request() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    set_status(&mut h, with_approvals(&machine("Idle"), json!([jog_request(5)])));
    std::thread::sleep(APPROVAL_ARM + std::time::Duration::from_millis(80));
    h.run_steps(2);
    // Allow is armed and the machine is free, yet Shift+Enter does nothing
    // (UX-12): only a click allows.
    assert!(!h.get_by_label("Allow").accesskit_node().is_disabled());
    h.key_press_modifiers(egui::Modifiers::SHIFT, Key::Enter);
    h.run_steps(2);
    assert!(calls(&h, "approve").is_empty(), "no keyboard Allow");
    assert!(calls(&h, "deny").is_empty(), "Shift+Enter is not Deny either");
    h.get_by_label("Enter denies · Allow needs a click");
    // A click allows.
    h.get_by_label("Allow").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "approve"), vec![json!({ "id": 5 })]);
}

#[test]
fn a_request_that_arrives_while_typing_keeps_the_console_line() {
    // UX-28: someone is typing a console line when an agent asks. The dialog
    // takes the keyboard (Deny has the focus), so their Enter answers with
    // the safe choice; the half-typed line is kept, not sent and not lost.
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    let field = h.get_by_role_and_label(Role::TextInput, "Console command");
    field.focus();
    field.type_text("$G");
    h.run_steps(2);
    set_status(&mut h, with_approvals(&machine("Idle"), json!([jog_request(4)])));
    assert!(h.get_by_label("Deny").is_focused(), "the dialog has the keyboard");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(calls(&h, "deny"), vec![json!({ "id": 4 })], "Enter is the safe answer, once");
    assert!(calls(&h, "approve").is_empty());
    assert!(calls(&h, "console_send").is_empty(), "the line is not sent behind the dialog");
    set_status(&mut h, status(&machine("Idle")));
    assert_eq!(h.get_by_role_and_label(Role::TextInput, "Console command").value().as_deref(), Some("$G"), "the typed line is kept");
}

#[test]
fn disconnect_asks_while_the_machine_moves_without_a_job() {
    // A jog or a home, no job (L2): still a question first, with the words
    // for a moving machine (L3).
    for state in ["Jog", "Home"] {
        let mut h = harness(Tab::Control, status(&machine(state)));
        h.get_by_label_contains("127.0.0.1:23").click();
        h.run_steps(2);
        h.get_by_label("Disconnect").click();
        h.run_steps(3);
        assert!(calls(&h, "disconnect").is_empty(), "{state}: asks first");
        h.get_by_label("Disconnect while the machine moves?");
        h.get_by_label("Keep connected").click();
        h.run_steps(2);
    }
    // A paused job has its own words.
    let mut m = running();
    m.job.state = JobState::Paused;
    m.status.state = "Hold:0".into();
    let mut h = harness(Tab::Control, status(&m));
    h.get_by_label_contains("127.0.0.1:23").click();
    h.run_steps(2);
    h.get_by_label("Disconnect").click();
    h.run_steps(3);
    h.get_by_label("Disconnect from a paused job?");
}

#[test]
fn disconnected_positions_are_dimmed_and_marked_last_known() {
    let mut m = machine("Idle");
    m.status.wpos = [50.0, 0.0, 4.984];
    m.status.mpos = [-190.0, -40.0, -35.016];
    m.connection.state = ConnState::Disconnected;
    let h = harness(Tab::Control, status(&m));
    h.get_by_label("Last known");
    h.get_by_label("X last known work position 50.000 mm");
    h.get_by_label("Z last known machine position -35.016 mm");
    h.get_by_label("MPos (last known)");
    h.get_by_label("Last known machine position -190.000 -40.000 -35.016");
    // Feed and spindle speed are old readings too (UX-L10).
    h.get_by_label_contains("Last known feed");
    h.get_by_label_contains("Last known spindle speed");
    // Connected again: plain names, no badge.
    let h = harness(Tab::Control, status(&machine("Idle")));
    assert!(h.query_by_label("Last known").is_none());
    assert!(h.query_by_label("MPos (last known)").is_none());
    h.get_by_label_contains("X work position 0.000 mm");
}

#[test]
fn a_long_firmware_string_ends_in_an_ellipsis() {
    let mut m = machine("Idle");
    m.connection.firmware = Some(xsender_core::protocol::Firmware::GrblHal);
    m.connection.version = Some("1.1f.20261204-a-rather-long-build-tag-from-the-board-vendor".into());
    let h = harness(Tab::Control, status(&m));
    let full = "tcp://127.0.0.1:23 · GrblHal 1.1f.20261204-a-rather-long-build-tag-from-the-board-vendor";
    let pill = rect_of(&h, full);
    assert!(pill.width() <= 241.0, "the pill {pill:?} keeps its width");
    // (text, elided with "…", right edge) of every painted text.
    let mut texts = vec![];
    fn walk(s: &egui::epaint::Shape, out: &mut Vec<(String, bool, f32)>) {
        match s {
            egui::epaint::Shape::Text(t) => out.push((t.galley.text().to_string(), t.galley.elided, t.visual_bounding_rect().max.x)),
            egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    for c in &h.output().shapes {
        walk(&c.shape, &mut texts);
    }
    let (_, elided, right) = texts.iter().find(|(t, ..)| t == full).cloned().expect("the pill text is painted");
    assert!(elided, "the pill text is cut with an ellipsis");
    assert!(right <= pill.max.x + 0.5, "the pill text ends at {right}, past the pill {pill:?}");
}

#[test]
fn narrow_view_toolbar_keeps_zoom_and_fit_together() {
    let mut st = status(&machine("Idle"));
    st["file"] = json!({ "name": "a-long-program-name.nc", "path": "/tmp/a.nc", "revision": 1, "info": { "total_lines": 10 } });
    let h = harness_sized(Tab::Control, st, 800.0, 900.0);
    let bar = rect_of(&h, "View toolbar");
    let (out, zin, fit) = (rect_of(&h, "Zoom out"), rect_of(&h, "Zoom in"), get_within(&h, "View toolbar", "Fit").rect());
    assert!(bar.contains_rect(out) && bar.contains_rect(zin), "zoom buttons inside the toolbar");
    assert!((out.center().y - zin.center().y).abs() < 1.0, "zoom pair split: {out:?} {zin:?}");
    assert!((zin.center().y - fit.center().y).abs() < 6.0 && fit.min.x > zin.max.x, "Fit {fit:?} not next to Zoom in {zin:?}");
    // It stays in the view column, clear of the program card, in at most two rows.
    let program = rect_of(&h, "Program panel");
    assert!(!bar.intersects(program), "the toolbar {bar:?} covers the program card {program:?}");
    assert!(bar.height() <= 2.0 * 36.0, "the toolbar {bar:?} takes more than two rows");
    // The five views are one picker here.
    h.get_by_role_and_label(Role::ComboBox, "View: 3D");
}


/// After the daemon ended the card gives the warning, not the start-up text.
#[test]
fn the_daemon_card_warns_when_the_daemon_has_ended() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    {
        let mut s = h.state().be.shared.lock().unwrap();
        s.status = None;
        s.daemon_error = Some(xsender_ui::backend::DAEMON_GONE.into());
    }
    h.run_steps(3);
    h.get_by_role_and_label(Role::Heading, "The xsender daemon has ended");
    h.get_by_label_contains("If the machine moves or its spindle turns, use its emergency button");
    assert!(h.query_by_label_contains("starts it by itself").is_none(), "only Retry starts it now");
    assert!(h.query_by_label("Retry").is_some());
    assert!(h.query_by_label_contains("Starting").is_none(), "nothing is starting");
    assert_eq!(h.state().title(), "Not connected – xsender");
    // A Retry that failed adds its reason and keeps the warning.
    h.state().be.shared.lock().unwrap().daemon_error = Some(format!("{} Retry did not work: no such file", xsender_ui::backend::DAEMON_GONE));
    h.run_steps(3);
    h.get_by_role_and_label(Role::Heading, "The xsender daemon has ended");
    h.get_by_label_contains("use its emergency button");
    h.get_by_label_contains("no such file");
}

/// The daemon stops the machine and its spindle before it closes the link.
#[test]
fn the_disconnect_question_says_that_the_machine_is_stopped_first() {
    for (job, state) in [(JobState::Running, "Run"), (JobState::Paused, "Hold:0"), (JobState::None, "Jog")] {
        let mut m = running();
        m.job.state = job;
        m.status.state = state.into();
        let mut h = harness(Tab::Control, status(&m));
        h.get_by_label_contains("127.0.0.1:23").click();
        h.run_steps(2);
        h.get_by_label("Disconnect").click();
        h.run_steps(3);
        h.get_by_label_contains("stops the machine and its spindle first");
    }
}

fn paused_job(reason: PauseReason) -> MachineState {
    let mut m = running();
    m.job.state = JobState::Paused;
    m.status.state = "Hold:0".into();
    m.job.pause_reason = Some(reason);
    m
}

fn request(id: u64, op: &str) -> Value {
    json!({ "id": id, "op": op, "summary": op, "args": {}, "age_s": 1.0, "state": "pending" })
}

/// Waits out the arm delay, then says whether Allow can be clicked.
fn allow_enabled(h: &mut egui_kittest::Harness<'static, xsender_ui::app::App>) -> bool {
    std::thread::sleep(APPROVAL_ARM + std::time::Duration::from_millis(80));
    h.run_steps(2);
    !h.get_by_label("Allow").accesskit_node().is_disabled()
}

/// Seen on the real TTC450: an agent's resume of a job the person paused
/// could never be allowed, because the box asked for a free machine.
#[test]
fn approval_lets_the_person_allow_resuming_a_paused_job() {
    let m = paused_job(PauseReason::User);
    let mut h = harness(Tab::Control, status(&m));
    set_status(&mut h, with_approvals(&m, json!([request(16, "job_resume")])));
    assert!(allow_enabled(&mut h), "Allow is open for a resume of a paused job");
    h.get_by_label("Allow").click();
    h.run_steps(2);
    assert_eq!(last(&h, "approve"), json!({ "id": 16 }));
}

#[test]
fn approval_lets_the_person_allow_cycle_start_in_a_hold() {
    let m = paused_job(PauseReason::ProgramPause { line: 3 });
    let mut h = harness(Tab::Control, status(&m));
    set_status(&mut h, with_approvals(&m, json!([request(17, "cycle_start")])));
    assert!(allow_enabled(&mut h), "Allow is open for cycle start at a program pause");
}

#[test]
fn approval_of_a_move_stays_closed_while_a_job_is_paused() {
    let m = paused_job(PauseReason::User);
    let mut h = harness(Tab::Control, status(&m));
    set_status(&mut h, with_approvals(&m, json!([jog_request(18)])));
    assert!(!allow_enabled(&mut h), "a jog is not allowed in a paused job");
}

#[test]
fn approval_of_a_resume_after_a_rejected_line_stays_closed() {
    let m = paused_job(PauseReason::Error { code: 20, line: 4, text: "unsupported command".into() });
    let mut h = harness(Tab::Control, status(&m));
    set_status(&mut h, with_approvals(&m, json!([request(19, "job_resume")])));
    assert!(!allow_enabled(&mut h), "skipping a rejected line takes the two-step question in the program card");
}

#[test]
fn approval_of_a_resume_at_a_tool_change_waits_for_the_helper() {
    let m = paused_job(PauseReason::ToolChange { tool: 2, line: 6 });
    let mut h = harness(Tab::Control, status(&m));
    set_status(&mut h, with_approvals(&m, json!([request(20, "job_resume"), request(21, "toolchange_continue")])));
    assert!(!allow_enabled(&mut h), "the tool change helper's state is not known: no resume");
}

/// A job at a tool change whose helper has done every step.
fn ready_tool_change(op: &str) -> egui_kittest::Harness<'static, xsender_ui::app::App> {
    let mut m = paused_job(PauseReason::ToolChange { tool: 2, line: 6 });
    m.status.state = "Idle".into();
    let mut h = harness(Tab::Control, status(&m));
    {
        // Run code leaves Z to the person: the helper counts it as `set_z`.
        let t = json!({ "active": true, "tool": 2, "line": 6, "count": 1, "strategy": "code", "steps": ["change"], "done": ["change", "set_z"] });
        let mut s = h.state().be.shared.lock().unwrap();
        s.slots.insert("canned:toolchange_status".into(), t.clone());
        s.slots.insert("tc".into(), t);
    }
    h.run_steps(4);
    set_status(&mut h, with_approvals(&m, json!([request(22, op)])));
    h
}

/// Review of the Allow box: at a tool change the window goes on only with
/// `toolchange_continue`. A plain resume there skips the helper, so the code
/// after the change (Run code) would not run.
#[test]
fn approval_of_a_plain_resume_at_a_ready_tool_change_stays_closed() {
    for op in ["job_resume", "cycle_start"] {
        let mut h = ready_tool_change(op);
        assert!(!allow_enabled(&mut h), "{op}: the window goes on at a tool change only through the helper");
    }
}

#[test]
fn approval_of_continue_at_a_ready_tool_change_opens() {
    let mut h = ready_tool_change("toolchange_continue");
    assert!(allow_enabled(&mut h), "the helper is done: the person can allow Continue");
}
