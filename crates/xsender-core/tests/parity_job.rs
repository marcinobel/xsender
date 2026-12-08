//! Parity: files (load, reload, recent, check on load, warnings) and jobs
//! (automations, M0 pause, line errors, end record, overrides).
//! Settings live in one home per test binary, so each config change stays
//! inside one test.

mod common;
use common::*;
use serde_json::json;
use std::time::Duration;
use xsender_core::state::{JobState, PauseReason};

async fn zeroed(svc: &xsender_core::Service) {
    call(svc, "goto", json!({ "x": -150, "y": -150, "z": -50, "machine": true })).await;
    call(svc, "zero", json!({})).await;
}

fn out_lines(log: &serde_json::Value) -> Vec<String> {
    log.as_array().unwrap().iter().filter(|l| l["dir"] == "out").map(|l| l["text"].as_str().unwrap().to_string()).collect()
}

#[tokio::test]
async fn file_load_reload_recent_and_check_on_load() {
    let (_sim, svc) = sim_service(None, true).await;
    zeroed(&svc).await;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("part.nc");
    std::fs::write(&path, "G21 G90\nG0 X1 Y1\nG1 X10 F300\nM30\n").unwrap();
    let p = path.to_string_lossy().to_string();
    let r = call(&svc, "file_load", json!({ "path": p })).await;
    let n0 = r["info"]["total_lines"].as_u64().unwrap();
    assert!(n0 >= 4, "{r}");
    assert!(r.get("check_mode").is_none(), "check on load is off by default");
    assert_eq!(call(&svc, "recent_files", json!({})).await[0], json!(p));
    // An agent can download the loaded program.
    let t = call(&svc, "file_text", json!({})).await;
    assert!(t["text"].as_str().unwrap().contains("G1 X10 F300"), "{t}");

    // Edited outside xsender: reload reads it again.
    std::fs::write(&path, "G21 G90\nG0 X1 Y1\nG1 X10 F300\nG1 Y10\nG1 X1 Y1 X2\nM30\n").unwrap();
    let r = call(&svc, "file_reload", json!({})).await;
    assert_eq!(r["info"]["total_lines"].as_u64().unwrap(), n0 + 2);

    // With check on load, the controller's check mode reads every line.
    svc.call("config_set", json!({ "patch": { "check_on_load": true } }), xsender_core::Origin::Ui).await.unwrap();
    let r = call(&svc, "file_load", json!({ "path": p })).await;
    let cm = &r["check_mode"];
    assert!(cm.is_object(), "{r}");
    assert!(cm.to_string().contains('5'), "line 5 has a repeated word: {cm}");
    svc.call("config_set", json!({ "patch": { "check_on_load": false } }), xsender_core::Origin::Ui).await.unwrap();
    assert_eq!(svc.controller().state().status.state, "Idle", "check mode is left again");

    // Unload.
    call(&svc, "file_unload", json!({})).await;
    assert!(svc.call("file_info", json!({}), xsender_core::Origin::Cli).await.is_err());
}

#[tokio::test]
async fn automations_run_at_start_pause_resume_and_stop() {
    let (_sim, svc) = sim_service(None, true).await;
    zeroed(&svc).await;
    svc.call(
        "config_set",
        json!({ "patch": { "automations": {
            "on_start": "(start)\nG4 P0.1",
            "on_pause": "G53 G0 Z-10",
            "on_resume": "G53 G0 Z-49",
            "on_stop": "G53 G0 Z-5"
        } } }),
        xsender_core::Origin::Ui,
    )
    .await
    .unwrap();
    // Long enough that most lines still wait in xsender's queue at the pause.
    let mut g = String::from("G21 G90 F1500\n");
    for i in 0..600 {
        g.push_str(if i % 2 == 0 { "G1 X1 Y0\n" } else { "G1 X0 Y0\n" });
    }
    call(&svc, "file_load_text", json!({ "name": "auto", "gcode": g })).await;
    call(&svc, "job_run", json!({})).await;
    assert!(out_lines(&call(&svc, "console_log", json!({ "limit": 200 })).await).contains(&"G4 P0.1".to_string()));
    svc.controller().wait_for(Duration::from_secs(30), |s| s.job.state == JobState::Running && s.job.acked > 5).await.unwrap();

    // Pause: buffered lines finish, then the pause code lifts Z.
    let r = call(&svc, "job_pause", json!({})).await;
    assert_eq!(r["automation"], json!(true));
    assert_eq!(r["sent"], json!(["G53 G0 Z-10"]));
    let Ok(s) = svc.controller().wait_for(Duration::from_secs(30), |s| s.is_idle() && (s.status.mpos[2] - -10.0).abs() < 0.01).await else {
        let st = svc.controller().state();
        panic!("no lift: {:?} {:?} {:?} log {:?}", st.job.state, st.status.state, st.status.mpos, out_lines(&call(&svc, "console_log", json!({ "limit": 30 })).await));
    };
    assert_eq!(s.job.state, JobState::Paused);
    let acked = s.job.acked;
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(svc.controller().state().job.acked, acked, "no job lines while paused");

    // Resume: the resume code runs first, then the job goes on.
    let r = call(&svc, "job_resume", json!({})).await;
    assert_eq!(r["sent"], json!(["G53 G0 Z-49"]));
    if svc.controller().wait_for(Duration::from_secs(30), move |s| s.job.state == JobState::Running && s.job.acked > acked + 3).await.is_err() {
        let st = svc.controller().state();
        panic!("job did not go on: {:?} {:?} acked {} sent {} log {:?}", st.job.state, st.status.state, st.job.acked, st.job.sent, out_lines(&call(&svc, "console_log", json!({ "limit": 30 })).await));
    }
    let z = svc.controller().wait_for(Duration::from_secs(5), |s| (s.status.mpos[2] - -49.0).abs() < 0.01).await;
    assert!(z.is_ok(), "z {:?} log {:?}", svc.controller().state().status.mpos, out_lines(&call(&svc, "console_log", json!({ "limit": 400 })).await).iter().filter(|l| !l.starts_with("G1 X")).collect::<Vec<_>>());

    // Stop: the stop code runs once the machine is idle.
    assert_eq!(svc.controller().state().job.state, JobState::Running);
    call(&svc, "job_stop", json!({})).await;
    if svc.controller().wait_for(Duration::from_secs(60), |s| s.is_idle() && (s.status.mpos[2] - -5.0).abs() < 0.01).await.is_err() {
        let st = svc.controller().state();
        panic!("no stop code: {:?} {:?} {:?} log {:?}", st.job.state, st.status.state, st.status.mpos, out_lines(&call(&svc, "console_log", json!({ "limit": 400 })).await).iter().filter(|l| !l.starts_with("G1 X")).collect::<Vec<_>>());
    }
    svc.call("config_set", json!({ "patch": { "automations": { "on_start": "", "on_pause": "", "on_resume": "", "on_stop": "" } } }), xsender_core::Origin::Ui).await.unwrap();
}

