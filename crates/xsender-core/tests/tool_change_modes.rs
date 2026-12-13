//! Hazard H65: the job goes on after a tool change as it was before: feed,
//! feed mode, spindle and place. The board here tells its modes late or never.
mod common;
#[path = "common/fake_grbl11.rs"]
#[allow(dead_code)]
mod fake_grbl11;
use common::*;
use fake_grbl11::Board;
use serde_json::{json, Value};
use std::time::Duration;
use xsender_core::state::{JobState, PauseReason};
use xsender_core::{Controller, Origin, Service};

/// The tests share the settings file.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
const JOB: &str = "G21 G90\nM3 S8000\nG0 X1\nT2 M6\nG0 X2\nM5\n";

async fn op(svc: &Service, op: &str, a: Value) -> Result<Value, String> {
    svc.call(op, a, Origin::Cli).await.map_err(|e| format!("{e:#}"))
}

/// A job runs up to its tool change.
async fn at_the_change(hides_modes: bool) -> (Board, Service) {
    at_the_change_of(JOB, hides_modes).await
}

async fn at_the_change_of(job: &str, hides_modes: bool) -> (Board, Service) {
    let (b, svc) = run_to_the_change("fixed_sensor", job, move |i| i.hides_modes = hides_modes).await;
    b.until("the spindle stops for the change", |i| !i.spindle && i.ran.contains(&"M5".to_string())).await;
    if !hides_modes {
        ready(&svc).await;
    }
    (b, svc)
}

async fn run_to_the_change(strategy: &str, job: &str, set: impl FnOnce(&mut fake_grbl11::Inner) + Send + 'static) -> (Board, Service) {
    home_dir();
    let (b, svc) = (Board::start().await, Service::new(Controller::spawn()));
    call(&svc, "connect", json!({ "tcp": b.address })).await;
    call(&svc, "config_set", json!({ "patch": { "spindle_delay_s": 0.0, "toolchange": { "strategy": strategy,
        "sensor_position": [-254.0, -127.0, -25.4], "safe_z": -5.08, "move_to_manual": true, "manual_position": [-152.4, -50.8, -10.16] } } })).await;
    call(&svc, "home", json!({})).await;
    call(&svc, "file_load_text", json!({ "name": "two-tools.nc", "gcode": job })).await;
    b.clear();
    // The job starts on a good board, so the question before a job gets its answer;
    // `rx` then shows only what comes after it.
    b.i.lock().unwrap().at_next_line = Some(Box::new(|i| {
        i.rx.clear();
        set(i);
    }));
    call(&svc, "job_run", json!({ "force": true })).await;
    svc.controller().wait_for(Duration::from_secs(10), |s| matches!(s.job.pause_reason, Some(PauseReason::ToolChange { .. }))).await.unwrap();
    (b, svc)
}

/// The lines after the first one that is `from`.
fn after(b: &Board, from: &str) -> Vec<String> {
    b.ran().into_iter().skip_while(|l| l != from).skip(1).collect()
}

/// The program switched the spindle on after xsender last read the modes.
#[tokio::test]
async fn the_spindle_turns_again_before_the_job_goes_on() {
    let _turn = TURN.lock().await;
    let (b, svc) = at_the_change(false).await;
    b.until("the lift", |i| i.ran.iter().any(|l| l.starts_with("G53"))).await;
    op(&svc, "toolchange_continue", json!({ "force": true })).await.unwrap();
    svc.controller().wait_for(Duration::from_secs(10), |s| s.job.state == JobState::Completed).await.unwrap();
    let ran = after(&b, "M5");
    let cut = ran.iter().position(|l| l == "G0 X2").expect("the job went on");
    assert!(ran[..cut].contains(&"M3 S8000".to_string()), "{ran:?}");
}

/// The program set its feed after xsender last read the modes.
#[tokio::test]
async fn the_feed_stays_the_same_after_the_change() {
    let _turn = TURN.lock().await;
    let (b, svc) = at_the_change_of("G21 G90\nM3 S8000\nF600\nT2 M6\nG0 X2\nM5\n", false).await;
    b.until("the lift", |i| i.ran.iter().any(|l| l.starts_with("G53"))).await;
    op(&svc, "toolchange_continue", json!({ "force": true })).await.unwrap();
    svc.controller().wait_for(Duration::from_secs(10), |s| s.job.state == JobState::Completed).await.unwrap();
    let feed = b.i.lock().unwrap().feed;
    assert_eq!(feed, 600.0, "mm/min; ran {:?}", b.ran());
}

