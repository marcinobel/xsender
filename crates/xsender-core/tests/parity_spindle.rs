//! Parity: spindle (on/off, dwell, list, select), laser (mode, ranges, offset,
//! test fire) and coolant. Each config change stays inside one test.

mod common;
use common::*;
use serde_json::json;
use std::time::Duration;
use xsender_core::state::JobState;
use xsender_core::{Controller, Origin, Service};

fn out_lines(log: &serde_json::Value) -> Vec<String> {
    log.as_array().unwrap().iter().filter(|l| l["dir"] == "out").map(|l| l["text"].as_str().unwrap().to_string()).collect()
}

#[tokio::test]
async fn spindle_buttons_and_jobs_wait_for_spindle_speed() {
    let (_sim, svc) = sim_service(None, true).await;
    svc.call("config_set", json!({ "patch": { "spindle_dwell": true, "spindle_delay_s": 0.5 } }), Origin::Ui).await.unwrap();
    let r = call(&svc, "spindle", json!({ "state": "cw", "rpm": 1000 })).await;
    assert_eq!(r["lines"], json!(["M3 S1000", "G4 P0.5"]));
    svc.controller().wait_for(Duration::from_secs(5), |s| s.status.accessories.spindle_cw).await.unwrap();
    let r = call(&svc, "spindle", json!({ "state": "off" })).await;
    assert_eq!(r["lines"], json!(["M5"]));
    svc.controller().wait_for(Duration::from_secs(5), |s| !s.status.accessories.spindle_cw).await.unwrap();
    call(&svc, "spindle", json!({ "state": "ccw", "rpm": 800 })).await;
    svc.controller().wait_for(Duration::from_secs(5), |s| s.status.accessories.spindle_ccw).await.unwrap();
    call(&svc, "spindle", json!({ "state": "off" })).await;

    call(&svc, "goto", json!({ "x": -150, "y": -150, "z": -50, "machine": true })).await;
    call(&svc, "zero", json!({})).await;
    call(&svc, "file_load_text", json!({ "name": "dwell", "gcode": "G21 G90\nM3 S9000\nG1 X2 F600\nM5\nM30\n" })).await;
    call(&svc, "job_run", json!({})).await;
    svc.controller().wait_for(Duration::from_secs(30), |s| s.job.state == JobState::Completed).await.unwrap();
    let out = out_lines(&call(&svc, "console_log", json!({ "limit": 60 })).await);
    let i = out.iter().position(|l| l == "M3 S9000").unwrap();
    assert_eq!(out[i + 1], "G4 P0.5", "{out:?}");
    svc.call("config_set", json!({ "patch": { "spindle_dwell": false } }), Origin::Ui).await.unwrap();
}

#[tokio::test]
async fn laser_mode_swaps_ranges_applies_offset_and_test_fires() {
    let (_sim, svc) = sim_service(None, true).await;
    call(&svc, "settings_set", json!({ "key": 30, "value": "24000" })).await;
    call(&svc, "settings_set", json!({ "key": 31, "value": "0" })).await;
    svc.call("config_set", json!({ "patch": { "laser_range": [0.0, 1000.0], "laser_offset": [10.0, 5.0] } }), Origin::Ui).await.unwrap();
    call(&svc, "goto", json!({ "x": -150, "y": -150, "z": -50, "machine": true })).await;
    call(&svc, "zero", json!({})).await;

    // Test fire refuses outside laser mode.
    assert!(svc.call("laser_test", json!({ "power": 50, "seconds": 0.2 }), Origin::Cli).await.is_err());

    call(&svc, "laser_mode", json!({ "enabled": true })).await;
    svc.controller().wait_for(Duration::from_secs(5), |s| s.setting_f64(32) == Some(1.0) && s.setting_f64(30) == Some(1000.0)).await.unwrap();
    let w = svc.controller().wait_for(Duration::from_secs(5), |s| (s.status.wpos[0] - -10.0).abs() < 0.01 && (s.status.wpos[1] - -5.0).abs() < 0.01).await;
    assert!(w.is_ok(), "offset applied: {:?}", svc.controller().state().status.wpos);
    let r = call(&svc, "laser_test", json!({ "power": 50, "seconds": 0.2 })).await;
    assert_eq!(r["fired_seconds"], json!(0.2));
    let out = out_lines(&call(&svc, "console_log", json!({ "limit": 40 })).await);
    assert!(out.contains(&"G1 F1 M3 S50".to_string()) && out.contains(&"M5 S0".to_string()), "{out:?}");

    // Back to the spindle: its range returns and the offset is taken off.
    call(&svc, "settings_set", json!({ "key": 30, "value": "800" })).await;
    call(&svc, "laser_mode", json!({ "enabled": false })).await;
    svc.controller().wait_for(Duration::from_secs(5), |s| s.setting_f64(32) == Some(0.0) && s.setting_f64(30) == Some(24000.0)).await.unwrap();
    let w = svc.controller().wait_for(Duration::from_secs(5), |s| s.status.wpos[0].abs() < 0.01 && s.status.wpos[1].abs() < 0.01).await;
    assert!(w.is_ok(), "offset removed: {:?}", svc.controller().state().status.wpos);
    let cfg = call(&svc, "config_get", json!({})).await;
    assert_eq!(cfg["laser_range"], json!([0.0, 800.0]), "the laser range was remembered");
}

#[tokio::test]
async fn coolant_mist_flood_and_off() {
    let (_sim, svc) = sim_service(None, false).await;
    call(&svc, "coolant", json!({ "flood": true })).await;
    svc.controller().wait_for(Duration::from_secs(5), |s| s.status.accessories.flood).await.unwrap();
    call(&svc, "coolant", json!({ "mist": true })).await;
    svc.controller().wait_for(Duration::from_secs(5), |s| s.status.accessories.mist && s.status.accessories.flood).await.unwrap();
    call(&svc, "console_send", json!({ "line": "$G", "wait": true })).await;
    let m = svc.controller().state().modal.unwrap_or_default();
    assert!(m.contains("M7") || m.contains("M8"), "{m}");
    let r = call(&svc, "coolant", json!({ "flood": false, "mist": false })).await;
    assert_eq!(r["sent"], json!(["M9"]));
    svc.controller().wait_for(Duration::from_secs(5), |s| !s.status.accessories.mist && !s.status.accessories.flood).await.unwrap();
}

#[tokio::test]
async fn spindles_are_listed_and_selected() {
    // The simulator has one spindle.
    let (_sim, svc) = sim_service(None, false).await;
    let l = call(&svc, "spindles_list", json!({})).await;
    assert_eq!(l, json!([{ "number": 0, "name": "simulated PWM spindle", "current": false }]));

    // A board with two spindles.
    let g = fake_grbl::start(fake_grbl::Kind::HalTwoSpindles).await;
    let svc = Service::new(Controller::spawn());
    call(&svc, "connect", json!({ "tcp": g.address })).await;
    let l = call(&svc, "spindles_list", json!({})).await;
    assert_eq!(l, json!([{ "number": 0, "name": "PWM", "current": true }, { "number": 1, "name": "Huanyang VFD", "current": false }]));
    call(&svc, "spindle_select", json!({ "number": 1 })).await;
    assert!(g.received.lock().unwrap().contains(&"M104 Q1".to_string()));
}
