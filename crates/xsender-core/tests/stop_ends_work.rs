//! Hazards H16, H25, H30: a stop, a reset, an alarm and a lost link end all work that was
//! started or approved before them, and a hold lets no new move in. On a fake
//! classic Grbl board, because the simulator cannot force these orders.
mod common;
use common::fake_grbl11::Board;
use common::*;
use serde_json::{json, Value};
use std::time::Duration;
use xsender_core::state::{ConnState, JobState, PauseReason};
use xsender_core::{Controller, Origin, Service};

const S: Duration = Duration::from_secs(1);
/// The tests share one settings file: one at a time.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn service() -> Service {
    home_dir();
    let svc = Service::new(Controller::spawn());
    call(&svc, "config_set", json!({ "patch": { "automations": { "on_stop": "", "on_pause": "", "on_resume": "" }, "toolchange": { "strategy": "pause" }, "spindle_delay_s": 0.0 } })).await;
    svc
}
async fn connected() -> (Board, Service) {
    let (b, svc) = (Board::start().await, service().await);
    call(&svc, "connect", json!({ "tcp": b.address })).await;
    (b, svc)
}
async fn load_run(svc: &Service, g: &str) {
    call(svc, "file_load_text", json!({ "name": "hunt.nc", "gcode": g })).await;
    call(svc, "job_run", json!({ "force": true })).await;
}
/// A job that cuts (one move that lasts longer than the test).
async fn cutting() -> (Board, Service) {
    let (b, svc) = connected().await;
    load_run(&svc, "G21 G90\nM3 S8000\nG1 X20 F600\nG1 X30\nG1 X40\n").await;
    b.until("cutting", |i| i.state == "Run").await;
    svc.controller().wait_for(5 * S, |s| s.status.state == "Run").await.unwrap();
    (b, svc)
}
async fn at_tool_change(strategy: &str, g: &str) -> (Board, Service) {
    let (b, svc) = connected().await;
    call(&svc, "config_set", json!({ "patch": { "toolchange": { "strategy": strategy } } })).await;
    load_run(&svc, g).await;
    svc.controller().wait_for(10 * S, |s| matches!(s.job.pause_reason, Some(PauseReason::ToolChange { .. })) && s.status.state == "Idle").await.expect("paused at M6");
    tokio::time::sleep(S).await;
    (b, svc)
}
async fn op(svc: &Service, o: &str, a: Value) -> Result<Value, String> {
    match tokio::time::timeout(40 * S, svc.call(o, a, Origin::Cli)).await {
        Ok(r) => r.map_err(|e| format!("{e:#}")),
        Err(_) => Err("no answer in 40 s".into()),
    }
}
fn spawn(svc: &Service, o: &'static str, a: Value, who: Origin) -> tokio::task::JoinHandle<Result<Value, String>> {
    let svc = svc.clone();
    tokio::spawn(async move { svc.call(o, a, who).await.map_err(|e| format!("{e:#}")) })
}
async fn lost(svc: &Service) {
    svc.controller().wait_for(10 * S, |s| s.connection.state == ConnState::Disconnected).await.expect("link lost");
}
fn after_reset(rx: &[String]) -> Vec<String> {
    let i = rx.iter().rposition(|l| l == "^X").expect("a reset was sent");
    rx[i + 1..].iter().filter(|l| !l.starts_with('$')).cloned().collect()
}

async fn approved_then(svc: &Service, o: &'static str, a: Value) -> u64 {
    // The agent goes away while it waits; its request stays.
    let t = spawn(svc, o, a, Origin::Agent);
    tokio::time::sleep(S / 2).await;
    t.abort();
    let id = svc.approvals().last().expect("a request").id;
    op(svc, "approve", json!({ "id": id })).await.unwrap();
    id
}

#[tokio::test]
async fn unlock_after_an_alarm_does_not_start_the_stop_code() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    call(&svc, "config_set", json!({ "patch": { "automations": { "on_stop": "G0 X0 Y0" } } })).await;
    load_run(&svc, "G21 G90\nG1 X20 F600\nG1 X30\n").await;
    svc.controller().wait_for(5 * S, |s| s.status.state == "Run").await.unwrap();
    op(&svc, "soft_reset", json!({})).await.unwrap();
    svc.controller().wait_for(5 * S, |s| s.status.state == "Alarm").await.unwrap();
    op(&svc, "job_stop", json!({})).await.unwrap();
    svc.controller().wait_for(15 * S, |s| !s.stopping).await.unwrap();
    op(&svc, "unlock", json!({})).await.unwrap();
    tokio::time::sleep(2 * S).await;
    assert!(!b.ran().iter().any(|l| l == "G0 X0 Y0"), "the board moved after Unlock: {:?}", after_reset(&b.rx()));
}

#[tokio::test]
async fn a_stop_ends_an_old_approval() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    let id = approved_then(&svc, "spindle", json!({ "state": "cw", "rpm": 8000 })).await;
    op(&svc, "job_stop", json!({})).await.unwrap();
    svc.controller().wait_for(10 * S, |s| !s.stopping && s.status.state == "Idle").await.unwrap();
    tokio::time::sleep(S).await;
    let r = spawn(&svc, "spindle", json!({ "state": "cw", "rpm": 8000, "approval_id": id }), Origin::Agent);
    tokio::time::sleep(2 * S).await;
    r.abort();
    assert!(!b.i.lock().unwrap().spindle, "after the stop the agent started the spindle with the old yes: {:?}", after_reset(&b.rx()));
}

#[tokio::test]
async fn an_approval_is_for_one_program_only() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    call(&svc, "file_load_text", json!({ "name": "safe.nc", "gcode": "G21 G90\nG0 X1\n" })).await;
    let id = approved_then(&svc, "job_run", json!({})).await;
    svc.call("file_load_text", json!({ "name": "other.nc", "gcode": "G21 G90\nM3 S8000\nG1 X99 F600\n" }), Origin::Agent).await.unwrap();
    let r = spawn(&svc, "job_run", json!({ "approval_id": id }), Origin::Agent);
    tokio::time::sleep(2 * S).await;
    r.abort();
    assert!(!b.ran().iter().any(|l| l.contains("X99")), "a person allowed safe.nc; the board ran {:?}", b.ran());
}

