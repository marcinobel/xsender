//! Hazards H4, H61, H62, H63: what xsender does when the link to the machine ends, is
//! not there, or comes back. On a fake classic Grbl board, which goes on by
//! itself without a link, as a real one does.
mod common;
use common::fake_grbl11::Board;
use common::*;
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use xsender_core::protocol::Firmware;
use xsender_core::state::{ConnState, JobState, PauseReason};
use xsender_core::{Controller, Origin, Service};

const S: Duration = Duration::from_secs(1);
/// The tests share one settings file: one at a time.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn service() -> Service {
    home_dir();
    let svc = Service::new(Controller::spawn());
    call(&svc, "config_set", json!({ "patch": { "automations": { "on_stop": "", "on_pause": "", "on_resume": "" }, "toolchange": { "strategy": "pause" }, "spindle_delay_s": 0.0, "safe_height": 10.0 } })).await;
    svc
}
async fn connected() -> (Board, Service) {
    let (b, svc) = (Board::start().await, service().await);
    call(&svc, "connect", json!({ "tcp": b.address })).await;
    (b, svc)
}
async fn op(svc: &Service, o: &str, a: Value) -> Result<Value, String> {
    match tokio::time::timeout(40 * S, svc.call(o, a, Origin::Cli)).await {
        Ok(r) => r.map_err(|e| format!("{e:#}")),
        Err(_) => Err("no answer in 40 s".into()),
    }
}
fn spawn(svc: &Service, o: &'static str, a: Value) -> tokio::task::JoinHandle<Result<Value, String>> {
    let svc = svc.clone();
    tokio::spawn(async move { svc.call(o, a, Origin::Cli).await.map_err(|e| format!("{e:#}")) })
}
/// A job that cuts (one move that lasts longer than the test).
async fn cutting() -> (Board, Service) {
    let (b, svc) = connected().await;
    call(&svc, "file_load_text", json!({ "name": "part.nc", "gcode": "G21 G90\nM3 S8000\nG1 X20 F600\nG1 X30\nG1 X40\n" })).await;
    call(&svc, "job_run", json!({ "force": true })).await;
    b.until("cutting", |i| i.state == "Run").await;
    svc.controller().wait_for(5 * S, |s| s.status.state == "Run").await.unwrap();
    (b, svc)
}
async fn lost(svc: &Service) {
    svc.controller().wait_for(10 * S, |s| s.connection.state == ConnState::Disconnected).await.expect("link lost");
}
/// The board's state, its spindle, and the stop bytes it got, in order.
fn left(b: &Board) -> (String, bool, Vec<String>) {
    let i = b.i.lock().unwrap();
    let mut bytes: Vec<String> = i.rx.iter().filter(|l| *l == "!" || *l == "^X").cloned().collect();
    bytes.dedup();
    (i.state.clone(), i.spindle, bytes)
}
/// Held, then reset: at rest, with the position kept.
fn stopped_well() -> (String, bool, Vec<String>) {
    ("Idle".into(), false, vec!["!".into(), "^X".into()])
}
async fn warnings(svc: &Service) -> String {
    call(svc, "file_load_text", json!({ "name": "w.nc", "gcode": "G21 G90\nG0 X1\n" })).await;
    op(svc, "job_dry_run", json!({})).await.unwrap()["warnings"].to_string()
}

// ---- The end of a link that xsender closes itself (danger 1)

#[tokio::test]
async fn a_disconnect_in_a_job_stops_the_machine_first() {
    let _turn = TURN.lock().await;
    let (b, svc) = cutting().await;
    b.clear();
    let r = svc.call("disconnect", json!({}), Origin::Agent).await.map_err(|e| format!("{e:#}"));
    assert_eq!(left(&b), stopped_well(), "disconnect answered {r:?}");
    let s = svc.controller().state();
    assert_eq!((r.is_ok(), s.connection.state, s.job.state), (true, ConnState::Disconnected, JobState::Stopped));
}

#[tokio::test]
async fn a_disconnect_turns_off_the_spindle_of_a_resting_machine() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    op(&svc, "console_send", json!({ "line": "M3 S8000" })).await.unwrap();
    b.clear();
    op(&svc, "disconnect", json!({})).await.unwrap();
    assert_eq!(left(&b), stopped_well());
}

