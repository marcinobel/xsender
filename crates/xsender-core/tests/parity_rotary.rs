//! Parity: rotary (A axis). A 4-axis simulator stands in for a board with its
//! own A driver (like the TwoTrees TTC450 Ultra); the 3-axis simulator stands
//! in for a rotary plugged into the Y port.

mod common;
use common::*;
use serde_json::json;
use std::time::Duration;
use xsender_core::state::JobState;
use xsender_core::Origin;

const ROTARY: &str = "G21 G90\nG0 Z5\nG1 X10 F1000\nG1 A-90 F2000\nG1 A-180\nG1 X20 A-270\nM30\n";
const FOUR_AXIS: &str = "G21 G90\nG1 X5 Y5 A30 F1000\nM30\n";

fn setting(svc: &xsender_core::Service, k: u32) -> f64 {
    svc.controller().state().setting_f64(k).unwrap()
}

async fn run_to_end(svc: &xsender_core::Service) {
    call(svc, "job_run", json!({})).await;
    let s = svc.controller().wait_for(Duration::from_secs(120), |s| matches!(s.job.state, JobState::Completed | JobState::Failed | JobState::Stopped)).await.unwrap();
    assert_eq!(s.job.state, JobState::Completed, "{:?}", s.job.errors);
}

#[tokio::test]
async fn a_axis_board_sends_a_as_a() {
    let (_sim, svc) = sim_service_axes(None, true, 4).await;
    let r = call(&svc, "rotary_status", json!({})).await;
    assert_eq!(r["port"], json!("a_axis"), "{r}");
    assert_eq!(r["board_has_a"], json!(true));
    // Settings go to $103/$113 straight away.
    let r = call(&svc, "rotary_settings", json!({ "resolution": 35.556, "max_rate": 3000 })).await;
    assert_eq!(r["sent"], json!(["$103=35.556", "$113=3000"]), "{r}");
    assert!((setting(&svc, 103) - 35.556).abs() < 1e-3 && (setting(&svc, 113) - 3000.0).abs() < 1e-3);

    call(&svc, "goto", json!({ "x": -150, "y": -150, "z": -20, "machine": true })).await;
    call(&svc, "zero", json!({})).await;
    call(&svc, "file_load_text", json!({ "name": "rotary.nc", "gcode": ROTARY })).await;
    let p = call(&svc, "job_dry_run", json!({})).await;
    assert!(p["warnings"].to_string().contains("rotary_file"), "rotary file noticed: {p}");
    assert_eq!(call(&svc, "rotary_status", json!({})).await["file_kind"], json!("rotary"));
    call(&svc, "rotary_mode", json!({ "on": true })).await;
    let p = call(&svc, "job_dry_run", json!({})).await;
    assert!(!p["warnings"].to_string().contains("rotary_file"), "{p}");
    run_to_end(&svc).await;
    let s = svc.controller().state();
    // The rotary turned; Y did not move (the gSender-on-TTC450-Ultra trap).
    assert!((s.status.a.unwrap() + 270.0).abs() < 0.01, "A {:?}", s.status.a);
    assert!(s.status.wpos[1].abs() < 0.001, "Y stayed: {:?}", s.status.wpos);
    // A jog test turns A only (35.556 steps per degree: 0.03° steps).
    call(&svc, "jog", json!({ "a": 10, "feed": 1000 })).await;
    let s = svc.controller().state();
    assert!((s.status.a.unwrap() + 260.0).abs() < 0.05 && s.status.wpos[1].abs() < 0.001, "{:?} {:?}", s.status.a, s.status.wpos);
    call(&svc, "rotary_mode", json!({ "on": false })).await;
}