#[tokio::test]
async fn continue_after_a_stop_moves_nothing() {
    let _turn = TURN.lock().await;
    let (b, svc) = at_tool_change("standard", "G21 G90\nG0 X20\nT2 M6\nG1 X30 F600\n").await;
    op(&svc, "job_stop", json!({})).await.unwrap();
    svc.controller().wait_for(10 * S, |s| s.job.state == JobState::Stopped && s.status.state == "Idle").await.unwrap();
    tokio::time::sleep(S).await;
    let r = op(&svc, "toolchange_continue", json!({ "force": true })).await;
    let sent = after_reset(&b.rx());
    assert!(!sent.iter().any(|l| l.contains("G0")), "job stopped, answer {r:?}, sent after the stop: {sent:?}");
}

#[tokio::test]
async fn a_move_asked_for_in_hold_does_not_run_after_resume() {
    let _turn = TURN.lock().await;
    let (b, svc) = cutting().await;
    op(&svc, "feed_hold", json!({})).await.unwrap();
    b.until("held", |i| i.state == "Hold").await;
    svc.controller().wait_for(5 * S, |s| s.status.state == "Hold").await.unwrap();
    let r = op(&svc, "goto", json!({ "x": 77 })).await;
    op(&svc, "cycle_start", json!({})).await.unwrap();
    tokio::time::sleep(S).await;
    assert!(!b.ran().iter().any(|l| l.contains("X77")), "goto answered {r:?}, then Resume ran {:?}", b.ran());
}

#[tokio::test]
async fn an_agent_cannot_end_a_hold_without_approval() {
    let _turn = TURN.lock().await;
    let (b, svc) = cutting().await;
    op(&svc, "feed_hold", json!({})).await.unwrap();
    b.until("held", |i| i.state == "Hold").await;
    let t = spawn(&svc, "console_send", json!({ "line": "~" }), Origin::Agent);
    tokio::time::sleep(2 * S).await;
    t.abort();
    assert_eq!(b.state(), "Hold", "open approvals: {}", svc.approvals().len());
}

#[tokio::test]
async fn an_agent_cannot_hide_a_move_behind_a_comment() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    let t = spawn(&svc, "console_send", json!({ "line": "G21 ;\nG0 X88" }), Origin::Agent);
    tokio::time::sleep(2 * S).await;
    t.abort();
    assert!(!b.ran().iter().any(|l| l.contains("X88")), "open approvals: {}, the board ran {:?}", svc.approvals().len(), b.ran());
}

#[tokio::test]
async fn a_console_line_sends_no_hidden_control_byte() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    let r = op(&svc, "console_send", json!({ "line": "(ko\u{144}czymy)" })).await;
    assert!(!b.rx().contains(&"safety door".into()), "answer {r:?}, the board got {:?}", b.rx());
}

#[tokio::test]
async fn a_stop_ends_the_whole_macro() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    call(&svc, "macro_save", json!({ "name": "w", "gcode": "G91\n%wait\nG0 Z-5\nG0 X9" })).await;
    b.i.lock().unwrap().late_run = true;
    svc.controller().wait_for(5 * S, |s| s.status.state == "Run").await.unwrap();
    let m = spawn(&svc, "macro_run", json!({ "name": "w" }), Origin::Cli);
    b.until("wait", |i| i.ran.iter().any(|l| l == "G4 P0")).await;
    tokio::time::sleep(S / 2).await;
    op(&svc, "job_stop", json!({})).await.unwrap();
    b.until("reset", |i| i.rx.iter().any(|l| l == "^X")).await;
    tokio::time::sleep(3 * S).await;
    m.abort();
    let sent = after_reset(&b.rx());
    assert!(!sent.iter().any(|l| l.contains("Z-5")), "after the reset of the stop: {sent:?}");
}

#[tokio::test]
async fn a_stop_at_m6_ends_the_tool_change_code() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    call(&svc, "config_set", json!({ "patch": { "toolchange": { "strategy": "code", "pre_code": "G0 X66", "skip_dialog": false } } })).await;
    load_run(&svc, "G21 G90\nG4 P1\nT2 M6\nG1 X30 F600\n").await;
    b.i.lock().unwrap().late_run = true;
    svc.controller().wait_for(10 * S, |s| matches!(s.job.pause_reason, Some(PauseReason::ToolChange { .. })) && s.status.state == "Run").await.unwrap();
    tokio::time::sleep(S / 2).await;
    op(&svc, "job_stop", json!({})).await.unwrap();
    b.until("reset", |i| i.rx.iter().any(|l| l == "^X")).await;
    tokio::time::sleep(3 * S).await;
    let sent = after_reset(&b.rx());
    assert!(!sent.iter().any(|l| l.contains("X66")), "after the reset of the stop: {sent:?}");
}

#[tokio::test]
async fn cycle_start_waits_for_the_resume_code() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    call(&svc, "config_set", json!({ "patch": { "automations": { "on_pause": "M5", "on_resume": "M3 S8000" } } })).await;
    let dwells = "G4 P0.1\n".repeat(60);
    load_run(&svc, &format!("G21 G90\nM3 S8000\n{dwells}G1 X30 F600\n")).await;
    b.until("under way", |i| i.ran.len() > 8).await;
    op(&svc, "job_pause", json!({})).await.unwrap();
    b.until("pause code", |i| !i.spindle).await;
    let r = op(&svc, "cycle_start", json!({})).await;
    b.until("cutting", |i| i.ran.iter().any(|l| l.contains("X30"))).await;
    let i = b.i.lock().unwrap();
    assert!(i.spindle, "cycle start {r:?}; the job cuts with the spindle off: last lines {:?}", &i.ran[i.ran.len() - 4..]);
}

#[tokio::test]
async fn a_hold_wins_over_a_resume_just_before_it() {
    let _turn = TURN.lock().await;
    let (b, svc) = cutting().await;
    op(&svc, "feed_hold", json!({})).await.unwrap();
    svc.controller().wait_for(5 * S, |s| s.status.state == "Hold").await.unwrap();
    b.clear();
    let _ = tokio::join!(svc.call("job_resume", json!({}), Origin::Cli), svc.call("feed_hold", json!({}), Origin::Cli));
    tokio::time::sleep(S).await;
    assert_eq!(b.rx().iter().rfind(|l| *l == "!" || *l == "~").map(String::as_str), Some("!"), "{:?}, machine {}", b.rx(), b.state());
}

