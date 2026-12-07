//! Parity: machine status, DRO, zeroing, homing, go-to and work offsets.

mod common;
use common::*;
use serde_json::json;
use std::time::Duration;
use xsender_core::service::active_wcs;
use xsender_core::state::JobState;
use xsender_core::Origin;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.01
}

#[tokio::test]
async fn soft_limit_alarm_has_plain_description_and_unlock() {
    let (_sim, svc) = sim_service(None, true).await;
    // A raw move past travel trips the controller's soft limit.
    let _ = svc.call("console_send", json!({ "line": "G53 G0 X10" }), Origin::Cli).await;
    let st = wait_state(&svc, 10, "Alarm").await;
    let a = st.alarm.expect("alarm info");
    assert_eq!(a.code, 2);
    assert!(a.title.to_lowercase().contains("soft limit"), "{a:?}");
    assert!(!a.help.is_empty());
    // Soft-limit alarms need a reset before $X; unlock does both.
    let r = call(&svc, "unlock", json!({})).await;
    assert_eq!(r["reset_first"], json!(true));
    wait_state(&svc, 10, "Idle").await;
}

#[tokio::test]
async fn homing_required_alarm_is_reported() {
    let (_sim, svc) = sim_service(None, false).await;
    // $22 bit 2: grblHAL locks after a reset until the machine is homed.
    call(&svc, "settings_set", json!({ "key": 22, "value": 5 })).await;
    call(&svc, "soft_reset", json!({})).await;
    let st = wait_state(&svc, 10, "Alarm").await;
    let a = st.alarm.expect("alarm info");
    assert_eq!(a.code, 11, "{a:?}");
    assert!(a.title.to_lowercase().contains("homing"), "{a:?}");
    call(&svc, "home", json!({})).await;
    assert!(svc.controller().state().status.homed);
}

#[tokio::test]
async fn single_axis_homing_and_corners() {
    let (_sim, svc) = sim_service(None, true).await;
    // $22 bit 1: allow $HX/$HY/$HZ.
    call(&svc, "settings_set", json!({ "key": 22, "value": 3 })).await;
    call(&svc, "goto", json!({ "x": -100, "y": -100, "z": -20, "machine": true })).await;
    let r = svc.call("home", json!({ "axes": "Z" }), Origin::Cli).await;
    match r {
        Ok(_) => {
            let st = svc.controller().state();
            assert!(near(st.status.mpos[0], -100.0) && st.status.mpos[2] > -2.0, "only Z moved: {:?}", st.status.mpos);
        }
        Err(e) => panic!("single-axis homing: {e:#}"),
    }
    for (c, x, y) in [("back_left", -298.0, -2.0), ("front_right", -2.0, -298.0), ("front_left", -298.0, -298.0), ("back_right", -2.0, -2.0)] {
        call(&svc, "goto_corner", json!({ "corner": c })).await;
        let p = svc.controller().state().status.mpos;
        assert!(near(p[0], x) && near(p[1], y), "{c}: {p:?}");
    }
    assert!(svc.call("goto_corner", json!({ "corner": "middle" }), Origin::Cli).await.is_err());
}

#[tokio::test]
async fn zero_typed_position_and_goto_variants() {
    let (_sim, svc) = sim_service(None, true).await;
    call(&svc, "goto", json!({ "x": -150, "y": -150, "z": -50, "machine": true })).await;
    call(&svc, "zero", json!({ "axes": "X" })).await;
    let w = svc.controller().state().status.wpos;
    assert!(near(w[0], 0.0) && !near(w[1], 0.0));
    call(&svc, "zero", json!({})).await;
    assert!(svc.controller().state().status.wpos.iter().all(|v| near(*v, 0.0)));
    // Typed value: the current spot now reads X 12.5.
    call(&svc, "set_position", json!({ "x": 12.5 })).await;
    assert!(near(svc.controller().state().status.wpos[0], 12.5));
    call(&svc, "zero", json!({ "axes": "X" })).await;

    // Absolute and relative go-to.
    call(&svc, "goto", json!({ "x": 10, "y": 5 })).await;
    let w = svc.controller().state().status.wpos;
    assert!(near(w[0], 10.0) && near(w[1], 5.0), "{w:?}");
    call(&svc, "goto", json!({ "x": 2.5, "relative": true })).await;
    call(&svc, "goto", json!({ "x": 2.5, "y": -5, "relative": true })).await;
    let w = svc.controller().state().status.wpos;
    assert!(near(w[0], 15.0) && near(w[1], 0.0), "{w:?}");

    // XY go-to lifts to safe height first (5 mm below Z top, machine).
    call(&svc, "goto_zero", json!({ "axes": "XY" })).await;
    let log = call(&svc, "console_log", json!({ "limit": 30 })).await;
    let out: Vec<String> = log.as_array().unwrap().iter().filter(|l| l["dir"] == "out").map(|l| l["text"].as_str().unwrap().to_string()).collect();
    let lift = out.iter().rposition(|l| l == "G53 G0 Z-5").expect("safe lift");
    let xy = out.iter().rposition(|l| l.starts_with("G90 G0 X0 Y0")).expect("xy move");
    assert!(lift < xy, "{out:?}");
    // Z zero last.
    call(&svc, "goto_zero", json!({ "axes": "Z" })).await;
    assert!(svc.controller().state().status.wpos.iter().all(|v| near(*v, 0.0)));

    // Park.
    call(&svc, "goto", json!({ "x": -20, "y": -30, "z": -5, "machine": true })).await;
    call(&svc, "park_set", json!({})).await;
    call(&svc, "goto_zero", json!({ "axes": "XY" })).await;
    call(&svc, "park", json!({})).await;
    let p = svc.controller().state().status.mpos;
    assert!(near(p[0], -20.0) && near(p[1], -30.0), "{p:?}");
}

#[tokio::test]
async fn work_offsets_select_and_restore_after_m30() {
    let (_sim, svc) = sim_service(None, true).await;
    call(&svc, "goto", json!({ "x": -100, "y": -100, "z": -20, "machine": true })).await;
    call(&svc, "wcs_select", json!({ "wcs": 2 })).await;
    assert_eq!(active_wcs(&svc.controller().state()).as_deref(), Some("G55"));
    call(&svc, "zero", json!({})).await;
    let offs = call(&svc, "offsets", json!({})).await;
    assert!(near(offs["G55"][0].as_f64().unwrap(), -100.0), "{offs}");

    let run = |svc: xsender_core::Service| async move {
        call(&svc, "file_load_text", json!({ "name": "m30.nc", "gcode": "G21 G90\nG0 X1 Y1\nG0 X0 Y0\nM30\n" })).await;
        call(&svc, "job_run", json!({})).await;
        svc.controller().wait_for(Duration::from_secs(30), |s| s.job.state == JobState::Completed).await.unwrap();
        tokio::time::sleep(Duration::from_millis(1500)).await;
        call(&svc, "console_send", json!({ "line": "$G" })).await;
        active_wcs(&svc.controller().state())
    };
    // Default: the job's work offset comes back after M30.
    assert_eq!(run(svc.clone()).await.as_deref(), Some("G55"));
    // Option on: M30 leaves the machine in G54, as the firmware does.
    svc.call("config_set", json!({ "patch": { "revert_wcs_at_end": true } }), Origin::Ui).await.unwrap();
    call(&svc, "wcs_select", json!({ "wcs": 2 })).await;
    let after = run(svc.clone()).await;
    svc.call("config_set", json!({ "patch": { "revert_wcs_at_end": false } }), Origin::Ui).await.unwrap();
    assert_eq!(after.as_deref(), Some("G54"));
}
