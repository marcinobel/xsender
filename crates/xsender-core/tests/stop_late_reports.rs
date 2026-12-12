//! Hazard H25: a stop, with or without a job, must not reset a moving machine. Status reports can
//! be older than the feed hold; these tests force that order with a fake board.

mod common;
use common::fake_late_grbl::{self, FakeLateGrbl};
use std::sync::Arc;
use std::time::Duration;
use xsender_core::controller::{Event, ToolChangeMode};
use xsender_core::state::JobState;
use serde_json::json;
use xsender_core::{Controller, JobSpec, MachineState, Origin, RunOptions, Service, Target};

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

/// Stops the machine and returns the first state reported after the board's reset.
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

// Stop with no job running: the same rules, for a move typed by hand, a jog or
// a homing.

/// Starts a long move without a job and waits until the machine reports it.
async fn moving_without_a_job() -> (FakeLateGrbl, Controller) {
    let (board, c) = connected().await;
    c.send_line("G1 X100 F600", T).await.expect("move accepted");
    c.wait_for(T, |s| s.status.state == "Run").await.expect("moving");
    (board, c)
}

async fn jogging() -> (FakeLateGrbl, Controller) {
    let (board, c) = connected().await;
    c.send_line("$J=G91 X100 F600", T).await.expect("jog accepted");
    c.wait_for(T, |s| s.status.state == "Jog").await.expect("jogging");
    (board, c)
}

#[tokio::test]
async fn stop_without_a_job_resets_only_at_rest() {
    let (board, c) = moving_without_a_job().await;
    let s = stop(&c).await;
    assert_eq!(*board.reset_in.lock().unwrap(), ["Hold:0"], "state of the machine at the reset");
    assert_eq!(s.status.state, "Idle", "{:?}", s.alarm);
    assert_eq!(s.job.state, JobState::None, "no job appears out of nothing");
}

#[tokio::test]
async fn stop_without_a_job_ignores_an_older_idle_report() {
    let (board, c) = connected().await;
    c.send_line("G1 X100 F600", T).await.expect("move accepted");
    assert_eq!(c.state().status.state, "Idle", "no report shows the move yet");
    let s = stop(&c).await;
    assert_eq!(*board.reset_in.lock().unwrap(), ["Hold:0"], "state of the machine at the reset");
    assert_eq!(s.status.state, "Idle", "{:?}", s.alarm);
}

#[tokio::test]
async fn stop_brings_a_jog_to_rest_before_the_reset() {
    let (board, c) = jogging().await;
    let s = stop(&c).await;
    assert_eq!(*board.reset_in.lock().unwrap(), ["Idle"], "state of the machine at the reset");
    assert_eq!(s.status.state, "Idle", "{:?}", s.alarm);
}

/// grblHAL ignores the hold while it jogs, so the jog cancel must not wait for
/// the first report from after the hold: the machine would move on until then.
#[tokio::test]
async fn stop_cancels_a_jog_at_once() {
    let (_board, c) = jogging().await;
    let mut ev = c.subscribe();
    c.stop().await.unwrap();
    let mut sent = vec![];
    while let Ok(e) = ev.try_recv() {
        if let Event::Console { dir, text } = e
            && dir == "out"
        {
            sent.push(text);
        }
    }
    // The second hold comes from the stop itself: a resume that was already
    // waiting may have undone the first one.
    assert_eq!(sent, ["! (feed hold)", "! (feed hold)", "jog cancel"], "sent before the stop replied");
}

/// The board has more jogs than its planner holds. One jog cancel ends only the
/// planned ones; the rest would start again behind it.
#[tokio::test]
async fn stop_also_ends_the_jogs_that_wait_in_the_board() {
    let (board, c) = connected().await;
    *board.slow_down.lock().unwrap() = Duration::from_millis(500);
    let jogs: Vec<_> = (0..20)
        .map(|_| {
            let c = c.clone();
            tokio::spawn(async move { c.send_line("$J=G91X9F99", T).await })
        })
        .collect();
    c.wait_for(T, |s| s.status.state == "Jog").await.expect("jogging");
    // Time for the planner to fill: every jog is sent within two round trips.
    tokio::time::sleep(Duration::from_secs(3)).await;
    let s = stop(&c).await;
    assert_eq!(*board.reset_in.lock().unwrap(), ["Idle"], "state of the machine at the reset");
    assert_eq!(s.status.state, "Idle", "{:?}", s.alarm);
    for j in jogs {
        let _ = j.await.unwrap();
    }
}

