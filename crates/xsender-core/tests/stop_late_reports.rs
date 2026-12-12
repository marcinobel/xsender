//! Hazard H25: a job stop must not reset a moving machine. Status reports can
//! be older than the feed hold; these tests force that order with a fake board.

mod common;
use common::fake_late_grbl::{self, FakeLateGrbl};
use std::sync::Arc;
use std::time::Duration;
use xsender_core::controller::{Event, ToolChangeMode};
use xsender_core::state::JobState;
use xsender_core::{Controller, JobSpec, MachineState, RunOptions, Target};

const T: Duration = Duration::from_secs(20);

async fn connected() -> (FakeLateGrbl, Controller) {
    let board = fake_late_grbl::start().await;
    let c = Controller::spawn();
    c.connect(Target::Tcp { address: board.address.clone() }).await.expect("connect");
    (board, c)
}

async fn run_job(c: &Controller) {
    let lines = Arc::new(vec!["G21 G90".to_string(), "G1 X100 F600".to_string()]);
    c.load(JobSpec { name: "long".into(), lines, estimated_seconds: 10.0 }).await.unwrap();
    c.run(RunOptions { start_line: 1, ..Default::default() }).await.unwrap();
}

async fn running_job() -> (FakeLateGrbl, Controller) {
    let (board, c) = connected().await;
    run_job(&c).await;
    (board, c)
}

async fn pause(c: &Controller) {
    c.wait_for(T, |s| s.status.state == "Run").await.expect("job runs");
    c.pause().await.unwrap();
    c.wait_for(T, |s| s.status.state == "Hold" && s.status.substate == Some(0)).await.expect("held");
}

