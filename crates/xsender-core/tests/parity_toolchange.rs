//! Parity: tool changes in a job (fixed sensor, flexible, standard, code,
//! pause, ignore) on the simulator. The probe surface covers the whole table
//! at machine Z -60; work Z zero is set at machine Z -50.

mod common;
use common::*;
use serde_json::{json, Value};
use std::time::Duration;
use xsender_core::state::{JobState, PauseReason};
use xsender_core::{Origin, Service};

const TABLE: &str = "-300,0,-300,0,-60";
const JOB: &str = "G21 G90\nG0 Z5\nG0 X10 Y10\nG1 Z-1 F600\nG0 Z5\nT2 M6\nG0 X20\nG1 Z-1 F600\nG0 Z5\nM30\n";

async fn setup(tc: Value) -> (xsender_core::sim::Sim, Service) {
    let (sim, svc) = sim_service(Some(TABLE), true).await;
    call(&svc, "config_set", json!({ "patch": { "toolchange": tc, "probe": { "fast_feed": 600, "slow_feed": 200, "retract": 2, "distance": 30, "z_thickness": 15 }, "spindle_delay_s": 0.5 } })).await;
    call(&svc, "goto", json!({ "x": -150, "y": -150, "z": -50, "machine": true })).await;
    call(&svc, "zero", json!({})).await;
    call(&svc, "file_load_text", json!({ "name": "two-tools.nc", "gcode": JOB })).await;
    (sim, svc)
}