#[tokio::test]
async fn a_disconnect_turns_off_the_spindle_of_a_machine_in_alarm() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    op(&svc, "console_send", json!({ "line": "M3 S8000" })).await.unwrap();
    b.set("Alarm");
    svc.controller().wait_for(5 * S, |s| s.status.state == "Alarm").await.unwrap();
    op(&svc, "disconnect", json!({})).await.unwrap();
    assert!(!left(&b).1, "the spindle is on: {:?}", left(&b));
}

#[tokio::test]
async fn a_disconnect_ends_a_hold_with_a_reset() {
    let _turn = TURN.lock().await;
    let (b, svc) = cutting().await;
    op(&svc, "feed_hold", json!({})).await.unwrap();
    svc.controller().wait_for(5 * S, |s| s.status.state == "Hold").await.unwrap();
    b.clear();
    op(&svc, "disconnect", json!({})).await.unwrap();
    assert_eq!(left(&b), stopped_well());
}

/// The last report still says Idle when the disconnect comes.
#[tokio::test]
async fn a_disconnect_right_behind_a_hand_move_ends_the_move() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    // A report can come in between; then the next hand move is tried.
    for _ in 0..50 {
        op(&svc, "console_send", json!({ "line": "$J=G91 X-200 F1000" })).await.unwrap();
        if svc.controller().state().status.state == "Idle" {
            break;
        }
        op(&svc, "jog_stop", json!({})).await.unwrap();
        svc.controller().wait_for(5 * S, |s| s.status.state == "Idle").await.unwrap();
    }
    assert_eq!((b.state().as_str(), svc.controller().state().status.state.as_str()), ("Jog", "Idle"), "control: the report is old");
    op(&svc, "disconnect", json!({})).await.unwrap();
    assert_eq!(b.state(), "Idle");
}

#[tokio::test]
async fn a_disconnect_ends_the_homing() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    let home = spawn(&svc, "home", json!({}));
    b.until("homing", |i| i.state == "Home").await;
    op(&svc, "disconnect", json!({})).await.unwrap();
    assert_eq!(b.state(), "Alarm", "a reset in homing locks the board");
    assert!(home.await.unwrap().is_err());
}

#[tokio::test]
async fn a_disconnect_sends_no_stop_to_a_resting_machine() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    b.clear();
    op(&svc, "disconnect", json!({})).await.unwrap();
    assert_eq!(left(&b), ("Idle".into(), false, vec![]));
    assert_eq!(svc.controller().state().connection.state, ConnState::Disconnected);
}

/// The board says nothing more, so nobody knows whether it stopped.
#[tokio::test]
async fn a_disconnect_without_an_answer_from_the_board_is_an_error() {
    let _turn = TURN.lock().await;
    let (b, svc) = cutting().await;
    b.i.lock().unwrap().mute = true;
    let t = Instant::now();
    let r = op(&svc, "disconnect", json!({})).await;
    assert!(r.as_ref().is_err_and(|e| e.contains("emergency button")), "{r:?}");
    assert!(t.elapsed() < 15 * S, "after {:?}", t.elapsed());
    assert!(left(&b).2.contains(&"^X".to_string()), "the reset is still tried: {:?}", left(&b));
    assert_eq!(svc.controller().state().connection.state, ConnState::Disconnected);
    // Nobody saw it stop, so it is a lost link.
    assert_eq!(svc.controller().state().job.state, JobState::Failed);
    b.i.lock().unwrap().mute = false;
    op(&svc, "connect", json!({ "tcp": b.address })).await.unwrap();
    let w = warnings(&svc).await;
    assert!(w.contains("connection_lost"), "{w}");
}

/// The stop bytes get lost, and the board goes on reporting that it cuts.
#[tokio::test]
async fn a_disconnect_from_a_machine_that_does_not_stop_is_an_error() {
    let _turn = TURN.lock().await;
    let (b, svc) = cutting().await;
    b.i.lock().unwrap().loses_stops = true;
    let r = op(&svc, "disconnect", json!({})).await;
    assert!(r.as_ref().is_err_and(|e| e.contains("emergency button")), "the board is in {}, the answer is {r:?}", b.state());
    let s = svc.controller().state();
    assert_eq!((s.connection.state, s.job.state), (ConnState::Disconnected, JobState::Failed));
    b.i.lock().unwrap().loses_stops = false;
    b.set("Idle");
    op(&svc, "connect", json!({ "tcp": b.address })).await.unwrap();
    let w = warnings(&svc).await;
    assert!(w.contains("connection_lost"), "{w}");
}

