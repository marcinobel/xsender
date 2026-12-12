//! Controller tests against the patched grblHAL simulator.
//! Build the simulator first: `scripts/fetch-refs.sh sim`.

use std::sync::Arc;
use std::time::Duration;
use xsender_core::sim::Sim;
use xsender_core::state::{ConnState, JobState, PauseReason};
use xsender_core::{Controller, JobSpec, RunOptions, Target, ToolChangeMode};

const T: Duration = Duration::from_secs(30);

async fn connect(sim: &Sim) -> Controller {
    let c = Controller::spawn();
    c.connect(Target::Tcp { address: sim.address() }).await.expect("connect");
    c
}

async fn home(c: &Controller) {
    c.send_line("$22=1", T).await.unwrap();
    c.send_line("$H", Duration::from_secs(60)).await.expect("home");
    c.wait_for(T, |s| s.status.state == "Idle" && s.status.homed).await.expect("homed+idle");
}

fn job(name: &str, text: &str) -> JobSpec {
    JobSpec {
        name: name.into(),
        lines: Arc::new(text.split('\n').map(|s| s.to_string()).collect()),
        estimated_seconds: 10.0,
    }
}

#[tokio::test]
async fn connect_reads_firmware_and_settings() {
    let sim = Sim::start(1.0, None).unwrap();
    let c = connect(&sim).await;
    let s = c.state();
    assert_eq!(s.connection.state, ConnState::Connected);
    assert_eq!(s.connection.firmware, Some(xsender_core::protocol::Firmware::GrblHal));
    assert_eq!(s.connection.rx_buffer, Some(1024));
    assert!(s.settings.contains_key(&130), "settings read: {:?}", s.settings.keys().collect::<Vec<_>>());
    assert!(s.offsets.contains_key("G54"));
    assert!(s.modal.as_deref().unwrap_or("").contains("G54"));
}

#[tokio::test]
async fn home_zero_run_pause_resume_complete() {
    let sim = Sim::start(1.0, None).unwrap();
    let c = connect(&sim).await;
    home(&c).await;
    // Move into the work area and zero there.
    c.send_line("G53 G0 X-100 Y-100 Z-10", T).await.unwrap();
    c.send_line("G4 P0", T).await.unwrap();
    c.send_line("G10 L20 P1 X0 Y0 Z0", T).await.unwrap();
    let s = c.wait_for(T, |s| (s.status.wpos[0]).abs() < 1e-6 && s.status.state == "Idle").await.unwrap();
    assert!((s.status.mpos[0] + 100.0).abs() < 1e-3);

    // A program that takes a few seconds.
    c.load(job("square", "G21 G90\nG1 X20 F600\nG1 Y20\nG1 X0\nG1 Y0\nM2")).await.unwrap();
    c.run(RunOptions { start_line: 1, ..Default::default() }).await.unwrap();
    c.wait_for(T, |s| s.status.state == "Run").await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    c.pause().await.unwrap();
    let held = c.wait_for(T, |s| s.status.state == "Hold" && s.job.state == JobState::Paused).await.unwrap();
    let p1 = held.status.mpos;
    tokio::time::sleep(Duration::from_millis(800)).await;
    let p2 = c.state().status.mpos;
    assert_eq!(c.state().status.state, "Hold");
    // Once the hold completes the machine stands still.
    c.wait_for(T, |s| s.status.substate == Some(0)).await.unwrap();
    let a = c.state().status.mpos;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(a, c.state().status.mpos, "no motion while held");
    let _ = (p1, p2);
    c.resume().await.unwrap();
    c.wait_for(T, |s| s.status.state == "Run").await.unwrap();
    let done = c.wait_for(Duration::from_secs(60), |s| s.job.state == JobState::Completed).await.unwrap();
    assert!(done.job.errors.is_empty(), "{:?}", done.job.errors);
    assert!(done.status.wpos[0].abs() < 1e-3 && done.status.wpos[1].abs() < 1e-3);
}

#[tokio::test]
async fn stop_halts_and_resets() {
    let sim = Sim::start(1.0, None).unwrap();
    let c = connect(&sim).await;
    home(&c).await;
    c.load(job("long", "G91\nG1 X-200 F300\nG1 Y-200\n")).await.unwrap();
    c.run(RunOptions { start_line: 1, ..Default::default() }).await.unwrap();
    c.wait_for(T, |s| s.status.state == "Run").await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    c.stop().await.unwrap();
    let s = c.wait_for(T, |s| s.job.state == JobState::Stopped && s.status.state == "Idle").await.unwrap();
    let p = s.status.mpos;
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(p, c.state().status.mpos, "machine stays still after stop");
    // Still usable afterwards, not in alarm.
    c.send_line("G4 P0", T).await.unwrap();
}