/// A request that still waits for a person ends with the stop too.
#[tokio::test]
async fn a_waiting_request_ends_with_a_stop() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    let t = spawn(&svc, "spindle", json!({ "state": "cw", "rpm": 8000 }), Origin::Agent);
    tokio::time::sleep(S / 2).await;
    assert_eq!(svc.approvals().len(), 1, "the request waits");
    op(&svc, "job_stop", json!({})).await.unwrap();
    let r = tokio::time::timeout(5 * S, t).await.expect("the agent gets an answer").unwrap();
    let e = r.unwrap_err();
    assert!(e.contains("stopped") && !e.contains("denied"), "{e}");
    assert_eq!(svc.approvals().len(), 0, "nothing left to allow");
    assert!(!b.i.lock().unwrap().spindle);
}

/// An old yes, then `what` happens: the agent must not start the spindle with it.
async fn old_yes_after(what: &str) {
    let (b, svc) = connected().await;
    b.i.lock().unwrap().homing_on = false;
    let a = json!({ "state": "cw", "rpm": 8000 });
    let id = approved_then(&svc, "spindle", a.clone()).await;
    match what {
        "alarm" => {
            b.set("Alarm");
            b.say("ALARM:5\r\n");
            svc.controller().wait_for(5 * S, |s| s.status.state == "Alarm").await.unwrap();
            op(&svc, "unlock", json!({})).await.unwrap();
        }
        "restart" => b.restart(),
        _ => {
            b.cut();
            lost(&svc).await;
            op(&svc, "connect", json!({ "tcp": b.address })).await.unwrap();
        }
    }
    tokio::time::sleep(S).await;
    let mut again = a;
    again["approval_id"] = json!(id);
    let r = spawn(&svc, "spindle", again, Origin::Agent);
    tokio::time::sleep(S).await;
    r.abort();
    assert!(!b.i.lock().unwrap().spindle, "{what}: the old yes started the spindle");
}
#[tokio::test]
async fn an_alarm_ends_an_old_approval() {
    let _turn = TURN.lock().await;
    old_yes_after("alarm").await;
}
#[tokio::test]
async fn a_board_restart_ends_an_old_approval() {
    let _turn = TURN.lock().await;
    old_yes_after("restart").await;
}
#[tokio::test]
async fn a_lost_link_ends_an_old_approval() {
    let _turn = TURN.lock().await;
    old_yes_after("lost link").await;
}

#[tokio::test]
async fn an_unused_approval_expires() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    let a = json!({ "state": "cw", "rpm": 8000 });
    let id = approved_then(&svc, "spindle", a.clone()).await;
    call(&svc, "policy_set", json!({ "policy": { "agent_confirm_motion": true, "require_homing": false, "block_out_of_bounds": true, "agent_max_jog_mm": 100.0, "approval_timeout_s": 1 } })).await;
    tokio::time::sleep(3 * S).await;
    let mut again = a;
    again["approval_id"] = json!(id);
    let e = svc.call("spindle", again, Origin::Agent).await.map_err(|e| format!("{e:#}"));
    assert!(e.as_ref().is_err_and(|e| e.contains("expired")) && !b.i.lock().unwrap().spindle, "{e:?}");
}

#[tokio::test]
async fn an_approval_is_for_one_macro_text_only() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    call(&svc, "macro_save", json!({ "name": "m", "gcode": "G0 X1" })).await;
    let id = approved_then(&svc, "macro_run", json!({ "name": "m" })).await;
    svc.call("macro_save", json!({ "name": "m", "gcode": "G0 X99" }), Origin::Agent).await.unwrap();
    let r = spawn(&svc, "macro_run", json!({ "name": "m", "approval_id": id }), Origin::Agent);
    tokio::time::sleep(2 * S).await;
    r.abort();
    assert!(!b.ran().iter().any(|l| l.contains("X99")), "a person allowed G0 X1; the board ran {:?}", b.ran());
}

/// An approval that nothing made stale still works, once.
#[tokio::test]
async fn a_fresh_approval_still_works() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    let a = json!({ "state": "cw", "rpm": 8000 });
    let id = approved_then(&svc, "spindle", a.clone()).await;
    let mut again = a;
    again["approval_id"] = json!(id);
    svc.call("spindle", again.clone(), Origin::Agent).await.unwrap();
    assert!(b.i.lock().unwrap().spindle);
    let e = svc.call("spindle", again, Origin::Agent).await.unwrap_err().to_string();
    assert!(e.contains("already used"), "a second use: {e}");
}

/// A board that restarts with homing off is Idle at once, at a wrong position.
#[tokio::test]
async fn a_board_restart_does_not_start_the_stop_code() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    b.i.lock().unwrap().homing_on = false;
    call(&svc, "config_set", json!({ "patch": { "automations": { "on_stop": "G0 X0 Y0" } } })).await;
    load_run(&svc, &format!("G21 G90\n{}", "G4 P0.2\n".repeat(60))).await;
    b.until("under way", |i| i.ran.len() > 5).await;
    b.restart();
    svc.controller().wait_for(5 * S, |s| s.job.state == JobState::Failed).await.unwrap();
    tokio::time::sleep(2 * S).await;
    assert!(!b.ran().iter().any(|l| l == "G0 X0 Y0"), "the board moved after its restart");
}

/// "Stop now" between two lines of a macro ends it, and its caller hears why.
#[tokio::test]
async fn a_soft_reset_ends_the_whole_macro_too() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    call(&svc, "macro_save", json!({ "name": "w", "gcode": "G91\n%wait\nG0 Z-5" })).await;
    b.i.lock().unwrap().late_run = true;
    svc.controller().wait_for(5 * S, |s| s.status.state == "Run").await.unwrap();
    let m = spawn(&svc, "macro_run", json!({ "name": "w" }), Origin::Cli);
    b.until("wait", |i| i.ran.iter().any(|l| l == "G4 P0")).await;
    tokio::time::sleep(S / 2).await;
    op(&svc, "soft_reset", json!({})).await.unwrap();
    let r = tokio::time::timeout(5 * S, m).await.expect("the macro ends").unwrap();
    assert!(r.as_ref().is_err_and(|e| e.contains("stopped")), "{r:?}");
    assert!(!after_reset(&b.rx()).iter().any(|l| l.contains("Z-5")), "{:?}", b.rx());
}

