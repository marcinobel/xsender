//! Parity: connection, firmware detection and machine status commands.

mod common;
use common::*;
use serde_json::json;
use std::time::Duration;
use xsender_core::protocol::Firmware;
use xsender_core::state::ConnState;
use xsender_core::{Controller, Origin, Service};

#[tokio::test]
async fn ports_list_reports_recognized_flag() {
    home_dir();
    let svc = Service::new(Controller::spawn());
    let v = call(&svc, "ports_list", json!({})).await;
    // No CNC is attached here; the list may be empty, but each entry carries the flag.
    for p in v.as_array().unwrap() {
        assert!(p["port"].is_string() && p["recognized"].is_boolean(), "{p}");
    }
}

#[tokio::test]
async fn connect_disconnect_and_status_badge() {
    let (_sim, svc) = sim_service(None, false).await;
    let st = svc.controller().state();
    assert_eq!(st.connection.state, ConnState::Connected);
    assert_eq!(st.connection.firmware, Some(Firmware::GrblHal));
    assert!(!st.connection.firmware_assumed);
    assert_eq!(st.status.state, "Idle");
    let r = call(&svc, "disconnect", json!({})).await;
    assert_eq!(r["connected"], json!(false));
    assert_eq!(svc.controller().state().connection.state, ConnState::Disconnected);
}

#[tokio::test]
async fn grbl_banner_is_detected_and_silent_board_uses_fallback() {
    home_dir();
    // A classic grbl board says so in its banner.
    let g = fake_grbl::start(fake_grbl::Kind::Grbl11).await;
    let svc = Service::new(Controller::spawn());
    call(&svc, "connect", json!({ "tcp": g.address })).await;
    let st = svc.controller().state();
    assert_eq!(st.connection.firmware, Some(Firmware::Grbl));
    assert!(!st.connection.firmware_assumed);
    assert_eq!(st.connection.version.as_deref(), Some("1.1h.20190825"));
    call(&svc, "disconnect", json!({})).await;

    // A board that never identifies itself gets the configured fallback (default grbl).
    let silent = fake_grbl::start(fake_grbl::Kind::Silent).await;
    call(&svc, "connect", json!({ "tcp": silent.address })).await;
    let st = svc.controller().state();
    assert_eq!(st.connection.firmware, Some(Firmware::Grbl));
    assert!(st.connection.firmware_assumed);
    let info = call(&svc, "firmware_info", json!({})).await;
    assert_eq!(info["assumed"], json!(true));
}

#[tokio::test]
async fn initial_read_and_grblhal_descriptions() {
    let (_sim, svc) = sim_service(None, false).await;
    let st = svc.controller().state();
    // $$, $#, $G and $I were read on connect.
    assert!(st.settings.contains_key(&130));
    assert!(st.offsets.contains_key("G54"));
    assert!(st.modal.as_deref().unwrap_or("").contains("G21"));
    assert_eq!(st.connection.rx_buffer, Some(1024));
    // Descriptions come from the firmware ($ES/$EG).
    let rows = call(&svc, "settings_list", json!({})).await;
    let r22 = rows.as_array().unwrap().iter().find(|r| r["key"] == json!(22)).unwrap();
    assert_eq!(r22["group"], json!("Homing"), "{r22}");
    let r0 = rows.as_array().unwrap().iter().find(|r| r["key"] == json!(0)).unwrap();
    assert_eq!(r0["kind"], json!("decimal"));
    assert_eq!(r0["unit"], json!("microseconds"));
    // Alarm and error texts from the firmware ($EA/$EE).
    let a = call(&svc, "alarm_help", json!({ "code": 1 })).await;
    assert!(a["firmware_text"].as_str().unwrap().contains("Hard limit"), "{a}");
    let e = call(&svc, "error_help", json!({ "code": 20 })).await;
    assert!(e["firmware_text"].is_string(), "{e}");
    let info = call(&svc, "firmware_info", json!({})).await;
    assert!(info["described_settings"].as_u64().unwrap() > 50);
}

#[tokio::test]
async fn steppers_lock_sleep_full_report_and_reboot() {
    let (_sim, svc) = sim_service(None, false).await;
    let before = svc.controller().state().settings.get(&1).cloned().unwrap();
    let r = call(&svc, "steppers_lock", json!({ "enabled": true })).await;
    assert_eq!(r["step_idle_delay"], json!("255"));
    let r = call(&svc, "steppers_lock", json!({ "enabled": false })).await;
    assert_eq!(r["step_idle_delay"], json!(before));

    let full = call(&svc, "status_full", json!({})).await;
    assert_eq!(full["state"], json!("Idle"));
    assert_eq!(full["overrides"]["feed"], json!(100));

    // The simulator has no reboot: xsender sends $REBOOT and reports the answer.
    let r = call(&svc, "reboot", json!({})).await;
    assert_eq!(r["sent"], json!("$REBOOT"));
    assert_eq!(r["ok"], json!(false), "simulator rejects $REBOOT: {r}");

    // This simulator build has no sleep; the answer is reported, not hidden.
    let r = call(&svc, "sleep", json!({})).await;
    assert_eq!((r["sent"].clone(), r["ok"].clone()), (json!("$SLP"), json!(false)), "{r}");
}

#[tokio::test]
async fn sleep_is_sent_to_a_grbl_board() {
    home_dir();
    let g = fake_grbl::start(fake_grbl::Kind::Grbl11).await;
    let svc = Service::new(Controller::spawn());
    call(&svc, "connect", json!({ "tcp": g.address })).await;
    let r = call(&svc, "sleep", json!({})).await;
    assert_eq!(r["ok"], json!(true));
    assert!(g.received.lock().unwrap().contains(&"$SLP".to_string()));
}