/// More jogs than the planner and the input of the board hold together: the rest
/// waits in xsender. It must not follow when the stop makes room in the board.
#[tokio::test]
async fn stop_sends_no_line_that_still_waits_in_xsender() {
    let (board, c) = connected().await;
    *board.slow_down.lock().unwrap() = Duration::from_millis(500);
    let mut ev = c.subscribe();
    let jogs: Vec<_> = (0..60)
        .map(|_| {
            let c = c.clone();
            tokio::spawn(async move { c.send_line("$J=G91X9F99", T).await })
        })
        .collect();
    c.wait_for(T, |s| s.status.state == "Jog").await.expect("jogging");
    tokio::time::sleep(Duration::from_secs(3)).await;
    let sent = |ev: &mut tokio::sync::broadcast::Receiver<Event>| {
        let mut n = 0;
        while let Ok(e) = ev.try_recv() {
            n += matches!(e, Event::Console { dir, text } if dir == "out" && text.starts_with("$J=")) as usize;
        }
        n
    };
    let before = sent(&mut ev);
    assert!((16..60).contains(&before), "some jogs wait in the board and some in xsender: {before} sent");
    stop(&c).await;
    assert_eq!(sent(&mut ev), 0, "jogs sent after the stop");
    assert_eq!(*board.reset_in.lock().unwrap(), ["Idle"], "state of the machine at the reset");
    for j in jogs {
        let _ = j.await.unwrap();
    }
}

/// The board ignores the hold while it homes: only a reset stops the axes.
#[tokio::test]
async fn stop_interrupts_homing_without_a_job() {
    let (board, c) = connected().await;
    let homing = tokio::spawn({
        let c = c.clone();
        async move { c.send_line("$H", T).await }
    });
    homing_started(&board).await;
    c.stop().await.unwrap();
    c.wait_for(T, |s| s.status.state == "Alarm").await.expect("an alarm after the cut homing");
    assert_eq!(*board.reset_in.lock().unwrap(), ["Home"], "state of the machine at the reset");
    assert!(homing.await.unwrap().is_err(), "the homing did not finish");
}