/// The same on a homed machine, where go-to has nothing else to refuse.
#[tokio::test]
async fn a_goto_in_hold_on_a_homed_machine_does_not_run_after_resume() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    op(&svc, "home", json!({})).await.unwrap();
    held(&svc).await;
    let r = op(&svc, "goto", json!({ "x": -77 })).await;
    op(&svc, "cycle_start", json!({})).await.unwrap();
    tokio::time::sleep(S).await;
    assert!(!b.ran().iter().any(|l| l.contains("X-77")), "goto answered {r:?}, then Resume ran {:?}", b.ran());
}

/// The same with a typed move.
#[tokio::test]
async fn a_move_typed_in_hold_does_not_run_after_resume() {
    let _turn = TURN.lock().await;
    let (b, svc) = cutting().await;
    held(&svc).await;
    let r = op(&svc, "console_send", json!({ "line": "G0 X77", "timeout_s": 1 })).await;
    op(&svc, "cycle_start", json!({})).await.unwrap();
    tokio::time::sleep(S).await;
    assert!(!b.ran().iter().any(|l| l.contains("X77")), "the move answered {r:?}, then Resume ran {:?}", b.ran());
}

/// The last report still says Idle: the board has not reported the hold yet.
#[tokio::test]
async fn a_move_right_behind_a_hold_is_refused() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    op(&svc, "feed_hold", json!({})).await.unwrap();
    assert_eq!(svc.controller().state().status.state, "Idle", "the hold is not reported yet");
    let r = op(&svc, "console_send", json!({ "line": "G0 X77", "timeout_s": 1 })).await;
    assert!(r.as_ref().is_err_and(|e| e.contains("on hold")), "{r:?}; the board got {:?}", b.rx());
}

/// Sets the person's code at pause and at resume.
async fn pause_and_resume_code(svc: &Service, pause: &str, resume: &str) {
    call(svc, "config_set", json!({ "patch": { "automations": { "on_pause": pause, "on_resume": resume } } })).await;
}
/// A job of many short waits, so the machine rests soon after a pause.
async fn waiting_job(svc: &Service) {
    load_run(svc, &format!("G21 G90\n{}", "G4 P0.1\n".repeat(80))).await;
    svc.controller().wait_for(5 * S, |s| s.job.acked > 3).await.unwrap();
}
async fn held(svc: &Service) {
    op(svc, "feed_hold", json!({})).await.unwrap();
    svc.controller().wait_for(5 * S, |s| s.status.state == "Hold").await.unwrap();
}

/// The board ends a comment at the first `)`, whatever came before it.
#[tokio::test]
async fn an_agent_cannot_hide_a_move_in_brackets() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    let t = spawn(&svc, "console_send", json!({ "line": "(a(b)G0 X88(" }), Origin::Agent);
    tokio::time::sleep(S).await;
    t.abort();
    assert!(svc.approvals().len() == 1 && b.ran().is_empty(), "requests {}, the board ran {:?}", svc.approvals().len(), b.ran());
}

#[tokio::test]
async fn a_program_with_a_hidden_control_sign_does_not_start() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    for (bad, mark) in [("G1 X5 ~", "'~'"), ("G1 X5 ń", "'ń'"), ("\u{1}TC7", "'\\u{1}'")] {
        call(&svc, "file_load_text", json!({ "name": "n.nc", "gcode": format!("G21 (ń is fine here ~)\n{bad}\n") })).await;
        b.clear();
        let e = op(&svc, "job_run", json!({ "force": true })).await;
        assert!(e.as_ref().is_err_and(|e| e.contains("line 2") && e.contains(mark)), "{bad:?}: {e:?}; the board got {:?}", b.rx());
        assert_eq!(b.rx(), Vec::<String>::new());
    }
}

/// A probe in the program fails while the stop is on its way. (After a limit
/// alarm Unlock sends a reset first, and that ends the stop code too.)
#[tokio::test]
async fn an_alarm_during_the_stop_does_not_start_the_stop_code() {
    let _turn = TURN.lock().await;
    let (b, svc) = cutting().await;
    call(&svc, "config_set", json!({ "patch": { "automations": { "on_stop": "G0 X0 Y0" } } })).await;
    b.i.lock().unwrap().homing_on = true;
    b.set("Home"); // reports nothing, so the stop waits
    op(&svc, "job_stop", json!({})).await.unwrap();
    b.say("ALARM:5\r\n");
    b.set("Alarm");
    svc.controller().wait_for(15 * S, |s| !s.stopping).await.unwrap();
    svc.controller().wait_for(5 * S, |s| s.status.state == "Alarm").await.unwrap();
    op(&svc, "unlock", json!({})).await.unwrap();
    tokio::time::sleep(2 * S).await;
    assert!(!b.ran().iter().any(|l| l == "G0 X0 Y0"), "job {:?}; the board moved after Unlock", svc.controller().state().job.state);
}

#[tokio::test]
async fn an_old_approved_resume_does_not_end_a_later_hold() {
    let _turn = TURN.lock().await;
    let (b, svc) = cutting().await;
    held(&svc).await;
    for o in ["job_resume", "cycle_start"] {
        let id = approved_then(&svc, o, json!({})).await;
        op(&svc, "job_resume", json!({})).await.unwrap();
        svc.controller().wait_for(5 * S, |s| s.status.state == "Run").await.unwrap();
        held(&svc).await;
        let r = spawn(&svc, o, json!({ "approval_id": id }), Origin::Agent);
        tokio::time::sleep(S).await;
        r.abort();
        assert_eq!(b.state(), "Hold", "{o}: the old yes ended the new hold");
        for a in svc.approvals() {
            op(&svc, "deny", json!({ "id": a.id })).await.unwrap();
        }
    }
}

/// No pause code ran, so there is nothing for the resume code to undo.
#[tokio::test]
async fn resume_ends_a_hold_without_the_resume_code() {
    let _turn = TURN.lock().await;
    for o in ["job_resume", "cycle_start"] {
        let (b, svc) = cutting().await;
        pause_and_resume_code(&svc, "", "G0 Z-3").await;
        held(&svc).await;
        let r = op(&svc, o, json!({})).await;
        tokio::time::sleep(S / 2).await;
        assert!(r.is_ok() && b.state() == "Run", "{o}: {r:?}, machine {}", b.state());
        assert_eq!(svc.controller().state().job.state, JobState::Running);
        assert!(!b.rx().iter().any(|l| l == "G0 Z-3"));
    }
}