async fn homing_started(board: &FakeLateGrbl) {
    tokio::time::timeout(T, async {
        while *board.homing.lock().unwrap() == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("homing started");
}

/// Stops the job and returns the first state reported after the board's reset.
async fn stop(c: &Controller) -> MachineState {
    let mut ev = c.subscribe();
    c.stop().await.unwrap();
    let restarted = async {
        while !matches!(ev.recv().await.expect("event"), Event::Console { dir, text } if dir == "in" && text.starts_with("Grbl ")) {}
    };
    tokio::time::timeout(T, restarted).await.expect("the board restarts after the reset");
    let seen = c.state().status.seq;
    c.wait_for(T, |s| s.status.seq > seen).await.expect("a report after the reset")
}

#[tokio::test]
async fn stop_ignores_an_idle_report_from_before_the_job_moved() {
    let (board, c) = running_job().await;
    // The last report still says Idle: the board has not read the job yet.
    assert_eq!(c.state().status.state, "Idle");
    let s = stop(&c).await;
    assert_eq!(*board.reset_in.lock().unwrap(), ["Hold:0"], "state of the machine at the reset");
    assert_eq!(s.status.state, "Idle", "{:?}", s.alarm);
    assert_eq!(s.job.state, JobState::Stopped);
}

#[tokio::test]
async fn stop_ignores_a_hold_report_from_before_the_resume() {
    let (board, c) = running_job().await;
    pause(&c).await;
    c.resume().await.unwrap();
    // The last report still says Hold:0, but the machine is about to move.
    let s = stop(&c).await;
    assert_eq!(*board.reset_in.lock().unwrap(), ["Hold:0"], "state of the machine at the reset");
    assert_eq!(s.status.state, "Idle", "{:?}", s.alarm);
    assert_eq!(s.job.state, JobState::Stopped);
}

/// The board answers one `?` for the whole homing cycle. The questions it
/// skipped must not hold back a later stop until the 10 s fallback.
#[tokio::test]
async fn stop_is_not_late_after_a_silent_homing_cycle() {
    let (board, c) = connected().await;
    c.send_line("$H", T).await.expect("homed");
    c.wait_for(T, |s| s.status.state == "Idle").await.unwrap();
    run_job(&c).await;
    c.wait_for(T, |s| s.status.state == "Run").await.expect("job runs");
    let asked = std::time::Instant::now();
    c.stop().await.unwrap();
    c.wait_for(T, |s| s.job.state == JobState::Stopped).await.expect("job stopped");
    let took = asked.elapsed();
    // LAG + SLOW_DOWN is 3.5 s; the fallback would take 10 s.
    assert!(took < Duration::from_secs(7), "the stop took {took:?}");
    c.wait_for(T, |s| s.status.state == "Idle").await.expect("no alarm after the stop");
    assert_eq!(*board.reset_in.lock().unwrap(), ["Hold:0"], "state of the machine at the reset");
}

#[tokio::test]
async fn a_second_stop_does_not_reset_the_moving_machine() {
    let (board, c) = running_job().await;
    c.wait_for(T, |s| s.status.state == "Run").await.expect("job runs");
    c.stop().await.unwrap();
    let s = stop(&c).await;
    assert_eq!(*board.reset_in.lock().unwrap(), ["Hold:0"], "state of the machine at the reset");
    assert_eq!(s.status.state, "Idle", "{:?}", s.alarm);
    assert_eq!(s.job.state, JobState::Stopped);
}

/// "Stop now" ends the job at once. The job stop that was still waiting must
/// not send its own reset later, into whatever the machine does next.
#[tokio::test]
async fn a_soft_reset_ends_a_waiting_stop() {
    let (board, c) = running_job().await;
    pause(&c).await;
    c.stop().await.unwrap();
    c.realtime(0x18).unwrap();
    c.wait_for(T, |s| s.status.state == "Idle").await.expect("reset done");
    // More reports than the stop could still wait for, then a line as marker.
    let seen = c.state().status.seq;
    c.wait_for(T, |s| s.status.seq > seen + 10).await.expect("reports");
    c.send_line("G4 P0", T).await.expect("no second reset drops this line");
    assert_eq!(*board.reset_in.lock().unwrap(), ["Hold:0"], "one reset only");
}

/// A slow board may act on the hold only after the 10 s fallback. The fallback
/// must not reset it just when it starts to slow down.
#[tokio::test]
async fn the_fallback_does_not_reset_a_board_that_has_not_seen_the_hold_yet() {
    let (board, c) = running_job().await;
    c.wait_for(T, |s| s.status.state == "Run").await.expect("job runs");
    // Fall behind in steps shorter than the 5 s of silence that end the link.
    for lag in [4, 7, 10, 12] {
        *board.lag.lock().unwrap() = Duration::from_secs(lag);
        let seen = c.state().status.seq;
        // Over 12 s of 5 reports a second: the next ones come with the new lag.
        c.wait_for(Duration::from_secs(40), |s| s.status.seq > seen + 65).await.expect("reports go on");
    }
    c.stop().await.unwrap();
    // The hold lands in 12 s; everything sent after it lands right behind it.
    *board.lag.lock().unwrap() = Duration::ZERO;
    let s = c.wait_for(Duration::from_secs(40), |s| matches!(s.status.state.as_str(), "Idle" | "Alarm")).await.expect("reset done");
    assert_eq!(*board.reset_in.lock().unwrap(), ["Hold:0"], "state of the machine at the reset");
    assert_eq!(s.status.state, "Idle", "{:?}", s.alarm);
    assert_eq!(s.job.state, JobState::Stopped);
}

/// A board that never reports that it came to rest is reset by the fallback.
#[tokio::test]
async fn the_fallback_ends_a_stop_on_a_board_that_never_reports_rest() {
    let (board, c) = running_job().await;
    *board.slow_down.lock().unwrap() = Duration::from_secs(600);
    c.wait_for(T, |s| s.status.state == "Run").await.expect("job runs");
    let asked = std::time::Instant::now();
    c.stop().await.unwrap();
    c.wait_for(T, |s| s.job.state == JobState::Stopped).await.expect("the fallback ends the stop");
    let took = asked.elapsed();
    assert!(took >= Duration::from_secs(10), "the hold had only {took:?}");
    c.wait_for(T, |s| s.status.state == "Alarm").await.expect("the reset arrived");
    assert_eq!(*board.reset_in.lock().unwrap(), ["Hold:1"], "state of the machine at the reset");
}

/// A person homes the machine while a job waits for a tool change, then presses
/// Stop job. The board sends no reports and ignores `!` while it homes, so only
/// a reset at once stops the axes. The position is not valid then anyway.
#[tokio::test]
async fn stop_interrupts_homing_in_a_paused_job() {
    let (board, c) = connected().await;
    let lines = Arc::new(vec!["G21 G90".to_string(), "T2 M6".to_string(), "G1 X100 F600".to_string()]);
    c.load(JobSpec { name: "tools".into(), lines, estimated_seconds: 10.0 }).await.unwrap();
    c.run(RunOptions { start_line: 1, tool_change: ToolChangeMode::Pause, ..Default::default() }).await.unwrap();
    c.wait_for(T, |s| s.job.state == JobState::Paused).await.expect("paused for the tool");
    let homing = tokio::spawn({
        let c = c.clone();
        async move { c.send_line("$H", T).await }
    });
    // The line is on its way to the board: homing starts LAG later.
    homing_started(&board).await;
    c.stop().await.unwrap();
    c.wait_for(T, |s| s.status.state == "Alarm").await.expect("an alarm after the cut homing");
    assert_eq!(*board.reset_in.lock().unwrap(), ["Home"], "state of the machine at the reset");
    assert_eq!(c.state().job.state, JobState::Stopped);
    assert!(homing.await.unwrap().is_err(), "the homing did not finish");
}

/// A cycle start that lands between the rest and the reset would move the
/// machine again, and the reset would then hit it while it moves.
#[tokio::test]
async fn a_cycle_start_during_a_stop_does_not_move_the_machine() {
    let (board, c) = running_job().await;
    c.wait_for(T, |s| s.status.state == "Run").await.expect("job runs");
    c.stop().await.unwrap();
    while c.state().job.state == JobState::Stopping {
        let _ = c.realtime(b'~');
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    c.wait_for(T, |s| s.status.state != "Hold" && s.status.state != "Run").await.expect("reset done");
    assert_eq!(*board.reset_in.lock().unwrap(), ["Hold:0"], "state of the machine at the reset");
}

/// A homing line in the program waits in the board's buffer while the moves
/// before it still cut: Stop must slow down first, not reset at full speed.
#[tokio::test]
async fn stop_slows_down_when_homing_only_waits_behind_moves() {
    let (board, c) = connected().await;
    let lines = Arc::new(vec!["G21 G90".to_string(), "G1 X100 F600".to_string(), "$H".to_string()]);
    c.load(JobSpec { name: "homes".into(), lines, estimated_seconds: 10.0 }).await.unwrap();
    c.run(RunOptions { start_line: 1, ..Default::default() }).await.unwrap();
    let s = stop(&c).await;
    assert_eq!(*board.reset_in.lock().unwrap(), ["Hold:0"], "state of the machine at the reset");
    assert_eq!(s.status.state, "Idle", "{:?}", s.alarm);
}

/// Homing sent while a paused machine still slows down has not started: the
/// board refuses it. Stop must wait for the machine to come to rest.
#[tokio::test]
async fn stop_waits_when_homing_was_sent_to_a_machine_that_slows_down() {
    let (board, c) = running_job().await;
    c.wait_for(T, |s| s.status.state == "Run").await.expect("job runs");
    c.pause().await.unwrap();
    let homing = tokio::spawn({
        let c = c.clone();
        async move { c.send_line("$H", T).await }
    });
    let mut ev = c.subscribe();
    while !matches!(ev.recv().await.expect("event"), Event::Console { dir, text } if dir == "out" && text == "$H") {}
    let s = stop(&c).await;
    assert_eq!(*board.reset_in.lock().unwrap(), ["Hold:0"], "state of the machine at the reset");
    assert_eq!(s.status.state, "Idle", "{:?}", s.alarm);
    assert!(homing.await.unwrap().is_err(), "the board did not home");
}

/// The program homes after its moves. No report comes between the last move and
/// the silent homing, so the last one still says Run.
#[tokio::test]
async fn stop_interrupts_the_homing_of_a_program() {
    let (board, c) = connected().await;
    let lines = Arc::new(vec!["G21 G90".to_string(), "G1 X100 F600".to_string(), "M5".to_string(), "$H".to_string()]);
    c.load(JobSpec { name: "homes".into(), lines, estimated_seconds: 10.0 }).await.unwrap();
    c.run(RunOptions { start_line: 1, ..Default::default() }).await.unwrap();
    homing_started(&board).await;
    assert_eq!(c.state().status.state, "Run", "the last report is from before the homing");
    c.stop().await.unwrap();
    c.wait_for(T, |s| s.job.state == JobState::Stopped).await.expect("job stopped");
    c.wait_for(T, |s| s.status.state == "Alarm").await.expect("an alarm after the cut homing");
    assert_eq!(*board.reset_in.lock().unwrap(), ["Home"], "state of the machine at the reset");
}