/// grblHAL ignores a feed hold while it jogs: only a jog cancel ends the jog.
#[tokio::test]
async fn stop_ends_a_jog_on_grblhal() {
    let sim = Sim::start(1.0, None).unwrap();
    let c = connect(&sim).await;
    home(&c).await;
    // 40 s of jogging: far longer than the stop may take.
    c.send_line("$J=G91 X-200 F300", T).await.unwrap();
    c.wait_for(T, |s| s.status.state == "Jog").await.expect("jogging");
    c.stop().await.unwrap();
    let asked = std::time::Instant::now();
    let s = c.wait_for(T, |s| s.status.state != "Jog").await.expect("the jog ends");
    let took = asked.elapsed();
    assert!(took < Duration::from_secs(8), "the jog ended after {took:?}; the fallback takes 10 s");
    assert!(s.alarm.is_none(), "{:?}", s.alarm);
    let s = c.wait_for(T, |s| s.status.state == "Idle").await.unwrap();
    let p = s.status.mpos;
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(p, c.state().status.mpos, "machine stays still after stop");
    assert!(c.state().status.homed, "the position is still known");
}

/// grblHAL reports Home while it homes and ignores the hold then.
#[tokio::test]
async fn stop_ends_homing_on_grblhal() {
    let sim = Sim::start(1.0, None).unwrap();
    let c = connect(&sim).await;
    c.send_line("$22=1", T).await.unwrap();
    let homing = tokio::spawn({
        let c = c.clone();
        async move { c.send_line("$H", T).await }
    });
    c.wait_for(T, |s| s.status.state == "Home").await.expect("homing");
    let asked = std::time::Instant::now();
    c.stop().await.unwrap();
    let ended = homing.await.unwrap().map_err(|e| format!("{e:#}"));
    let took = asked.elapsed();
    assert_eq!(ended.unwrap_err(), "controller reset (soft reset) before reply");
    assert!(took < Duration::from_secs(2), "the reset went out after {took:?}");
    c.wait_for(T, |s| s.status.state != "Home").await.expect("homing ends");
}

/// The same for a jog during a tool change: the job is paused then.
#[tokio::test]
async fn stop_job_ends_a_jog_during_a_tool_change_on_grblhal() {
    let sim = Sim::start(1.0, None).unwrap();
    let c = connect(&sim).await;
    home(&c).await;
    c.load(job("tc", "G91\nG1 X-5 F1000\nT2 M6\nG1 X-5\n")).await.unwrap();
    c.run(RunOptions { start_line: 1, tool_change: ToolChangeMode::Pause, ..Default::default() }).await.unwrap();
    c.wait_for(T, |s| s.job.state == JobState::Paused && s.status.state == "Idle").await.expect("paused for the tool");
    c.send_line("$J=G91 X-200 F300", T).await.unwrap();
    c.wait_for(T, |s| s.status.state == "Jog").await.expect("jogging");
    c.stop().await.unwrap();
    let asked = std::time::Instant::now();
    let s = c.wait_for(T, |s| s.job.state == JobState::Stopped).await.expect("job stopped");
    let took = asked.elapsed();
    assert!(took < Duration::from_secs(8), "the stop took {took:?}; the fallback takes 10 s");
    assert!(s.alarm.is_none(), "{:?}", s.alarm);
    c.wait_for(T, |s| s.status.state == "Idle").await.expect("no alarm after the stop");
}

#[tokio::test]
async fn tool_change_pauses_then_resumes() {
    let sim = Sim::start(1.0, None).unwrap();
    let c = connect(&sim).await;
    home(&c).await;
    c.load(job("tc", "G91\nG1 X-5 F1000\nT2 M6\nG1 X-5\n")).await.unwrap();
    c.run(RunOptions { start_line: 1, tool_change: ToolChangeMode::Pause, ..Default::default() }).await.unwrap();
    let s = c.wait_for(T, |s| s.job.state == JobState::Paused).await.unwrap();
    assert_eq!(s.job.pause_reason, Some(PauseReason::ToolChange { tool: 2, line: 3 }));
    // Manual commands work during a tool change pause.
    c.send_line("G4 P0", T).await.unwrap();
    c.wait_for(T, |s| s.status.state == "Idle").await.unwrap();
    c.resume().await.unwrap();
    let s = c.wait_for(T, |s| s.job.state == JobState::Completed).await.unwrap();
    assert!((s.status.mpos[0] - (-1.0 - 10.0)).abs() < 1e-3, "{:?}", s.status.mpos);
}

#[tokio::test]
async fn probe_reports_touch() {
    let sim = Sim::start(1.0, Some("-1000,1000,-1000,1000,-40")).unwrap();
    let c = connect(&sim).await;
    home(&c).await;
    c.send_line("G91 G38.2 Z-100 F500", T).await.unwrap();
    let s = c.wait_for(T, |s| s.probe.is_some()).await.unwrap();
    let p = s.probe.unwrap();
    assert!(p.ok);
    assert!((p.mpos[2] + 40.0).abs() < 0.05, "{:?}", p.mpos);
}

#[tokio::test]
async fn lost_connection_is_reported() {
    let mut sim = Sim::start(1.0, None).unwrap();
    let c = connect(&sim).await;
    sim.kill();
    let s = c.wait_for(Duration::from_secs(10), |s| s.connection.state == ConnState::Disconnected).await.unwrap();
    assert!(s.connection.last_error.is_some());
}