/// Pause with pause code, then Hold because the router still cuts: Resume works.
#[tokio::test]
async fn resume_ends_a_hold_that_came_before_the_pause_code() {
    let _turn = TURN.lock().await;
    let (b, svc) = cutting().await;
    pause_and_resume_code(&svc, "G0 Z5", "G0 Z-3").await;
    let p = spawn(&svc, "job_pause", json!({}), Origin::Cli);
    svc.controller().wait_for(5 * S, |s| s.job.state == JobState::Paused).await.unwrap();
    held(&svc).await;
    let e = tokio::time::timeout(2 * S, p).await.expect("the pause answers").unwrap().unwrap_err();
    assert!(e.contains("on hold"), "{e}");
    let r = op(&svc, "job_resume", json!({})).await;
    tokio::time::sleep(S / 2).await;
    assert!(r.is_ok() && b.state() == "Run", "{r:?}, machine {}", b.state());
    assert!(!b.rx().iter().any(|l| l.starts_with("G0 Z")), "{:?}", b.rx());
}

/// The pause code lifted the tool. A hold after it must not lose the resume code.
#[tokio::test]
async fn resume_after_the_pause_code_and_a_hold_still_runs_the_resume_code() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    pause_and_resume_code(&svc, "G0 Z5", "G0 Z-3").await;
    waiting_job(&svc).await;
    op(&svc, "job_pause", json!({})).await.unwrap();
    held(&svc).await;
    b.clear();
    let r = op(&svc, "job_resume", json!({})).await;
    tokio::time::sleep(S / 2).await;
    let rx = b.rx();
    let at = |w: &str| rx.iter().position(|l| l == w);
    assert!(r.is_ok() && at("~").is_some() && at("~") < at("G0 Z-3") && at("G0 Z-3") < at("G4 P0.1"), "{r:?}; sent {rx:?}");
}

/// Resume and Resume by another name wait for pause code that still runs.
#[tokio::test]
async fn no_resume_while_the_pause_code_runs() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    pause_and_resume_code(&svc, "M5\nG4 P3", "").await;
    waiting_job(&svc).await;
    let p = spawn(&svc, "job_pause", json!({}), Origin::Cli);
    b.until("pause code", |i| i.ran.iter().any(|l| l == "G4 P3")).await;
    for o in ["job_resume", "cycle_start"] {
        let e = op(&svc, o, json!({})).await;
        assert!(e.as_ref().is_err_and(|e| e.contains("pause code is not finished")), "{o}: {e:?}");
    }
    assert!(!b.rx().contains(&"~".into()));
    p.await.unwrap().unwrap();
    op(&svc, "job_resume", json!({})).await.unwrap();
}

/// A hold during the resume code wins, and the next Resume ends it.
#[tokio::test]
async fn a_hold_during_the_resume_code_keeps_the_job_paused() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    pause_and_resume_code(&svc, "M5", "G4 P1").await;
    waiting_job(&svc).await;
    op(&svc, "job_pause", json!({})).await.unwrap();
    b.clear();
    let first = spawn(&svc, "job_resume", json!({}), Origin::Cli);
    b.until("resume code", |i| i.ran.iter().any(|l| l == "G4 P1")).await;
    held(&svc).await;
    op(&svc, "job_resume", json!({})).await.unwrap();
    let e = tokio::time::timeout(5 * S, first).await.expect("the first resume ends").unwrap();
    assert!(e.as_ref().is_err_and(|e| e.contains("a hold came after it")), "{e:?}");
    assert_eq!(svc.controller().state().job.state, JobState::Paused);
    op(&svc, "job_resume", json!({})).await.unwrap();
    assert_eq!(svc.controller().state().job.state, JobState::Running);
}

#[tokio::test]
async fn the_program_cannot_change_while_the_start_code_runs() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    call(&svc, "config_set", json!({ "patch": { "automations": { "on_start": "G4 P2" } } })).await;
    call(&svc, "file_load_text", json!({ "name": "a.nc", "gcode": "G0 X1" })).await;
    let r = spawn(&svc, "job_run", json!({ "force": true }), Origin::Cli);
    b.until("start code", |i| i.ran.iter().any(|l| l == "G4 P2")).await;
    let l = svc.call("file_load_text", json!({ "name": "b.nc", "gcode": "G0 X99" }), Origin::Agent).await.map_err(|e| format!("{e:#}"));
    r.await.unwrap().unwrap();
    tokio::time::sleep(S).await;
    call(&svc, "config_set", json!({ "patch": { "automations": { "on_start": "" } } })).await;
    assert!(l.as_ref().is_err_and(|e| e.contains("a job is starting")), "{l:?}; the board ran {:?}", b.ran());
    assert!(b.ran().contains(&"G0 X1".into()) && !b.ran().contains(&"G0 X99".into()), "{:?}", b.ran());
}

/// The old macro must not unlock the machine: that is a person's decision.
#[tokio::test]
async fn an_alarm_ends_a_macro_before_its_unlock() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    call(&svc, "macro_save", json!({ "name": "u", "gcode": "G4 P1\n$X" })).await;
    let m = spawn(&svc, "macro_run", json!({ "name": "u" }), Origin::Cli);
    b.until("wait", |i| i.ran.iter().any(|l| l == "G4 P1")).await;
    b.say("ALARM:1\r\n");
    let r = m.await.unwrap();
    assert!(r.is_err() && !b.rx().contains(&"$X".into()), "{r:?}; the board got {:?}", b.rx());
}

/// The board reads no line in a hold: a setting would be written after Resume,
/// when its sender already heard that it failed.
#[tokio::test]
async fn a_setting_is_refused_in_a_hold() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    held(&svc).await;
    b.clear();
    let r = op(&svc, "console_send", json!({ "line": "$110=500", "timeout_s": 2 })).await;
    assert!(r.as_ref().is_err_and(|e| e.contains("on hold")), "{r:?}; the board got {:?}", b.rx());
    assert_eq!(b.rx(), Vec::<String>::new());
}