#[tokio::test]
async fn a_link_that_breaks_during_a_disconnect_is_an_error_for_everyone_who_waits() {
    let _turn = TURN.lock().await;
    let (b, svc) = cutting().await;
    b.i.lock().unwrap().mute = true;
    let (one, two) = (spawn(&svc, "disconnect", json!({})), spawn(&svc, "disconnect", json!({})));
    svc.controller().wait_for(5 * S, |s| s.stopping).await.unwrap();
    tokio::time::sleep(S / 2).await;
    b.cut();
    for r in [one.await.unwrap(), two.await.unwrap()] {
        assert!(r.as_ref().is_err_and(|e| e.contains("link broke") && e.contains("emergency button")), "{r:?}");
    }
}

/// A Stop in an alarm sends no reset; the disconnect behind it must.
#[tokio::test]
async fn a_disconnect_behind_a_stop_in_an_alarm_turns_the_spindle_off() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    op(&svc, "console_send", json!({ "line": "M3 S8000" })).await.unwrap();
    b.set("Alarm");
    svc.controller().wait_for(5 * S, |s| s.status.state == "Alarm").await.unwrap();
    op(&svc, "job_stop", json!({})).await.unwrap();
    op(&svc, "disconnect", json!({})).await.unwrap();
    assert!(!left(&b).1, "the spindle is on: {:?}", left(&b));
}

#[tokio::test]
async fn nothing_new_starts_while_a_disconnect_waits() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    b.i.lock().unwrap().mute = true;
    call(&svc, "file_load_text", json!({ "name": "n.nc", "gcode": "G0 X78\n" })).await;
    let end = spawn(&svc, "disconnect", json!({}));
    svc.controller().wait_for(5 * S, |s| s.stopping).await.expect("the state says so");
    for (o, a) in [("console_send", json!({ "line": "G0 X77", "timeout_s": 1 })), ("job_run", json!({ "force": true })), ("cycle_start", json!({}))] {
        let r = op(&svc, o, a).await;
        assert!(r.as_ref().is_err_and(|e| e.contains("stopping")), "{o}: {r:?}");
    }
    assert!(end.await.unwrap().is_err_and(|e| e.contains("emergency button")));
    assert!(!b.ran().iter().any(|l| l.contains("X7")), "{:?}", b.ran());
}

// ---- Stops with no machine (danger 2)

#[tokio::test]
async fn a_stop_without_a_machine_is_an_error() {
    let _turn = TURN.lock().await;
    let svc = service().await;
    for o in ["soft_reset", "feed_hold", "jog_stop", "job_stop", "job_pause", "cycle_start"] {
        let r = op(&svc, o, json!({})).await;
        assert!(r.as_ref().is_err_and(|e| e.contains("not connected")), "{o} -> {r:?}");
    }
}

#[tokio::test]
async fn a_stop_after_a_lost_link_is_an_error() {
    let _turn = TURN.lock().await;
    let (b, svc) = cutting().await;
    b.cut();
    lost(&svc).await;
    for o in ["soft_reset", "feed_hold", "jog_stop", "job_stop"] {
        let r = op(&svc, o, json!({})).await;
        assert!(r.as_ref().is_err_and(|e| e.contains("emergency button")), "{o} -> {r:?}");
    }
}

// ---- A board that restarts by itself (danger 6)

#[tokio::test]
async fn a_board_restart_at_a_tool_change_ends_the_job_and_the_homing() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    op(&svc, "home", json!({})).await.unwrap();
    call(&svc, "file_load_text", json!({ "name": "t.nc", "gcode": "G21 G90\nG0 X-20 Y-20\nT2 M6\nG1 X-30 F600\n" })).await;
    call(&svc, "job_run", json!({ "force": true })).await;
    svc.controller().wait_for(10 * S, |s| matches!(s.job.pause_reason, Some(PauseReason::ToolChange { .. })) && s.status.state == "Idle").await.unwrap();
    tokio::time::sleep(S).await;
    b.restart();
    let over = svc.controller().wait_for(5 * S, |s| s.job.state == JobState::Failed && !s.status.homed).await;
    let s = svc.controller().state();
    assert!(over.is_ok(), "5 s after the restart: job {:?}, homed {}", s.job.state, s.status.homed);
}