#[tokio::test]
async fn lost_port_is_reported_as_event() {
    home_dir();
    let mut sim = xsender_core::sim::Sim::start(1.0, None).unwrap();
    let svc = Service::new(Controller::spawn());
    call(&svc, "connect", json!({ "tcp": sim.address() })).await;
    let mut ev = svc.controller().subscribe();
    sim.kill();
    let got = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(xsender_core::Event::Connection { state: ConnState::Disconnected, message }) = ev.recv().await {
                return message;
            }
        }
    })
    .await
    .expect("disconnect event");
    assert!(got.is_some());
}

#[tokio::test]
async fn trace_log_writes_traffic_to_disk() {
    let home = home_dir();
    // Only this test turns the trace on (each test binary has its own home).
    let svc = Service::new(Controller::spawn());
    svc.call("config_set", json!({ "patch": { "trace_log": true } }), Origin::Ui).await.unwrap();
    let sim = xsender_core::sim::Sim::start(1.0, None).unwrap();
    call(&svc, "connect", json!({ "tcp": sim.address() })).await;
    call(&svc, "console_send", json!({ "line": "G4 P0" })).await;
    let seq = svc.controller().state().status.seq;
    svc.controller().wait_for(Duration::from_secs(5), |s| s.status.seq > seq + 1).await.unwrap();
    call(&svc, "disconnect", json!({})).await;
    svc.call("config_set", json!({ "patch": { "trace_log": false } }), Origin::Ui).await.unwrap();
    let dir = home.join("logs");
    let text: String = std::fs::read_dir(&dir).unwrap().map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap()).collect();
    assert!(text.contains("> G4 P0"), "{text}");
    assert!(text.contains("< ok"));
    assert!(text.contains("> $I"), "the connect handshake is traced: {text}");
    assert!(text.contains("< <Idle"), "status reports are traced too: {text}");
}

/// A classic Grbl board (TwoTrees TTC450 Ultra) sends no status reports while
/// it homes. The link must stay up for the whole cycle, not drop after the
/// normal 5 s silence limit.
#[tokio::test]
async fn quiet_homing_keeps_the_link() {
    home_dir();
    let g = fake_grbl::start(fake_grbl::Kind::QuietHoming).await;
    let svc = Service::new(Controller::spawn());
    call(&svc, "connect", json!({ "tcp": g.address })).await;
    let ctl = svc.controller();
    let t = std::time::Instant::now();
    let r = ctl.send_line("$H", Duration::from_secs(30)).await;
    assert!(r.is_ok(), "homing reply: {r:?}");
    assert!(t.elapsed() >= fake_grbl::QUIET_HOMING, "the board was silent for the whole cycle");
    assert_eq!(ctl.state().connection.state, ConnState::Connected, "{:?}", ctl.state().connection.last_error);
}

/// When a silent controller counts as lost, xsender closes the port fully, so
/// a reconnect does not fail with "Device or resource busy".
#[tokio::test]
async fn lost_link_releases_the_port() {
    home_dir();
    let g = fake_grbl::start(fake_grbl::Kind::Grbl11).await;
    let svc = Service::new(Controller::spawn());
    call(&svc, "connect", json!({ "tcp": g.address })).await;
    let ctl = svc.controller();
    g.mute.store(true, std::sync::atomic::Ordering::Relaxed);
    ctl.wait_for(Duration::from_secs(15), |s| s.connection.state == ConnState::Disconnected).await.expect("silent board counts as lost");
    let t = std::time::Instant::now();
    while !g.peer_closed.load(std::sync::atomic::Ordering::Relaxed) && t.elapsed() < Duration::from_secs(5) {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(g.peer_closed.load(std::sync::atomic::Ordering::Relaxed), "the port is still held open after the link was lost");
}

/// A status report already on its way when the person resumes still says
/// Hold. It must not pause the job again as if the program had an M0: the
/// job then stopped sending lines and never finished (seen as a flaky
/// `mcp_e2e::agent_runs_a_job_through_mcp_alone`).
#[tokio::test]
async fn stale_hold_after_resume_does_not_pause_the_job() {
    home_dir();
    let g = fake_grbl::start(fake_grbl::Kind::StaleHold).await;
    let svc = Service::new(Controller::spawn());
    call(&svc, "connect", json!({ "tcp": g.address })).await;
    let ctl = svc.controller();
    call(&svc, "file_load_text", json!({ "name": "stale.nc", "gcode": "G21 G90\nG1 X1 F600\nG1 X2\nG1 X3\nM2\n" })).await;
    call(&svc, "job_run", json!({ "force": true })).await;
    ctl.wait_for(Duration::from_secs(10), |s| s.status.state == "Run").await.expect("job runs");
    call(&svc, "job_pause", json!({})).await;
    ctl.wait_for(Duration::from_secs(10), |s| s.status.state == "Hold").await.expect("held");
    let mut ev = ctl.subscribe();
    call(&svc, "job_resume", json!({})).await;
    let done = ctl.wait_for(Duration::from_secs(10), |s| s.job.state == xsender_core::state::JobState::Completed).await;
    let mut repaused = None;
    while let Ok(e) = ev.try_recv() {
        if let xsender_core::controller::Event::Job { state: xsender_core::state::JobState::Paused, message } = e {
            repaused = message;
        }
    }
    assert!(repaused.is_none(), "the job paused again after resume: {repaused:?}");
    assert!(done.is_ok(), "the job did not finish after resume: {:?}", ctl.state().job);
}