/// A probe works in relative mode. When a hold ends it, the next move must not
/// be relative.
#[tokio::test]
async fn a_probe_ended_by_a_hold_goes_back_to_absolute_mode() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    b.i.lock().unwrap().late_touch = true;
    let p = spawn(&svc, "probe", json!({ "kind": "z" }), Origin::Cli);
    b.until("touch", |i| i.ran.iter().any(|l| l.contains("G38"))).await;
    held(&svc).await;
    let r = tokio::time::timeout(5 * S, p).await.expect("the probe answers").unwrap();
    assert!(r.as_ref().is_err_and(|e| e.contains("on hold")), "{r:?}");
    op(&svc, "cycle_start", json!({})).await.unwrap();
    tokio::time::sleep(S).await;
    let last = b.ran().iter().rev().find(|l| l.contains("G90") || l.contains("G91")).cloned();
    assert!(last.as_ref().is_some_and(|l| l.contains("G90")), "last mode {last:?}; the board ran {:?}, got {:?}, probe {r:?}", b.ran(), b.rx());
}

/// The same with a probe line that was faster than the hold and waits in the
/// board: the probe ends when its 30 s for an answer are over.
#[tokio::test]
async fn a_probe_line_that_waits_in_a_hold_leaves_no_relative_mode() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    b.i.lock().unwrap().hold_at_touch = true;
    let p = spawn(&svc, "probe", json!({ "kind": "z" }), Origin::Cli);
    let r = tokio::time::timeout(40 * S, p).await.expect("the probe answers").unwrap();
    assert!(r.as_ref().is_err_and(|e| e.contains("timed out waiting for reply")), "{r:?}");
    b.i.lock().unwrap().hold_at_touch = false;
    op(&svc, "cycle_start", json!({})).await.unwrap();
    tokio::time::sleep(S).await;
    let last = b.ran().iter().rev().find(|l| l.contains("G90") || l.contains("G91")).cloned();
    assert_eq!(last.as_deref(), Some("G90"), "the board ran {:?}", b.ran());
}

/// A dry run moves nothing, and an agent needs no approval for it.
#[tokio::test]
async fn a_dry_run_does_not_start_the_stop_code() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    call(&svc, "config_set", json!({ "patch": { "automations": { "on_stop": "G0 X0 Y0" } } })).await;
    call(&svc, "file_load_text", json!({ "name": "a.nc", "gcode": "G21" })).await;
    let r = svc.call("job_dry_run", json!({ "check": true }), Origin::Agent).await.map_err(|e| format!("{e:#}"));
    tokio::time::sleep(2 * S).await;
    assert!(b.ran().contains(&"$C".into()), "control: the dry run ran, {r:?}");
    assert!(!b.ran().iter().any(|l| l == "G0 X0 Y0"), "{r:?}; the board ran {:?}", b.ran());
}

/// Asked for with no machine, so nobody saw what it would move.
#[tokio::test]
async fn an_approval_from_before_the_connection_ends() {
    let _turn = TURN.lock().await;
    let (b, svc) = (Board::start().await, service().await);
    let a = json!({ "state": "cw", "rpm": 8000 });
    let id = approved_then(&svc, "spindle", a.clone()).await;
    op(&svc, "connect", json!({ "tcp": b.address })).await.unwrap();
    let mut again = a;
    again["approval_id"] = json!(id);
    let r = spawn(&svc, "spindle", again, Origin::Agent);
    tokio::time::sleep(S).await;
    r.abort();
    assert!(!b.i.lock().unwrap().spindle, "the old yes started the spindle of a machine connected later");
}

/// The window must not offer Allow for a request that nobody can use any more.
#[tokio::test]
async fn a_changed_program_ends_a_waiting_request() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    call(&svc, "file_load_text", json!({ "name": "a.nc", "gcode": "G0 X1" })).await;
    let t = spawn(&svc, "job_run", json!({}), Origin::Agent);
    tokio::time::sleep(S / 2).await;
    assert_eq!(svc.approvals().len(), 1);
    call(&svc, "file_load_text", json!({ "name": "b.nc", "gcode": "G0 X99" })).await;
    assert_eq!(svc.approvals().len(), 0, "the request is still on the list");
    let e = tokio::time::timeout(2 * S, t).await.expect("the agent gets an answer").unwrap().unwrap_err();
    assert!(e.contains("changed") && !e.contains("denied"), "{e}");
    assert!(!b.ran().iter().any(|l| l.starts_with("G0 X")), "{:?}", b.ran());
}

/// One move of the resume code per pause, whatever came in between: a relative
/// move done twice drives the tool into the work.
#[tokio::test]
async fn the_resume_code_never_runs_twice() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    pause_and_resume_code(&svc, "M5", "G91 G0 Z-10\nG4 P1\nG90\nM3 S8000").await;
    waiting_job(&svc).await;
    op(&svc, "job_pause", json!({})).await.unwrap();
    b.clear();
    let first = spawn(&svc, "job_resume", json!({}), Origin::Cli);
    b.until("resume code", |i| i.ran.iter().any(|l| l == "G4 P1")).await;
    held(&svc).await;
    op(&svc, "job_resume", json!({})).await.unwrap();
    assert!(first.await.unwrap().is_err(), "a hold came after the first resume");
    assert_eq!(svc.controller().state().job.state, JobState::Paused);
    op(&svc, "job_resume", json!({})).await.unwrap();
    b.until("the job goes on", |i| i.ran.iter().any(|l| l == "G4 P0.1")).await;
    let ran = b.ran();
    let code: Vec<_> = ran.iter().take_while(|l| *l != "G4 P0.1").filter(|l| *l != "G4 P0").collect();
    assert_eq!(code, ["G91 G0 Z-10", "G4 P1", "G90", "M3 S8000"]);
}

/// Pause with a pause code sends no hold, and still ends an older yes to resume.
#[tokio::test]
async fn an_old_approved_resume_does_not_end_a_later_pause() {
    let _turn = TURN.lock().await;
    let (_b, svc) = connected().await;
    pause_and_resume_code(&svc, "M5", "").await;
    waiting_job(&svc).await;
    op(&svc, "job_pause", json!({})).await.unwrap();
    let id = approved_then(&svc, "job_resume", json!({})).await;
    op(&svc, "job_resume", json!({})).await.unwrap();
    op(&svc, "job_pause", json!({})).await.unwrap();
    let r = spawn(&svc, "job_resume", json!({ "approval_id": id }), Origin::Agent);
    tokio::time::sleep(S).await;
    r.abort();
    assert_eq!(svc.controller().state().job.state, JobState::Paused, "the old yes ended the new pause");
}