#[tokio::test]
async fn a_board_restart_at_rest_ends_the_homing() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    op(&svc, "home", json!({})).await.unwrap();
    assert!(svc.controller().state().status.homed, "control");
    b.restart();
    assert!(svc.controller().wait_for(5 * S, |s| !s.status.homed).await.is_ok(), "still homed 5 s after the restart");
}

/// The restart put the board back in G54 and its default modes.
#[tokio::test]
async fn the_modes_are_asked_again_after_a_board_restart() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    tokio::time::sleep(S).await;
    b.clear();
    b.restart();
    b.until("asked for the modes", |i| i.rx.contains(&"$G".to_string())).await;
    drop(svc);
}

#[tokio::test]
async fn our_own_reset_at_rest_keeps_the_homing() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    op(&svc, "home", json!({})).await.unwrap();
    b.clear();
    op(&svc, "soft_reset", json!({})).await.unwrap();
    b.until("asked after the restart", |i| i.rx.contains(&"$G".to_string())).await;
    assert!(svc.controller().state().status.homed);
}

/// Leaving check mode restarts the board. That is no fault.
#[tokio::test]
async fn the_restart_after_a_dry_run_is_no_fault() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    b.i.lock().unwrap().has_check_mode = true;
    op(&svc, "home", json!({})).await.unwrap();
    call(&svc, "file_load_text", json!({ "name": "d.nc", "gcode": "G21 G90\nG1 X-20 F600\n" })).await;
    let r = op(&svc, "job_dry_run", json!({ "check": true })).await.unwrap();
    assert_eq!(r["check_mode"]["state"], json!("completed"), "{r}");
    assert!(svc.controller().state().status.homed);
}

// ---- After a lost link (danger 9)

async fn linked_again_after_a_loss_in_a_job() -> (Board, Service) {
    let (b, svc) = cutting().await;
    b.cut();
    lost(&svc).await;
    tokio::time::sleep(S).await;
    b.set("Idle");
    op(&svc, "connect", json!({ "tcp": b.address })).await.unwrap();
    svc.controller().wait_for(5 * S, |s| s.status.state == "Idle").await.unwrap();
    (b, svc)
}

#[tokio::test]
async fn the_warning_of_a_lost_link_stays_until_a_full_homing() {
    let _turn = TURN.lock().await;
    let (_b, svc) = linked_again_after_a_loss_in_a_job().await;
    let w = warnings(&svc).await;
    assert!(w.contains("connection_lost"), "after the new link: {w}");
    op(&svc, "home", json!({ "axes": "Z" })).await.unwrap();
    let w = warnings(&svc).await;
    assert!(w.contains("connection_lost"), "after homing Z only: {w}");
    op(&svc, "home", json!({})).await.unwrap();
    let w = warnings(&svc).await;
    assert!(!w.contains("connection_lost"), "after a full homing: {w}");
}

#[tokio::test]
async fn a_homing_from_the_console_ends_the_warning_too() {
    let _turn = TURN.lock().await;
    let (_b, svc) = linked_again_after_a_loss_in_a_job().await;
    assert!(warnings(&svc).await.contains("connection_lost"), "control");
    op(&svc, "console_send", json!({ "line": "$H" })).await.unwrap();
    let w = warnings(&svc).await;
    assert!(!w.contains("connection_lost"), "{w}");
}

/// Classic Grbl answers a failed homing with an alarm and then `ok`.
#[tokio::test]
async fn a_homing_that_fails_does_not_end_the_warning() {
    let _turn = TURN.lock().await;
    let (b, svc) = linked_again_after_a_loss_in_a_job().await;
    b.i.lock().unwrap().homing_fails = true;
    let _ = op(&svc, "console_send", json!({ "line": "$H" })).await;
    let w = warnings(&svc).await;
    assert!(w.contains("connection_lost"), "{w}");
}

#[tokio::test]
async fn a_disconnect_that_stopped_the_job_is_no_lost_link() {
    let _turn = TURN.lock().await;
    let (b, svc) = cutting().await;
    op(&svc, "disconnect", json!({})).await.unwrap();
    tokio::time::sleep(S).await;
    op(&svc, "connect", json!({ "tcp": b.address })).await.unwrap();
    let w = warnings(&svc).await;
    assert!(!w.contains("connection_lost"), "{w}");
}