#[tokio::test]
async fn y_port_mode_swaps_settings_and_sends_a_as_y() {
    let (_sim, svc) = sim_service(None, true).await;
    call(&svc, "goto", json!({ "x": -150, "y": -150, "z": -20, "machine": true })).await;
    call(&svc, "zero", json!({})).await;
    let before = [setting(&svc, 101), setting(&svc, 111), setting(&svc, 20), setting(&svc, 21)];
    assert_eq!(call(&svc, "rotary_status", json!({})).await["port"], json!("y_port"));
    // The rotary Z probe needs rotary mode on this wiring.
    let e = svc.call("rotary_probe_z", json!({}), Origin::Cli).await.unwrap_err();
    assert!(format!("{e:#}").contains("turn rotary mode on first"), "{e:#}");

    call(&svc, "config_set", json!({ "patch": { "rotary": { "resolution": 19.75308642, "max_rate": 4000, "force_hard_limits": true } } })).await;
    let r = call(&svc, "rotary_mode", json!({ "on": true })).await;
    assert_eq!(r["a_sent_as_y"], json!(true), "{r}");
    assert!((setting(&svc, 101) - 19.75308642).abs() < 1e-4, "{}", setting(&svc, 101));
    assert_eq!((setting(&svc, 111), setting(&svc, 20), setting(&svc, 21)), (4000.0, 0.0, 1.0), "soft limits off, hard limits forced on");

    // Console and jog: A goes to the Y motor (19.75 steps per degree: 0.05° steps).
    call(&svc, "console_send", json!({ "line": "G90 G0 A-45" })).await;
    svc.controller().wait_for(Duration::from_secs(20), |s| s.status.state == "Idle" && (s.status.wpos[1] + 45.0).abs() < 0.06).await.unwrap();
    let j = call(&svc, "jog", json!({ "a": 15, "feed": 2000 })).await;
    assert!((svc.controller().state().status.wpos[1] + 30.0).abs() < 0.06, "{j} {:?}", svc.controller().state().status.wpos);
    assert!((call(&svc, "rotary_status", json!({})).await["position_deg"].as_f64().unwrap() + 30.0).abs() < 0.06);

    // A job's A moves run on Y.
    call(&svc, "file_load_text", json!({ "name": "rotary.nc", "gcode": ROTARY })).await;
    run_to_end(&svc).await;
    let s = svc.controller().state();
    assert!((s.status.wpos[1] + 270.0).abs() < 0.06 && (s.status.wpos[0] - 20.0).abs() < 0.01, "{:?}", s.status.wpos);

    // A and Y together cannot run on this wiring.
    call(&svc, "file_load_text", json!({ "name": "4axis.nc", "gcode": FOUR_AXIS })).await;
    let e = svc.call("job_run", json!({}), Origin::Cli).await.unwrap_err();
    assert!(format!("{e:#}").contains("rotary_four_axis"), "{e:#}");

    // Off: the machine's own values come back.
    call(&svc, "rotary_mode", json!({ "on": false })).await;
    let after = [setting(&svc, 101), setting(&svc, 111), setting(&svc, 20), setting(&svc, 21)];
    assert_eq!(before, after);
    assert_eq!(call(&svc, "rotary_status", json!({})).await["a_sent_as_y"], json!(false));
}

#[tokio::test]
async fn rotary_probe_z_sets_zero_at_the_axis_centre() {
    let (_sim, svc) = sim_service_axes(Some("-300,0,-300,0,-60"), true, 4).await;
    call(&svc, "goto", json!({ "x": -150, "y": -150, "z": -40, "machine": true })).await;
    let r = call(&svc, "rotary_probe_z", json!({ "offset": 25 })).await;
    assert_eq!(r["z_set_to"], json!(25.0));
    call(&svc, "console_send", json!({ "line": "$#" })).await;
    let g54 = svc.controller().state().offsets.get("G54").copied().unwrap();
    // The touch at machine Z -60 reads Z 25: zero is 25 mm below the surface.
    assert!((g54[2] + 85.0).abs() < 0.1, "{g54:?}");
    let s = svc.controller().state();
    assert!((s.status.mpos[2] + 58.0).abs() < 0.1, "lifted 2 mm after the touch: {:?}", s.status.mpos);
}