/// Each way on ends the hold first; the job stays at its tool change.
#[tokio::test]
async fn a_hold_at_a_tool_change_can_be_ended() {
    let _turn = TURN.lock().await;
    let (b, svc) = at_tool_change("pause", "G21 G90\nT2 M6\nG4 P0.1\n").await;
    for o in ["job_resume", "cycle_start", "toolchange_continue"] {
        held(&svc).await;
        let r = op(&svc, o, json!({})).await;
        tokio::time::sleep(S / 2).await;
        assert!(r.is_ok() && b.state() == "Idle", "{o}: {r:?}, machine {}", b.state());
        assert_eq!(svc.controller().state().job.state, JobState::Paused, "{o}");
    }
    assert!(!b.ran().iter().any(|l| l == "G4 P0.1"), "{:?}", b.ran());
}

/// The alarm keeps the relative mode of the probe, and so do Unlock and Home.
#[tokio::test]
async fn a_failed_probe_leaves_no_relative_mode() {
    let _turn = TURN.lock().await;
    for (o, a) in [("unlock", json!({})), ("home", json!({})), ("console_send", json!({ "line": "$X" }))] {
        let (b, svc) = connected().await;
        b.i.lock().unwrap().probe_misses = true;
        let r = op(&svc, "probe", json!({ "kind": "z" })).await;
        assert!(r.is_err(), "{r:?}");
        svc.controller().wait_for(5 * S, |s| s.status.state == "Alarm").await.unwrap();
        op(&svc, o, a).await.unwrap();
        let last = b.ran().iter().rev().find(|l| l.contains("G90") || l.contains("G91")).cloned();
        assert_eq!(last.as_deref(), Some("G90"), "{o}: the board ran {:?}", b.ran());
    }
}

/// Rotary mode changes the axes of the program: not while a job starts.
#[tokio::test]
async fn rotary_mode_cannot_change_while_a_job_starts() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    call(&svc, "config_set", json!({ "patch": { "automations": { "on_start": "G4 P2" } } })).await;
    call(&svc, "file_load_text", json!({ "name": "a.nc", "gcode": "G0 X1" })).await;
    let run = spawn(&svc, "job_run", json!({ "force": true }), Origin::Cli);
    b.until("start code", |i| i.ran.iter().any(|l| l == "G4 P2")).await;
    let r = op(&svc, "rotary_mode", json!({ "on": false })).await;
    run.await.unwrap().unwrap();
    call(&svc, "config_set", json!({ "patch": { "automations": { "on_start": "" } } })).await;
    assert!(r.as_ref().is_err_and(|e| e.contains("a job is starting")), "{r:?}");
}

/// No window reads the list here: the waiting call must find out by itself.
#[tokio::test]
async fn a_waiting_agent_hears_of_a_changed_macro_at_the_end_of_the_wait() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    // The wait is as long as the limit here, so "expired" would hide the reason.
    call(&svc, "policy_set", json!({ "policy": { "agent_confirm_motion": true, "require_homing": false, "block_out_of_bounds": true, "agent_max_jog_mm": 100.0, "approval_timeout_s": 2 } })).await;
    call(&svc, "macro_save", json!({ "name": "m", "gcode": "G0 X1" })).await;
    let t = spawn(&svc, "macro_run", json!({ "name": "m" }), Origin::Agent);
    tokio::time::sleep(S / 2).await;
    call(&svc, "macro_save", json!({ "name": "m", "gcode": "G0 X99" })).await;
    let e = tokio::time::timeout(5 * S, t).await.expect("an answer").unwrap().unwrap_err();
    assert!(e.contains("earlier version"), "{e}");
    assert!(!b.ran().iter().any(|l| l.starts_with("G0 X")));
}

/// The job rests at a pause and its resume code ran, but a hold ended that Resume.
async fn resume_code_ran_but_the_job_still_waits() -> (Board, Service) {
    let (b, svc) = connected().await;
    pause_and_resume_code(&svc, "M5", "M3 S8000\nG4 P1").await;
    waiting_job(&svc).await;
    op(&svc, "job_pause", json!({})).await.unwrap();
    let first = spawn(&svc, "job_resume", json!({}), Origin::Cli);
    b.until("resume code", |i| i.ran.iter().any(|l| l == "G4 P1")).await;
    held(&svc).await;
    op(&svc, "job_resume", json!({})).await.unwrap();
    assert!(first.await.unwrap().is_err());
    b.clear();
    (b, svc)
}

/// The spindle went off by hand after the resume code turned it on. xsender
/// cannot know what is right now: it says so once, then follows the person.
#[tokio::test]
async fn a_command_between_two_resumes_is_not_overlooked() {
    let _turn = TURN.lock().await;
    let (b, svc) = resume_code_ran_but_the_job_still_waits().await;
    call(&svc, "console_send", json!({ "line": "M5" })).await;
    let e = op(&svc, "job_resume", json!({})).await;
    assert!(e.as_ref().is_err_and(|e| e.contains("by hand")), "{e:?}; the board ran {:?}", b.ran());
    assert_eq!(b.ran(), ["M5"]);
    call(&svc, "console_send", json!({ "line": "M3 S8000" })).await;
    op(&svc, "job_resume", json!({})).await.unwrap();
    b.until("the job goes on", |i| i.ran.iter().any(|l| l == "G4 P0.1")).await;
    assert!(b.i.lock().unwrap().spindle);
}

#[tokio::test]
async fn a_changed_resume_code_is_not_cut_short() {
    let _turn = TURN.lock().await;
    let (b, svc) = resume_code_ran_but_the_job_still_waits().await;
    pause_and_resume_code(&svc, "M5", "M8\nG0 Z9\nM3 S9000").await;
    let e = op(&svc, "job_resume", json!({})).await;
    assert!(e.as_ref().is_err_and(|e| e.contains("by hand")), "{e:?}; the board ran {:?}", b.ran());
    assert_eq!(b.ran(), Vec::<String>::new());
}

