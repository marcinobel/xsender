//! Parity: statistics, history, maintenance, machine summary, diagnostics.

mod common;
use common::*;
use serde_json::json;
use std::time::Duration;
use xsender_core::controller::Event;
use xsender_core::state::JobState;

#[tokio::test]
async fn jobs_alarms_maintenance_summary_and_diagnostics() {
    let (_sim, svc) = sim_service(None, true).await;
    call(&svc, "history_clear", json!({})).await;
    // A task due after 0.00001 h (36 ms) of cutting.
    call(&svc, "maintenance_set", json!({ "tasks": [
        { "name": "Grease rails", "description": "Lithium grease", "interval_hours": 0.00001 },
        { "name": "Check belts", "interval_hours": 50 }
    ] })).await;
    let mut ev = svc.controller().subscribe();
    call(&svc, "goto", json!({ "x": -150, "y": -150, "z": -50, "machine": true })).await;
    call(&svc, "zero", json!({})).await;
    call(&svc, "file_load_text", json!({ "name": "short.nc", "gcode": "G21 G90\nG1 X5 F3000\nG1 X0\nM30\n" })).await;
    call(&svc, "job_run", json!({})).await;
    svc.controller().wait_for(Duration::from_secs(30), |s| s.job.state == JobState::Completed).await.unwrap();
    // The person is told at job end.
    let due = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(Event::Message { text }) = ev.recv().await {
                if text.contains("Maintenance due") {
                    return text;
                }
            }
        }
    })
    .await
    .expect("no maintenance message");
    assert_eq!(due, "Maintenance due: Grease rails");
    let m = call(&svc, "maintenance_list", json!({})).await;
    assert_eq!(m[0]["due"], json!(true));
    assert_eq!(m[1]["due"], json!(false));
    call(&svc, "maintenance_reset", json!({ "name": "Grease rails" })).await;
    assert_eq!(call(&svc, "maintenance_list", json!({})).await[0]["due"], json!(false));

    // An alarm goes into the history too.
    // A move past the soft limit: grbl answers with ALARM:2 and no `ok`.
    let _ = svc.call("console_send", json!({ "line": "G53 G0 X100", "timeout_s": 3 }), xsender_core::Origin::Cli).await;
    svc.controller().wait_for(Duration::from_secs(10), |s| s.status.state.starts_with("Alarm")).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;

    let s = call(&svc, "stats", json!({})).await;
    assert_eq!(s["jobs"], json!(1), "{s}");
    assert_eq!(s["completed"], json!(1));
    assert!(s["cutting_seconds"].as_f64().unwrap() > 0.0);
    assert_eq!(s["per_machine"][0]["jobs"], json!(1));
    assert!(s["alarms"].as_u64().unwrap() >= 1, "{s}");
    let h = call(&svc, "history", json!({ "limit": 10 })).await;
    assert!(h.as_array().unwrap().iter().any(|e| e["kind"] == "job" && e["name"] == "short.nc" && e["state"] == "completed"), "{h}");

    // Diagnostics ZIP, checked by the system unzip tool.
    let dir = tempfile::tempdir().unwrap();
    let zip = dir.path().join("diag.zip");
    let r = call(&svc, "diagnostics", json!({ "path": zip.to_string_lossy() })).await;
    assert!(r["files"].as_array().unwrap().iter().any(|f| f == "program/short.nc"), "{r}");
    let t = std::process::Command::new("unzip").arg("-t").arg(&zip).output().unwrap();
    assert!(t.status.success(), "{}", String::from_utf8_lossy(&t.stdout));
    let rep = std::process::Command::new("unzip").arg("-p").arg(&zip).arg("report.txt").output().unwrap();
    let rep = String::from_utf8_lossy(&rep.stdout);
    assert!(rep.contains("xsender diagnostics") && rep.contains("ALARM:2"), "{rep}");

    call(&svc, "unlock", json!({})).await;
    svc.controller().wait_for(Duration::from_secs(10), |s| s.status.state == "Idle").await.unwrap();
    let sum = call(&svc, "machine_summary", json!({})).await;
    assert_eq!(sum["soft_limits"], json!(true), "{sum}");
    assert_eq!(sum["homing"], json!(true));
    assert!(sum["travel_mm"][0].as_f64().unwrap() > 0.0);
    assert!(sum["home_corner"].is_string());

    // Clear only jobs, then only alarms.
    call(&svc, "history_clear", json!({ "kind": "job" })).await;
    let s = call(&svc, "stats", json!({})).await;
    assert_eq!(s["jobs"], json!(0));
    assert!(s["alarms"].as_u64().unwrap() >= 1);
    call(&svc, "history_clear", json!({ "kind": "alarm" })).await;
    assert_eq!(call(&svc, "stats", json!({})).await["alarms"], json!(0));
}