/// The cable breaks while the stop still waits: nobody saw the machine stop.
#[tokio::test]
async fn a_link_lost_during_a_stop_is_a_lost_link() {
    let _turn = TURN.lock().await;
    let (b, svc) = cutting().await;
    b.i.lock().unwrap().mute = true;
    op(&svc, "job_stop", json!({})).await.unwrap();
    b.cut();
    lost(&svc).await;
    assert_eq!(svc.controller().state().job.state, JobState::Failed);
}

#[tokio::test]
async fn goto_refuses_to_move_sideways_before_homing() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    b.clear();
    let r = op(&svc, "goto", json!({ "x": -50, "y": -50 })).await;
    assert!(r.as_ref().is_err_and(|e| e.contains("not homed")), "{r:?}");
    assert_eq!(b.ran(), Vec::<String>::new());
    op(&svc, "goto", json!({ "z": -5 })).await.expect("up and down only is allowed");
    assert!(b.ran().contains(&"G90 G0 Z-5".to_string()), "{:?}", b.ran());
}

/// A router without homing switches can never home.
#[tokio::test]
async fn goto_lifts_first_on_a_machine_without_homing() {
    let _turn = TURN.lock().await;
    let (b, svc) = (Board::start().await, service().await);
    b.i.lock().unwrap().homing_on = false;
    call(&svc, "connect", json!({ "tcp": b.address })).await;
    b.clear();
    op(&svc, "goto", json!({ "x": -50, "y": -50 })).await.unwrap();
    // The board stands at Z -20; the safe height is 10 above the work zero.
    assert_eq!(b.ran()[..2], ["G90 G0 Z10".to_string(), "G90 G0 X-50 Y-50".to_string()]);
}

/// A program in inches leaves the board in G20.
#[tokio::test]
async fn goto_speaks_inches_to_a_board_in_inch_mode() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    op(&svc, "home", json!({})).await.unwrap();
    op(&svc, "console_send", json!({ "line": "G20" })).await.unwrap();
    b.clear();
    op(&svc, "goto", json!({ "x": -50.8, "z": -25.4 })).await.unwrap();
    assert_eq!(b.ran()[..3], ["G53 G0 Z-0.3937".to_string(), "G90 G0 X-2".into(), "G90 G0 Z-1".into()]);
    assert!(b.i.lock().unwrap().inch, "the mode of the board stays");
}

#[tokio::test]
async fn goto_refuses_when_the_board_does_not_tell_its_units() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    op(&svc, "home", json!({})).await.unwrap();
    b.i.lock().unwrap().hides_modes = true;
    b.clear();
    let r = op(&svc, "goto", json!({ "z": -1 })).await;
    assert!(r.as_ref().is_err_and(|e| e.contains("mm or inches")), "{r:?}; ran {:?}", b.ran());
    assert!(b.ran().is_empty(), "{:?}", b.ran());
}

#[tokio::test]
async fn the_lift_without_homing_speaks_inches_too() {
    let _turn = TURN.lock().await;
    let (b, svc) = (Board::start().await, service().await);
    b.i.lock().unwrap().homing_on = false;
    call(&svc, "connect", json!({ "tcp": b.address })).await;
    op(&svc, "console_send", json!({ "line": "G20" })).await.unwrap();
    b.clear();
    op(&svc, "goto", json!({ "x": -50.8 })).await.unwrap();
    assert_eq!(b.ran()[..2], ["G90 G0 Z0.3937".to_string(), "G90 G0 X-2".into()]);
}

// ---- A new link to a machine that does not rest (danger 22, and 8)

#[tokio::test]
async fn a_held_machine_can_be_connected_again_and_stopped() {
    let _turn = TURN.lock().await;
    let (b, svc) = cutting().await;
    op(&svc, "feed_hold", json!({})).await.unwrap();
    b.until("held", |i| i.state == "Hold").await;
    b.cut();
    lost(&svc).await;
    let r = op(&svc, "connect", json!({ "tcp": b.address })).await;
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(svc.controller().state().status.state, "Hold");
    op(&svc, "job_stop", json!({})).await.unwrap();
    b.until("stopped", |i| i.state == "Idle" && !i.spindle).await;
    let s = svc.controller().wait_for(5 * S, |s| s.settings.contains_key(&130) && s.modal.is_some()).await.expect("settings read at rest");
    assert_eq!((s.connection.firmware, s.connection.firmware_assumed), (Some(Firmware::Grbl), false));
}