/// Nothing may move the machine between the rest and the reset.
#[tokio::test]
async fn nothing_new_starts_while_a_stop_without_a_job_waits() {
    common::home_dir();
    let (board, c) = connected().await;
    let svc = Service::new(c.clone());
    let lines = Arc::new(vec!["G1 X1 F600".to_string()]);
    c.load(JobSpec { name: "next".into(), lines, estimated_seconds: 1.0 }).await.unwrap();
    c.send_line("G1 X100 F600", T).await.expect("move accepted");
    c.wait_for(T, |s| s.status.state == "Run").await.expect("moving");
    // Stop and resume work for an agent without approval, so they reach the guard.
    svc.call("job_stop", json!({}), Origin::Agent).await.expect("an agent can always stop");
    let refused = "the machine is stopping; wait until it has stopped";
    let text = |e: anyhow::Error| format!("{e:#}");
    assert_eq!(c.send_line("G1 X5 F600", T).await.map_err(text).unwrap_err(), refused, "a line");
    assert_eq!(c.run(RunOptions { start_line: 1, ..Default::default() }).await.map_err(text).unwrap_err(), refused, "a job");
    assert_eq!(c.resume().await.map_err(text).unwrap_err(), refused, "a resume");
    assert_eq!(svc.call("cycle_start", json!({}), Origin::Cli).await.map_err(text).unwrap_err(), refused, "the cycle start operation");
    tokio::time::timeout(T, async {
        while board.reset_in.lock().unwrap().is_empty() {
            let _ = c.realtime(b'~');
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the stop resets the board");
    assert_eq!(*board.reset_in.lock().unwrap(), ["Hold:0"], "state of the machine at the reset");
    // The stop is over: lines work again.
    c.wait_for(T, |s| s.status.state == "Idle").await.expect("reset done");
    c.send_line("G4 P0", T).await.expect("the machine takes lines again");
}

/// A hold puts a resting classic Grbl board into Hold too. Stop must not leave
/// it there, waiting for a cycle start.
#[tokio::test]
async fn stop_on_a_resting_machine_leaves_it_idle() {
    let (board, c) = connected().await;
    let s = stop(&c).await;
    assert_eq!(*board.reset_in.lock().unwrap(), ["Hold:0"], "state of the machine at the reset");
    assert_eq!(s.status.state, "Idle", "{:?}", s.alarm);
}

/// In an alarm nothing moves and the hold changes nothing, so there is nothing
/// to clear: the alarm stays for the person to read.
#[tokio::test]
async fn stop_in_an_alarm_sends_no_reset() {
    let (board, c) = moving_without_a_job().await;
    c.realtime(0x18).unwrap();
    c.wait_for(T, |s| s.status.state == "Alarm").await.expect("a reset in motion gives an alarm");
    c.stop().await.unwrap();
    let seen = c.state().status.seq;
    c.wait_for(T, |s| s.status.seq > seen + 10).await.expect("reports");
    c.send_line("$I", T).await.expect("the stop is over and no reset drops this line");
    assert_eq!(*board.reset_in.lock().unwrap(), ["Run"], "only the reset of this test");
}

#[tokio::test]
async fn a_soft_reset_ends_a_waiting_stop_without_a_job() {
    let (board, c) = moving_without_a_job().await;
    c.stop().await.unwrap();
    c.realtime(0x18).unwrap();
    c.wait_for(T, |s| s.status.state == "Alarm").await.expect("the reset in motion arrived");
    let seen = c.state().status.seq;
    c.wait_for(T, |s| s.status.seq > seen + 10).await.expect("reports");
    c.send_line("$I", T).await.expect("no second reset drops this line");
    assert_eq!(*board.reset_in.lock().unwrap(), ["Hold:1"], "one reset only");
}

#[tokio::test]
async fn the_fallback_ends_a_stop_without_a_job() {
    let (board, c) = moving_without_a_job().await;
    *board.slow_down.lock().unwrap() = Duration::from_secs(600);
    let asked = std::time::Instant::now();
    c.stop().await.unwrap();
    c.wait_for(T, |s| s.status.state == "Alarm").await.expect("the fallback resets the board");
    let took = asked.elapsed();
    assert!(took >= Duration::from_secs(10), "the hold had only {took:?}");
    assert_eq!(*board.reset_in.lock().unwrap(), ["Hold:1"], "state of the machine at the reset");
}

/// grblHAL ignores the hold while it jogs, so the jog cancel must end the jog.
#[tokio::test]
async fn stop_ends_a_jog_on_a_board_that_ignores_the_hold() {
    let (board, c) = connected().await;
    *board.hold_ignored_in_jog.lock().unwrap() = true;
    c.send_line("$J=G91 X100 F600", T).await.expect("jog accepted");
    c.wait_for(T, |s| s.status.state == "Jog").await.expect("jogging");
    let s = stop(&c).await;
    assert_eq!(*board.reset_in.lock().unwrap(), ["Idle"], "state of the machine at the reset");
    assert_eq!(s.status.state, "Idle", "{:?}", s.alarm);
}

/// The hold of a stop overtakes a resume that already waits in xsender, so the
/// resume undoes it. The machine must not cut on until the fallback.
#[tokio::test]
async fn a_resume_just_before_the_stop_does_not_undo_it() {
    let (board, c) = running_job().await;
    pause(&c).await;
    // One thread: both are queued before the controller runs.
    let (resumed, stopped) = tokio::join!(c.resume(), c.stop());
    resumed.expect("the resume came first");
    stopped.expect("stop");
    c.wait_for(T, |s| s.job.state == JobState::Stopped).await.expect("job stopped");
    c.wait_for(T, |s| matches!(s.status.state.as_str(), "Idle" | "Alarm")).await.expect("reset done");
    assert_eq!(*board.reset_in.lock().unwrap(), ["Hold:0"], "state of the machine at the reset");
}

/// The reset puts a classic board back on G54. xsender must show that and say
/// so, or the next job cuts at a zero nobody expects (H12). It must not select
/// the old offset by itself: the last `$G` can be older than the last G54-G59.
#[tokio::test]
async fn stop_without_a_job_shows_the_work_offset_after_the_reset() {
    let (_board, c) = connected().await;
    c.send_line("G55", T).await.unwrap();
    c.send_line("$G", T).await.unwrap();
    assert_eq!(c.state().active_wcs().as_deref(), Some("G55"));
    let mut ev = c.subscribe();
    stop(&c).await;
    c.send_line("$I", T).await.expect("marker: everything xsender asks itself comes before it");
    assert_eq!(c.state().active_wcs().as_deref(), Some("G54"), "the offset xsender shows");
    let (mut sent, mut told) = (vec![], vec![]);
    while let Ok(e) = ev.try_recv() {
        match e {
            Event::Console { dir, text } if dir == "out" => sent.push(text),
            Event::Message { text } => told.push(text),
            _ => {}
        }
    }
    assert!(!sent.iter().any(|l| l == "G55"), "selected by a guess: {sent:?}");
    assert_eq!(told, ["The reset changed the work offset from G55 to G54. Check it before the next move."]);
}

/// The same after "Stop now".
#[tokio::test]
async fn a_soft_reset_without_a_job_shows_the_work_offset() {
    let (_board, c) = connected().await;
    c.send_line("G55", T).await.unwrap();
    c.send_line("$G", T).await.unwrap();
    let mut ev = c.subscribe();
    c.realtime(0x18).unwrap();
    let told = tokio::time::timeout(T, async {
        loop {
            if let Event::Message { text } = ev.recv().await.expect("event") {
                return text;
            }
        }
    })
    .await
    .expect("a message about the work offset");
    assert_eq!(told, "The reset changed the work offset from G55 to G54. Check it before the next move.");
    c.wait_for(T, |s| s.active_wcs().as_deref() == Some("G54")).await.expect("the offset xsender shows");
}

/// A line that comes between a reset and the banner of the board waits for the
/// banner. Sent earlier it would be lost, or run without its answer.
#[tokio::test]
async fn a_line_right_after_a_reset_waits_for_the_board() {
    let (board, c) = connected().await;
    c.realtime(0x18).unwrap();
    let reply = tokio::time::timeout(T, async {
        while board.reset_in.lock().unwrap().is_empty() {
            match c.send_line("G4 P0", T).await {
                Err(e) if format!("{e:#}").contains("(soft reset)") => {}
                other => return other,
            }
        }
        c.send_line("G4 P0", T).await
    })
    .await
    .expect("an answer");
    reply.expect("the line runs after the restart");
    assert_eq!(*board.reset_in.lock().unwrap(), ["Idle"], "one reset");
}

/// After a limit alarm classic Grbl is silent until a reset: a stop that waits
/// for a report would lose the link.
#[tokio::test]
async fn stop_resets_a_board_that_is_locked_by_a_limit_alarm() {
    let (board, c) = connected().await;
    let line = tokio::spawn({
        let c = c.clone();
        async move { c.send_line("G1 X999 F600", T).await }
    });
    c.wait_for(T, |s| s.alarm.as_ref().is_some_and(|a| a.code == 2)).await.expect("limit alarm");
    c.stop().await.unwrap();
    let s = c.wait_for(T, |s| matches!(s.status.state.as_str(), "Alarm" | "Disconnected")).await.expect("an answer");
    assert_eq!(s.status.state, "Alarm", "the board reports again: {:?}", s.connection.last_error);
    assert_eq!(*board.reset_in.lock().unwrap(), ["Alarm"], "one reset");
    assert!(line.await.unwrap().is_err());
}

/// Tests that set the stop code share one settings file.
static STOP_CODE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn set_pause_code(svc: &Service, code: &str) {
    svc.call("config_set", json!({ "patch": { "automations": { "on_pause": code } } }), Origin::Ui).await.unwrap();
}

async fn set_stop_code(svc: &Service, code: &str) {
    svc.call("config_set", json!({ "patch": { "automations": { "on_stop": code } } }), Origin::Ui).await.unwrap();
}

/// Reads what xsender sends, up to and with the line `want`.
async fn sent_up_to(ev: &mut tokio::sync::broadcast::Receiver<Event>, want: &str) -> Vec<String> {
    tokio::time::timeout(T, async {
        let mut lines = vec![];
        loop {
            if let Event::Console { dir, text } = ev.recv().await.expect("event")
                && dir == "out"
            {
                lines.push(text.clone());
                if text == want {
                    return lines;
                }
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{want} is sent"))
}

/// A jog ends in Idle, so the machine already reads Idle before the reset. The
/// work offset of the job and the stop code must wait for the board's restart.
#[tokio::test]
async fn stop_job_after_a_jog_keeps_the_work_offset_and_runs_the_stop_code() {
    common::home_dir();
    let _one = STOP_CODE.lock().await;
    let (_board, c) = connected().await;
    let svc = Service::new(c.clone());
    set_stop_code(&svc, "G4 P0.1").await;
    c.send_line("G55", T).await.unwrap();
    c.send_line("$G", T).await.unwrap();
    let lines = Arc::new(vec!["T2 M6".to_string(), "G1 X100 F600".to_string()]);
    c.load(JobSpec { name: "tools".into(), lines, estimated_seconds: 10.0 }).await.unwrap();
    c.run(RunOptions { start_line: 1, tool_change: ToolChangeMode::Pause, ..Default::default() }).await.unwrap();
    c.wait_for(T, |s| s.job.state == JobState::Paused).await.expect("paused for the tool");
    c.send_line("$J=G91 X100 F600", T).await.expect("jog accepted");
    c.wait_for(T, |s| s.status.state == "Jog").await.expect("jogging");
    let mut ev = c.subscribe();
    c.stop().await.unwrap();
    c.wait_for(T, |s| s.job.state == JobState::Stopped).await.expect("job stopped");
    // Both follow-ups need at most a few round trips of 1 s.
    tokio::time::sleep(Duration::from_secs(6)).await;
    let r = c.send_line("$G", T).await.expect("the machine takes lines again");
    set_stop_code(&svc, "").await;
    assert_eq!(r.lines, ["[GC:G0 G55 G17 G21 G90 G94 M5 M9 T0 F0 S0]"]);
    let sent = sent_up_to(&mut ev, "G4 P0.1").await;
    assert!(sent.iter().any(|l| l == "^X (soft reset)"), "the stop code goes out after the reset: {sent:?}");
}

/// With pause code set, a pause waits until the machine is at rest. A Stop in
/// that time brings it to rest too, but then nothing may move any more.
#[tokio::test]
async fn stop_ends_a_pause_that_still_waits_to_send_its_code() {
    common::home_dir();
    let _one = STOP_CODE.lock().await;
    let (_board, c) = connected().await;
    let svc = Service::new(c.clone());
    set_pause_code(&svc, "G1 X7 F600").await;
    run_job(&c).await;
    c.wait_for(T, |s| s.status.state == "Run" && s.job.acked == 2).await.expect("every line is answered");
    let pausing = tokio::spawn({
        let svc = svc.clone();
        async move { svc.call("job_pause", json!({}), Origin::Cli).await }
    });
    c.wait_for(T, |s| s.job.state == JobState::Paused).await.expect("paused");
    let mut ev = c.subscribe();
    stop(&c).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    c.send_line("$I", T).await.expect("marker");
    let sent = sent_up_to(&mut ev, "$I").await;
    let paused = pausing.await.unwrap().map_err(|e| format!("{e:#}"));
    set_pause_code(&svc, "").await;
    assert!(!sent.iter().any(|l| l.starts_with("G1")), "sent after the stop: {sent:?}");
    assert_eq!(paused.unwrap_err(), "the job is not paused any more; the pause code was not sent");
}

/// A jog that waits for the board must not start when the button is already
/// released, or when the dead-man already ended it: nothing would stop it (H13).
#[tokio::test]
async fn a_jog_that_ends_while_the_board_restarts_never_starts() {
    common::home_dir();
    for released in [true, false] {
        let (board, c) = connected().await;
        let svc = Service::new(c.clone());
        *board.lag.lock().unwrap() = Duration::from_millis(1500);
        let mut ev = c.subscribe();
        c.realtime(0x18).unwrap();
        let jog = tokio::spawn({
            let svc = svc.clone();
            async move { svc.call("jog_continuous", json!({ "x": 1 }), Origin::Ui).await }
        });
        tokio::time::sleep(Duration::from_millis(200)).await;
        if released {
            svc.call("jog_stop", json!({}), Origin::Ui).await.unwrap();
        }
        c.send_line("$I", T).await.expect("marker");
        let sent = sent_up_to(&mut ev, "$I").await;
        assert!(!sent.iter().any(|l| l.starts_with("$J=")), "released {released}: {sent:?}");
        assert!(jog.await.unwrap().is_err(), "released {released}: the jog did not run");
    }
}

/// A hold can get lost in the restart of the board. The lines that wait for the
/// banner would then run behind it.
#[tokio::test]
async fn a_hold_drops_the_lines_that_wait_for_a_restart() {
    let (_board, c) = connected().await;
    let mut ev = c.subscribe();
    c.realtime(0x18).unwrap();
    let line = tokio::spawn({
        let c = c.clone();
        async move { c.send_line("G1 X5 F600", T).await }
    });
    tokio::time::sleep(Duration::from_millis(200)).await;
    c.realtime(b'!').unwrap();
    assert!(line.await.unwrap().is_err(), "the line was dropped");
    c.send_line("$I", T).await.expect("marker");
    let sent = sent_up_to(&mut ev, "$I").await;
    assert!(!sent.iter().any(|l| l.starts_with("G1")), "{sent:?}");
}

/// A job must not start before xsender knows the work offset after the reset.
#[tokio::test]
async fn no_job_starts_while_the_board_restarts() {
    let (_board, c) = connected().await;
    let lines = Arc::new(vec!["G1 X1 F600".to_string()]);
    c.load(JobSpec { name: "next".into(), lines, estimated_seconds: 1.0 }).await.unwrap();
    c.realtime(0x18).unwrap();
    let e = c.run(RunOptions { start_line: 1, ..Default::default() }).await.expect_err("refused");
    assert_eq!(format!("{e:#}"), "the machine is restarting; try again");
}

/// Without a banner xsender stops waiting, asks for the offset and goes on.
#[tokio::test]
async fn a_board_without_a_banner_shows_the_work_offset_too() {
    let (board, c) = connected().await;
    *board.no_banner.lock().unwrap() = true;
    c.send_line("G55", T).await.unwrap();
    c.send_line("$G", T).await.unwrap();
    let mut ev = c.subscribe();
    c.realtime(0x18).unwrap();
    c.send_line("G4 P0", T).await.expect("lines go on");
    assert_eq!(sent_up_to(&mut ev, "G4 P0").await, ["^X (soft reset)", "$G", "G4 P0"], "the question goes first");
    assert_eq!(c.state().active_wcs().as_deref(), Some("G54"), "the offset xsender shows");
}

/// A line the board refuses does not end the stop code: an `M5` behind it must
/// still go out.
#[tokio::test]
async fn a_refused_line_does_not_end_the_stop_code() {
    common::home_dir();
    let _one = STOP_CODE.lock().await;
    let (_board, c) = connected().await;
    let svc = Service::new(c.clone());
    // The board refuses `$H` while it moves.
    set_stop_code(&svc, "G1 X50 F600\n$H\nG4 P0.2").await;
    run_job(&c).await;
    let mut ev = c.subscribe();
    stop(&c).await;
    let sent = sent_up_to(&mut ev, "G4 P0.2").await;
    set_stop_code(&svc, "").await;
    assert!(sent.ends_with(&["G1 X50 F600", "$H", "G4 P0.2"].map(String::from)), "{sent:?}");
}

/// Stop during the code that runs after a job: the rest of that code must not
/// move the machine when the stop is over.
#[tokio::test]
async fn stop_ends_the_stop_code() {
    common::home_dir();
    let _one = STOP_CODE.lock().await;
    let (board, c) = connected().await;
    let svc = Service::new(c.clone());
    set_stop_code(&svc, "G1 X50 F600\nM5\nG1 X5 F600").await;
    run_job(&c).await;
    let mut ev = c.subscribe();
    stop(&c).await;
    sent_up_to(&mut ev, "M5").await;
    c.wait_for(T, |s| s.status.state == "Run").await.expect("the stop code moves the machine");
    stop(&c).await;
    // A marker: everything the stop code still sends comes before it.
    tokio::time::sleep(Duration::from_secs(1)).await;
    c.send_line("$I", T).await.expect("marker");
    let lines = sent_up_to(&mut ev, "$I").await;
    set_stop_code(&svc, "").await;
    assert!(!lines.iter().any(|l| l == "G1 X5 F600"), "sent after the stop: {lines:?}");
    assert_eq!(*board.reset_in.lock().unwrap(), ["Hold:0", "Hold:0"], "state of the machine at each reset");
}