async fn run_to_change(svc: &Service) -> Value {
    call(svc, "job_run", json!({})).await;
    svc.controller().wait_for(Duration::from_secs(60), |s| matches!(s.job.pause_reason, Some(PauseReason::ToolChange { tool: 2, line: 6 }))).await.unwrap();
    // The helper has recorded where to go back to.
    for _ in 0..50 {
        let t = call(svc, "toolchange_status", json!({})).await;
        if t["active"] == json!(true) {
            return t;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("tool change never became active");
}

async fn finish(svc: &Service) {
    let s = svc.controller().wait_for(Duration::from_secs(60), |s| s.job.state == JobState::Completed).await.unwrap();
    assert!(s.job.errors.is_empty(), "{:?}", s.job.errors);
    assert_eq!(call(svc, "toolchange_status", json!({})).await["active"], json!(false));
}

fn g54z(svc: &Service) -> f64 {
    svc.controller().state().offsets.get("G54").copied().unwrap()[2]
}

#[tokio::test]
async fn fixed_sensor_measures_both_tools_and_keeps_z() {
    let (_sim, svc) = setup(json!({ "strategy": "fixed_sensor", "sensor_position": [-280.0, -280.0, -30.0], "safe_z": -5.0,
        "move_to_manual": true, "manual_position": [-150.0, -20.0, -10.0] })).await;
    let t = run_to_change(&svc).await;
    assert_eq!(t["steps"], json!(["probe_initial", "manual_location", "change", "probe_new"]), "{t}");
    assert_eq!(t["resume_wpos"][0], json!(10.0));
    // Safety: no going on before the new tool is measured.
    let e = svc.call("toolchange_continue", json!({}), Origin::Cli).await.unwrap_err();
    assert!(format!("{e:#}").contains("set Z for the new tool"), "{e:#}");
    let e = svc.call("toolchange_step", json!({ "step": "probe_new" }), Origin::Cli).await.unwrap_err();
    assert!(format!("{e:#}").contains("old tool first"), "{e:#}");

    let r = call(&svc, "toolchange_step", json!({ "step": "probe_initial" })).await;
    assert!((r["reference"].as_f64().unwrap() + 10.0).abs() < 0.05, "{r}");
    call(&svc, "toolchange_step", json!({ "step": "manual_location" })).await;
    let s = svc.controller().wait_for(Duration::from_secs(10), |s| (s.status.mpos[1] + 20.0).abs() < 0.01).await.unwrap();
    assert!((s.status.mpos[0] + 150.0).abs() < 0.01 && (s.status.mpos[2] + 10.0).abs() < 0.01, "{:?}", s.status.mpos);
    call(&svc, "toolchange_step", json!({ "step": "change" })).await;
    // A 3 mm longer tool: the same surface now reads 3 mm higher.
    let before = g54z(&svc);
    call(&svc, "console_send", json!({ "line": format!("G10 L2 P1 Z{}", before - 3.0) })).await;
    call(&svc, "console_send", json!({ "line": "$#" })).await;
    let r = call(&svc, "toolchange_step", json!({ "step": "probe_new" })).await;
    assert!((r["shift"].as_f64().unwrap() + 3.0).abs() < 0.05, "{r}");
    call(&svc, "console_send", json!({ "line": "$#" })).await;
    assert!((g54z(&svc) - before).abs() < 0.05, "Z offset back where the new tool needs it: {} vs {before}", g54z(&svc));
    call(&svc, "toolchange_continue", json!({})).await;
    finish(&svc).await;
    // The second job's first change reuses the reference: no initial probe.
    call(&svc, "goto", json!({ "x": 0, "y": 0, "z": 5 })).await;
    let t = run_to_change(&svc).await;
    assert_eq!(t["steps"], json!(["manual_location", "change", "probe_new"]), "{t}");
    call(&svc, "job_stop", json!({})).await;
}

#[tokio::test]
async fn flexible_and_standard_set_z_for_the_new_tool() {
    let (_sim, svc) = setup(json!({ "strategy": "flexible" })).await;
    let t = run_to_change(&svc).await;
    assert_eq!(t["steps"], json!(["probe_initial", "change", "probe_new"]));
    // Probing happens where the tool is (the plate is off the work).
    if let Err(e) = svc.call("toolchange_step", json!({ "step": "probe_initial" }), Origin::Cli).await {
        let log = call(&svc, "console_log", json!({ "limit": 60 })).await;
        for l in log.as_array().unwrap() { eprintln!("{} {}", l["dir"], l["text"]); }
        panic!("{e:#} mpos {:?}", svc.controller().state().status.mpos);
    }
    call(&svc, "toolchange_step", json!({ "step": "change" })).await;
    let r = call(&svc, "toolchange_step", json!({ "step": "probe_new" })).await;
    assert!(r["shift"].as_f64().unwrap().abs() < 0.05, "same tool, no shift: {r}");
    call(&svc, "toolchange_continue", json!({})).await;
    finish(&svc).await;

    // Standard: probe the work surface with the touch plate (15 mm).
    call(&svc, "config_set", json!({ "patch": { "toolchange": { "strategy": "standard" } } })).await;
    call(&svc, "goto", json!({ "x": 0, "y": 0, "z": 5 })).await;
    let t = run_to_change(&svc).await;
    assert_eq!(t["steps"], json!(["change", "set_z"]));
    call(&svc, "toolchange_step", json!({ "step": "probe_plate" })).await;
    call(&svc, "console_send", json!({ "line": "$#" })).await;
    // Touch at machine -60 reads Z 15 → offset -75.
    assert!((g54z(&svc) + 75.0).abs() < 0.05, "{}", g54z(&svc));
    // The job goes back to its resume point before cutting on.
    call(&svc, "toolchange_continue", json!({})).await;
    finish(&svc).await;
}

#[tokio::test]
async fn code_pause_and_ignore_strategies() {
    // Code with skip: before and after code run, the job does not wait.
    let (_sim, svc) = setup(json!({ "strategy": "code", "skip_dialog": true, "pre_code": "G4 P0.05", "post_code": "G4 P0.06" })).await;
    call(&svc, "console_clear", json!({})).await;
    call(&svc, "job_run", json!({})).await;
    finish(&svc).await;
    let log = call(&svc, "console_log", json!({ "limit": 200 })).await.to_string();
    assert!(log.contains("G4 P0.05") && log.contains("G4 P0.06"), "{log}");

    // Code without skip: waits for the person, then runs the after code.
    call(&svc, "config_set", json!({ "patch": { "toolchange": { "skip_dialog": false } } })).await;
    call(&svc, "goto", json!({ "x": 0, "y": 0, "z": 5 })).await;
    let t = run_to_change(&svc).await;
    assert_eq!(t["steps"], json!(["change"]));
    let r = call(&svc, "toolchange_continue", json!({})).await;
    assert_eq!(r["sent"], json!(["G4 P0.06"]));
    finish(&svc).await;

    // Pause: waits; continue resumes.
    call(&svc, "config_set", json!({ "patch": { "toolchange": { "strategy": "pause" } } })).await;
    call(&svc, "goto", json!({ "x": 0, "y": 0, "z": 5 })).await;
    run_to_change(&svc).await;
    call(&svc, "toolchange_continue", json!({})).await;
    finish(&svc).await;

    // Ignore: no pause at all.
    call(&svc, "config_set", json!({ "patch": { "toolchange": { "strategy": "ignore" } } })).await;
    call(&svc, "goto", json!({ "x": 0, "y": 0, "z": 5 })).await;
    call(&svc, "job_run", json!({})).await;
    finish(&svc).await;

    // The firmware acknowledge only works while grblHAL waits in state Tool.
    let e = svc.call("toolchange_ack", json!({}), Origin::Cli).await.unwrap_err();
    assert!(format!("{e:#}").contains("not waiting"), "{e:#}");
}

/// The work offset the board uses on Z: G54 + G92 + tool length offset.
fn wco_z(svc: &Service) -> f64 {
    let st = svc.controller().state();
    ["G54", "G92", "TLO"].iter().map(|k| st.offsets.get(*k).copied().unwrap_or([0.0; 3])[2]).sum()
}

/// A G92 shift on the board must not move the Z that a tool change sets:
/// the plate still reads its thickness, and the same tool reads the same Z.
#[tokio::test]
async fn a_g92_shift_does_not_move_the_z_a_tool_change_sets() {
    let (_sim, svc) = setup(json!({ "strategy": "flexible" })).await;
    call(&svc, "console_send", json!({ "line": "G92 Z4" })).await;
    call(&svc, "console_send", json!({ "line": "$#" })).await;
    let before = wco_z(&svc);
    assert!(svc.controller().state().offsets.get("G92").unwrap()[2].abs() > 1.0, "the test needs a real shift");
    run_to_change(&svc).await;
    call(&svc, "toolchange_step", json!({ "step": "probe_initial" })).await;
    call(&svc, "toolchange_step", json!({ "step": "change" })).await;
    call(&svc, "toolchange_step", json!({ "step": "probe_new" })).await;
    call(&svc, "console_send", json!({ "line": "$#" })).await;
    assert!((wco_z(&svc) - before).abs() < 0.05, "same tool, same Z: {} vs {before}", wco_z(&svc));
    call(&svc, "toolchange_continue", json!({})).await;
    finish(&svc).await;

    call(&svc, "config_set", json!({ "patch": { "toolchange": { "strategy": "standard" } } })).await;
    call(&svc, "goto", json!({ "x": 0, "y": 0, "z": 5 })).await;
    run_to_change(&svc).await;
    call(&svc, "toolchange_step", json!({ "step": "probe_plate" })).await;
    call(&svc, "console_send", json!({ "line": "$#" })).await;
    // Touch at machine -60 reads Z 15.
    assert!((wco_z(&svc) + 75.0).abs() < 0.05, "{}", wco_z(&svc));
    call(&svc, "job_stop", json!({})).await;
}