#[tokio::test]
async fn m0_pauses_and_bad_lines_stop_the_job_with_the_line_number() {
    let (_sim, svc) = sim_service(None, true).await;
    zeroed(&svc).await;
    call(&svc, "file_load_text", json!({ "name": "m0", "gcode": "G21 G90\nG0 X2\nM0\nG0 X4\nM30\n" })).await;
    call(&svc, "job_run", json!({})).await;
    let s = svc.controller().wait_for(Duration::from_secs(30), |s| s.job.state == JobState::Paused).await.unwrap();
    assert!(matches!(s.job.pause_reason, Some(PauseReason::ProgramPause { line: 3 })), "{:?}", s.job.pause_reason);
    call(&svc, "job_resume", json!({})).await;
    let s = svc.controller().wait_for(Duration::from_secs(30), |s| s.job.state == JobState::Completed).await.unwrap();
    assert!((s.status.wpos[0] - 4.0).abs() < 0.01);

    call(&svc, "file_load_text", json!({ "name": "bad", "gcode": "G21 G90\nG0 X1\nG1 X1 Y1 X2 F100\nG0 X3\nM30\n" })).await;
    call(&svc, "job_run", json!({})).await;
    let s = svc.controller().wait_for(Duration::from_secs(30), |s| s.job.state == JobState::Paused).await.unwrap();
    match &s.job.pause_reason {
        Some(PauseReason::Error { line, code, .. }) => assert!(*line == 3 && *code > 0, "{:?}", s.job.pause_reason),
        r => panic!("{r:?}"),
    }
    call(&svc, "job_stop", json!({})).await;
    svc.controller().wait_for(Duration::from_secs(30), |s| !s.job_active()).await.unwrap();
}

#[tokio::test]
async fn finished_job_is_recorded_and_overrides_step_by_one_and_ten() {
    let (_sim, svc) = sim_service(None, true).await;
    zeroed(&svc).await;
    call(&svc, "file_load_text", json!({ "name": "short.nc", "gcode": "G21 G90\nG1 X3 F600\nG1 X0\nM30\n" })).await;
    for (action, want) in [("plus10", 110), ("plus1", 111), ("minus1", 110), ("minus10", 100), ("plus10", 110), ("reset", 100)] {
        call(&svc, "override", json!({ "target": "feed", "action": action })).await;
        svc.controller().wait_for(Duration::from_secs(5), move |s| s.status.overrides.feed == want).await.unwrap_or_else(|_| panic!("feed {action} → {want}"));
    }
    for (action, want) in [("plus10", 110), ("minus1", 109), ("reset", 100)] {
        call(&svc, "override", json!({ "target": "spindle", "action": action })).await;
        svc.controller().wait_for(Duration::from_secs(5), move |s| s.status.overrides.spindle == want).await.unwrap_or_else(|_| panic!("spindle {action} → {want}"));
    }
    call(&svc, "override", json!({ "target": "rapid", "value": 50 })).await;
    svc.controller().wait_for(Duration::from_secs(5), |s| s.status.overrides.rapid == 50).await.unwrap();
    call(&svc, "override", json!({ "target": "rapid", "action": "100" })).await;

    call(&svc, "job_run", json!({})).await;
    svc.controller().wait_for(Duration::from_secs(30), |s| s.job.state == JobState::Completed).await.unwrap();
    let h = svc.controller().wait_for(Duration::from_secs(5), |_| true).await.unwrap();
    let _ = h;
    let mut hist = serde_json::Value::Null;
    for _ in 0..20 {
        hist = call(&svc, "history", json!({})).await;
        if hist.to_string().contains("short.nc") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let last = hist.as_array().and_then(|a| a.iter().rev().find(|j| j["name"] == json!("short.nc"))).cloned().unwrap_or_default();
    assert_eq!(last["state"], json!("completed"), "{hist}");
    assert!(last["seconds"].as_f64().unwrap_or(0.0) > 0.0);
}