/// Not knowing the units, nothing moves, and the job does not go on.
#[tokio::test]
async fn a_change_without_known_units_moves_nothing() {
    let _turn = TURN.lock().await;
    let (b, svc) = at_the_change(true).await;
    b.clear();
    let r = op(&svc, "toolchange_continue", json!({ "force": true })).await;
    assert!(r.as_ref().is_err_and(|e| e.contains("stop the job")), "{r:?}");
    assert!(b.ran().is_empty(), "{:?}", b.ran());
    assert_eq!(svc.controller().state().job.state, JobState::Paused);
}

async fn ready(svc: &Service) {
    for _ in 0..500 {
        if call(svc, "toolchange_status", json!({})).await["active"] == json!(true) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the tool change never became ready");
}

#[tokio::test]
async fn one_lost_answer_does_not_block_the_job() {
    let _turn = TURN.lock().await;
    let (_b, svc) = run_to_the_change("fixed_sensor", JOB, |i| i.hides_modes_once = true).await;
    ready(&svc).await;
    op(&svc, "toolchange_continue", json!({ "force": true })).await.unwrap();
    svc.controller().wait_for(Duration::from_secs(10), |s| s.job.state == JobState::Completed).await.unwrap();
}

/// The hold is sent, but no report shows it yet: xsender refuses its own lines.
#[tokio::test]
async fn a_hold_as_the_change_starts_only_delays_the_spindle_stop_and_the_lift() {
    let _turn = TURN.lock().await;
    let (b, svc) = run_to_the_change("fixed_sensor", JOB, |i| i.late_modes = true).await;
    b.until("the question for the modes", |i| i.rx.contains(&"$G".to_string())).await;
    assert!(b.answer_waits());
    svc.controller().realtime(b'!').unwrap();
    b.until("the hold", |i| i.state == "Hold").await;
    b.answer_now();
    svc.controller().wait_for(Duration::from_secs(5), |s| s.on_hold()).await.unwrap();
    assert!(!b.ran().contains(&"M5".to_string()), "the hold came first: {:?}", b.ran());
    assert_eq!(call(&svc, "toolchange_status", json!({})).await["active"], json!(false), "not ready while the spindle turns");
    op(&svc, "toolchange_continue", json!({})).await.unwrap();
    b.until("the spindle stop and the lift", |i| !i.spindle && i.ran.contains(&"G53 G0 Z-5.08".to_string())).await;
    assert_eq!(svc.controller().state().job.state, JobState::Paused);
}

/// With G93, F100 means "be there in 1/100 minute".
#[tokio::test]
async fn the_touch_is_slow_in_a_job_with_inverse_time_feed() {
    let _turn = TURN.lock().await;
    let (b, svc) = run_to_the_change("standard", "G21 G90 G93\nM3 S8000\nT2 M6\nG0 X2\nM5\n", |i| i.touches = true).await;
    ready(&svc).await;
    b.until("the spindle stop", |i| !i.spindle).await;
    op(&svc, "toolchange_step", json!({ "step": "probe_plate" })).await.unwrap();
    let ran = b.ran();
    let touch = ran.iter().position(|l| l.starts_with("G38.2")).expect("a touch");
    let mode = ran[..touch].iter().flat_map(|l| l.split_whitespace()).rfind(|w| ["G93", "G94"].contains(w));
    assert_eq!(mode, Some("G94"), "{ran:?}");
    op(&svc, "toolchange_continue", json!({})).await.unwrap();
    svc.controller().wait_for(Duration::from_secs(10), |s| s.job.state == JobState::Completed).await.unwrap();
    assert_eq!(b.i.lock().unwrap().feed_mode, "G93", "the job goes on in its own mode");
}

#[tokio::test]
async fn feed_per_turn_comes_back_after_the_change() {
    let _turn = TURN.lock().await;
    let (b, svc) = run_to_the_change("standard", "G21 G90 G95\nM3 S8000\nF0.1\nT2 M6\nG0 X2\nM5\n", |_| {}).await;
    ready(&svc).await;
    op(&svc, "toolchange_continue", json!({ "force": true })).await.unwrap();
    svc.controller().wait_for(Duration::from_secs(10), |s| s.job.state == JobState::Completed).await.unwrap();
    let i = b.i.lock().unwrap();
    assert_eq!((i.feed_mode.as_str(), i.feed), ("G95", 0.1), "{:?}", i.ran);
}

/// The override is still on, so the board applies it to the S word again.
#[tokio::test]
async fn a_spindle_override_does_not_count_twice() {
    let _turn = TURN.lock().await;
    let (b, svc) = run_to_the_change("standard", "G21 G90\nM3 S8000\nG4 P1\nT2 M6\nG0 X2\nM5\n", |i| i.overridden_rpm = Some(4000)).await;
    ready(&svc).await;
    op(&svc, "toolchange_continue", json!({ "force": true })).await.unwrap();
    svc.controller().wait_for(Duration::from_secs(10), |s| s.job.state == JobState::Completed).await.unwrap();
    let speeds: Vec<_> = b.ran().into_iter().filter(|l| l.starts_with("M3")).collect();
    assert_eq!(speeds, ["M3 S8000", "M3 S8000"]);
}

/// The touch leaves G90 and G94, and Pause puts no mode back.
#[tokio::test]
async fn the_plate_is_refused_when_pause_would_not_put_the_modes_back() {
    let _turn = TURN.lock().await;
    for mode in ["G91", "G93", "G95"] {
        let (b, svc) = run_to_the_change("pause", &format!("G21 {mode}\nT2 M6\nG0 X2\n"), |i| i.touches = true).await;
        ready(&svc).await;
        b.clear();
        let r = op(&svc, "toolchange_step", json!({ "step": "probe_plate" })).await;
        assert!(r.as_ref().is_err_and(|e| e.contains("does not put them back")), "{mode}: {r:?}");
        assert!(b.ran().is_empty(), "{:?}", b.ran());
    }
}

/// Somebody moves the machine while xsender still asks for the modes.
#[tokio::test]
async fn the_job_goes_back_to_where_it_stopped_not_to_where_a_jog_went() {
    let _turn = TURN.lock().await;
    let (b, svc) = run_to_the_change("standard", JOB, |i| i.hides_modes = true).await;
    b.until("the question for the modes", |i| i.rx.contains(&"$G".to_string())).await;
    b.i.lock().unwrap().x = Some(-40.0);
    svc.controller().wait_for(Duration::from_secs(5), |s| s.status.mpos[0] == -40.0).await.unwrap();
    b.i.lock().unwrap().hides_modes = false;
    ready(&svc).await;
    assert_eq!(call(&svc, "toolchange_status", json!({})).await["resume_wpos"], json!([-10.0, -10.0, -20.0]));
}

#[tokio::test]
async fn the_plate_still_works_with_pause_in_a_job_in_mm() {
    let _turn = TURN.lock().await;
    let (_b, svc) = run_to_the_change("pause", "G21 G90\nT2 M6\nG0 X2\n", |i| i.touches = true).await;
    ready(&svc).await;
    op(&svc, "toolchange_step", json!({ "step": "probe_plate" })).await.unwrap();
}

#[tokio::test]
async fn no_step_moves_before_the_change_is_ready() {
    let _turn = TURN.lock().await;
    let (b, svc) = run_to_the_change("fixed_sensor", JOB, |i| { i.late_modes = true; i.touches = true; }).await;
    b.until("the question for the modes", |i| i.rx.contains(&"$G".to_string())).await;
    b.clear();
    let r = tokio::time::timeout(Duration::from_secs(2), op(&svc, "toolchange_step", json!({ "step": "probe_plate" }))).await;
    assert!(r.as_ref().is_ok_and(|r| r.as_ref().is_err_and(|e| e.contains("not ready"))), "{r:?}; rx {:?}", b.rx());
    assert!(b.ran().is_empty(), "{:?}", b.ran());
}

#[tokio::test]
async fn a_good_touch_needs_no_answer_about_the_modes() {
    let _turn = TURN.lock().await;
    let (b, svc) = run_to_the_change("standard", JOB, |i| i.touches = true).await;
    ready(&svc).await;
    b.until("the spindle stop", |i| !i.spindle).await;
    b.i.lock().unwrap().hides_modes = true;
    let r = op(&svc, "toolchange_step", json!({ "step": "probe_plate" })).await;
    assert!(r.is_ok(), "{r:?}");
}

#[tokio::test]
async fn a_new_job_forgets_the_change_of_a_stopped_one() {
    let _turn = TURN.lock().await;
    let (b, svc) = run_to_the_change("standard", JOB, |_| {}).await;
    ready(&svc).await;
    b.until("the spindle stop", |i| !i.spindle).await;
    op(&svc, "job_stop", json!({})).await.unwrap();
    svc.controller().wait_for(Duration::from_secs(10), |s| s.job.state == JobState::Stopped && s.is_idle()).await.unwrap();
    call(&svc, "file_load_text", json!({ "name": "long.nc", "gcode": "G21 G90\nG1 X5 F100\n" })).await;
    call(&svc, "job_run", json!({ "force": true })).await;
    b.until("the cut", |i| i.state == "Run").await;
    assert_eq!(call(&svc, "toolchange_status", json!({})).await["active"], json!(false));
    op(&svc, "job_stop", json!({})).await.unwrap();
}

/// The spindle is off and the tool is not at its place.
#[tokio::test]
async fn resume_and_cycle_start_do_not_go_around_the_change() {
    let _turn = TURN.lock().await;
    let (b, svc) = run_to_the_change("standard", JOB, |_| {}).await;
    ready(&svc).await;
    b.clear();
    for name in ["job_resume", "cycle_start"] {
        let r = op(&svc, name, json!({})).await;
        assert!(r.as_ref().is_err_and(|e| e.contains("set Z for the new tool")), "{name}: {r:?}");
    }
    assert!(b.ran().is_empty(), "{:?}", b.ran());
    op(&svc, "toolchange_step", json!({ "step": "zero_here" })).await.unwrap();
    op(&svc, "job_resume", json!({})).await.unwrap();
    svc.controller().wait_for(Duration::from_secs(10), |s| s.job.state == JobState::Completed).await.unwrap();
    let ran = b.ran();
    let (on, cut) = (ran.iter().position(|l| l == "M3 S8000"), ran.iter().position(|l| l == "G0 X2"));
    assert!(on.is_some() && on < cut, "{ran:?}");
}

/// Every measuring step leaves G90 and G94; the way to the change position only G90.
#[tokio::test]
async fn no_step_changes_the_modes_when_pause_would_not_put_them_back() {
    let _turn = TURN.lock().await;
    for (mode, name, a) in [
        ("G91", "toolchange_step", json!({ "step": "manual_location" })),
        ("G91", "toolchange_step", json!({ "step": "probe_initial" })),
        ("G93", "toolchange_step", json!({ "step": "probe_length" })),
        ("G91", "toolchange_step", json!({ "step": "probe_new" })),
        ("G95", "tool_length_probe", json!({})),
    ] {
        let (b, svc) = run_to_the_change("pause", &format!("G21 {mode}\nT2 M6\nG0 X2\n"), |i| i.touches = true).await;
        ready(&svc).await;
        b.clear();
        let r = op(&svc, name, a.clone()).await;
        assert!(r.as_ref().is_err_and(|e| e.contains("does not put them back")), "{mode} {name} {a}: {r:?}");
        assert!(b.ran().is_empty(), "{:?}", b.ran());
    }
    let (_b, svc) = run_to_the_change("pause", "G21 G90 G93\nT2 M6\nG0 X2\n", |_| {}).await;
    ready(&svc).await;
    op(&svc, "toolchange_step", json!({ "step": "manual_location" })).await.unwrap();
}

#[tokio::test]
async fn a_second_resume_hears_that_the_job_is_on_its_way() {
    let _turn = TURN.lock().await;
    let (b, svc) = run_to_the_change("standard", JOB, |_| {}).await;
    ready(&svc).await;
    op(&svc, "toolchange_step", json!({ "step": "zero_here" })).await.unwrap();
    b.i.lock().unwrap().rx.clear();
    b.i.lock().unwrap().reads_no_lines = true;
    let first = tokio::spawn({
        let svc = svc.clone();
        async move { op(&svc, "job_resume", json!({})).await }
    });
    b.until("the way back", |i| i.rx.contains(&"G21 G90".to_string())).await;
    let r = op(&svc, "job_resume", json!({})).await;
    assert!(r.as_ref().is_err_and(|e| e.contains("already on its way")), "{r:?}");
    b.i.lock().unwrap().reads_no_lines = false;
    first.await.unwrap().unwrap();
}