#[tokio::test]
async fn the_code_after_a_tool_change_never_runs_twice() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    call(&svc, "config_set", json!({ "patch": { "toolchange": { "strategy": "code", "pre_code": "M5", "post_code": "G91 G0 Z-10\nG4 P1\nG90", "skip_dialog": false } } })).await;
    load_run(&svc, "G21 G90\nT2 M6\nG4 P0.1\n").await;
    b.until("pre code", |i| i.ran.iter().any(|l| l == "M5")).await;
    svc.controller().wait_for(10 * S, |s| matches!(s.job.pause_reason, Some(PauseReason::ToolChange { .. })) && s.status.state == "Idle").await.unwrap();
    tokio::time::sleep(S).await;
    b.clear();
    let first = spawn(&svc, "toolchange_continue", json!({}), Origin::Cli);
    b.until("post code", |i| i.ran.iter().any(|l| l == "G4 P1")).await;
    held(&svc).await;
    op(&svc, "toolchange_continue", json!({})).await.unwrap();
    assert!(first.await.unwrap().is_err(), "a hold came after the first Continue");
    op(&svc, "toolchange_continue", json!({})).await.unwrap();
    b.until("the job goes on", |i| i.ran.iter().any(|l| l == "G4 P0.1")).await;
    let ran = b.ran();
    let code: Vec<_> = ran.iter().take_while(|l| *l != "G4 P0.1").filter(|l| *l != "G4 P0").collect();
    assert_eq!(code, ["G91 G0 Z-10", "G4 P1", "G90"]);
}

#[tokio::test]
async fn an_unlock_in_a_macro_ends_relative_mode_too() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    b.i.lock().unwrap().probe_misses = true;
    call(&svc, "macro_save", json!({ "name": "u", "gcode": "$X" })).await;
    assert!(op(&svc, "probe", json!({ "kind": "z" })).await.is_err());
    svc.controller().wait_for(5 * S, |s| s.status.state == "Alarm").await.unwrap();
    op(&svc, "macro_run", json!({ "name": "u" })).await.unwrap();
    let last = b.ran().iter().rev().find(|l| l.contains("G90") || l.contains("G91")).cloned();
    assert_eq!(last.as_deref(), Some("G90"), "the board ran {:?}", b.ran());
}

/// The board answers `$$` only after the hold: show the last values read.
#[tokio::test]
async fn the_settings_can_be_read_in_a_hold() {
    let _turn = TURN.lock().await;
    let (_b, svc) = connected().await;
    held(&svc).await;
    let r = op(&svc, "settings_list", json!({ "filter": "110" })).await;
    assert!(r.as_ref().is_ok_and(|v| v.to_string().contains("3000")), "{r:?}");
}

/// After a dry run the rotary on the Y port still gets its A moves as Y.
#[tokio::test]
async fn a_dry_run_keeps_the_rotary_axis() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    call(&svc, "config_set", json!({ "patch": { "rotary": { "enabled": true, "port": "y_port" } } })).await;
    call(&svc, "file_load_text", json!({ "name": "a.nc", "gcode": "G21\nG0 A10" })).await;
    op(&svc, "job_dry_run", json!({ "check": true })).await.unwrap();
    b.clear();
    let r = op(&svc, "job_run", json!({ "force": true })).await;
    tokio::time::sleep(S).await;
    call(&svc, "config_set", json!({ "patch": { "rotary": { "enabled": false, "port": "auto" } } })).await;
    assert!(b.ran().contains(&"G0 Y10.000".into()), "{r:?}; the board ran {:?}", b.ran());
}

/// What is remembered about the code belongs to one tool change only.
#[tokio::test]
async fn the_code_after_a_tool_change_runs_at_each_tool_change() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected().await;
    call(&svc, "config_set", json!({ "patch": { "toolchange": { "strategy": "code", "pre_code": "M5", "post_code": "M3 S8000", "skip_dialog": false } } })).await;
    load_run(&svc, "G21 G90\nT1 M6\nG4 P0.1\nT2 M6\nG4 P0.2\n").await;
    for tool in [1, 2] {
        svc.controller().wait_for(10 * S, |s| matches!(s.job.pause_reason, Some(PauseReason::ToolChange { tool: t, .. }) if t == tool) && s.status.state == "Idle").await.unwrap();
        b.until("pre code", |i| i.ran.iter().filter(|l| *l == "M5").count() == tool as usize).await;
        tokio::time::sleep(S).await;
        op(&svc, "toolchange_continue", json!({})).await.unwrap();
    }
    b.until("the job goes on", |i| i.ran.iter().any(|l| l == "G4 P0.2")).await;
    let ran = b.ran();
    let seen: Vec<_> = ran.iter().filter(|l| ["M5", "M3 S8000", "G4 P0.1", "G4 P0.2"].contains(&l.as_str())).collect();
    assert_eq!(seen, ["M5", "M3 S8000", "G4 P0.1", "M5", "M3 S8000", "G4 P0.2"]);
}

/// Seen on the real TTC450: the person resumed the job in the window while an
/// agent's resume still waited; the request stayed open, so a late Allow
/// could act on a job that had gone on.
#[tokio::test]
async fn a_resume_request_ends_when_the_job_goes_on_without_it() {
    let _turn = TURN.lock().await;
    let (_b, svc) = cutting().await;
    op(&svc, "job_pause", json!({})).await.unwrap();
    svc.controller().wait_for(5 * S, |s| s.job.state == JobState::Paused && s.status.state.starts_with("Hold")).await.unwrap();
    let t = spawn(&svc, "job_resume", json!({}), Origin::Agent);
    tokio::time::timeout(5 * S, async { while svc.approvals().len() != 1 { tokio::time::sleep(S / 20).await } }).await.expect("the agent's request waits");
    op(&svc, "job_resume", json!({})).await.unwrap();
    svc.controller().wait_for(5 * S, |s| s.job.state == JobState::Running && s.status.state == "Run").await.unwrap();
    assert_eq!(svc.approvals().len(), 0, "nothing left to allow: the job already went on");
    let r = tokio::time::timeout(5 * S, t).await.expect("the agent gets an answer").unwrap();
    let e = r.unwrap_err();
    assert!(e.contains("went on") && !e.contains("denied"), "{e}");
}