#[tokio::test]
async fn a_machine_with_an_open_door_can_be_connected() {
    let _turn = TURN.lock().await;
    let (b, svc) = (Board::start().await, service().await);
    b.set("Door");
    let r = op(&svc, "connect", json!({ "tcp": b.address })).await;
    assert!(r.is_ok(), "{r:?}");
}

#[tokio::test]
async fn a_held_board_is_known_after_the_hold_without_a_reset() {
    let _turn = TURN.lock().await;
    let (b, svc) = (Board::start().await, service().await);
    b.set("Hold");
    op(&svc, "connect", json!({ "tcp": b.address })).await.unwrap();
    b.set("Idle");
    let s = svc.controller().wait_for(5 * S, |s| s.settings.contains_key(&130) && s.modal.is_some()).await.expect("settings read at rest");
    assert_eq!((s.connection.firmware, s.connection.firmware_assumed), (Some(Firmware::Grbl), false));
}

#[tokio::test]
async fn a_link_made_while_moving_learns_the_travel_at_rest() {
    let _turn = TURN.lock().await;
    let (b, svc) = (Board::start().await, service().await);
    b.set("Run");
    op(&svc, "connect", json!({ "tcp": b.address })).await.unwrap();
    assert!(svc.controller().state().settings.is_empty(), "control: a moving board refuses $$");
    b.set("Idle");
    svc.controller().wait_for(5 * S, |s| s.settings.contains_key(&130)).await.expect("settings read at rest");
}

/// Its planner is full of long moves: it answers `?` and no line for minutes.
#[tokio::test]
async fn a_machine_that_still_cuts_long_moves_can_be_connected_and_stopped() {
    let _turn = TURN.lock().await;
    let (b, svc) = cutting().await;
    b.cut();
    lost(&svc).await;
    b.i.lock().unwrap().reads_no_lines = true;
    let r = op(&svc, "connect", json!({ "tcp": b.address })).await;
    assert!(r.is_ok(), "{r:?}");
    op(&svc, "job_stop", json!({})).await.unwrap();
    b.until("stopped", |i| i.state == "Idle" && !i.spindle).await;
}

#[tokio::test]
async fn a_board_that_restarts_when_the_port_opens_can_be_connected() {
    let _turn = TURN.lock().await;
    let (b, svc) = (Board::start().await, service().await);
    b.i.lock().unwrap().restarts_at_first_line = true;
    let r = op(&svc, "connect", json!({ "tcp": b.address })).await;
    assert!(r.is_ok(), "{r:?}");
    assert!(svc.controller().state().settings.contains_key(&130));
}

/// A reset drops the questions before the board answered them.
#[tokio::test]
async fn questions_that_a_reset_dropped_are_asked_again() {
    let _turn = TURN.lock().await;
    let (b, svc) = (Board::start().await, service().await);
    b.set("Hold");
    op(&svc, "connect", json!({ "tcp": b.address })).await.unwrap();
    b.i.lock().unwrap().reads_no_lines = true;
    b.set("Idle");
    b.until("asked", |i| i.rx.contains(&"$$".to_string())).await;
    op(&svc, "soft_reset", json!({})).await.unwrap();
    b.until("reset", |i| i.rx.contains(&"^X".to_string())).await;
    b.i.lock().unwrap().reads_no_lines = false;
    assert!(svc.controller().wait_for(5 * S, |s| s.settings.contains_key(&130)).await.is_ok(), "the travel stays unknown");
}

#[tokio::test]
async fn settings_refused_because_the_board_moves_again_are_asked_again() {
    let _turn = TURN.lock().await;
    let (b, svc) = (Board::start().await, service().await);
    b.set("Hold");
    op(&svc, "connect", json!({ "tcp": b.address })).await.unwrap();
    b.i.lock().unwrap().refuses_settings_once = true;
    b.set("Idle");
    assert!(svc.controller().wait_for(5 * S, |s| s.settings.contains_key(&130)).await.is_ok(), "the travel stays unknown");
}

/// The window keeps a program by its revision, also when xsender restarts.
#[tokio::test]
async fn a_new_xsender_never_repeats_a_program_revision() {
    let _turn = TURN.lock().await;
    let mut seen = vec![];
    for _ in 0..2 {
        let svc = service().await;
        call(&svc, "file_load_text", json!({ "name": "p.nc", "gcode": "G0 X1\n" })).await;
        seen.push(call(&svc, "status", json!({})).await["file"]["revision"].as_u64().unwrap());
    }
    assert_ne!(seen[0], seen[1]);
}
