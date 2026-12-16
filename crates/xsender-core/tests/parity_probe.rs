//! Parity: probing routines, plate types, corners, settings, plan and circuit test.
//! The simulator's "plate" is a box: X -200..-100, Y -200..-100, top Z -50
//! (machine). It triggers when the bit centre enters the box.

mod common;
use common::*;
use serde_json::json;
use xsender_core::Origin;

const PLATE: &str = "-200,-100,-200,-100,-50";

fn g54(svc: &xsender_core::Service) -> [f64; 3] {
    svc.controller().state().offsets.get("G54").copied().unwrap()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.05
}

#[tokio::test]
async fn corner_choice_sets_zero_at_that_corner() {
    let (_sim, svc) = sim_service(Some(PLATE), true).await;
    // XY-only: the bit starts just above the plate (3 mm).
    call(&svc, "goto", json!({ "x": -110, "y": -110, "z": -47, "machine": true })).await;
    let r = call(&svc, "probe", json!({ "kind": "xy", "corner": "back_right", "xy_thickness": 5, "bit_diameter": 6 })).await;
    let o = g54(&svc);
    // Back-right: zero is 3 (radius) + 5 (wall) inside the right and back faces.
    assert!(near(o[0], -108.0) && near(o[1], -108.0), "{o:?} {r}");
}

#[tokio::test]
async fn single_axis_routines_touch_one_wall() {
    let (_sim, svc) = sim_service(Some(PLATE), true).await;
    call(&svc, "goto", json!({ "x": -190, "y": -190, "z": -47, "machine": true })).await;
    call(&svc, "zero", json!({})).await;
    let before = g54(&svc);
    call(&svc, "probe", json!({ "kind": "x", "xy_thickness": 5, "bit_diameter": 6 })).await;
    let o = g54(&svc);
    assert!(near(o[0], -192.0) && near(o[1], before[1]) && near(o[2], before[2]), "{o:?}");
    call(&svc, "goto", json!({ "x": -190, "y": -190, "z": -47, "machine": true })).await;
    call(&svc, "probe", json!({ "kind": "y", "xy_thickness": 5, "bit_diameter": 6 })).await;
    let o = g54(&svc);
    assert!(near(o[1], -192.0), "{o:?}");
}

#[tokio::test]
async fn z_puck_and_3d_probe_plates() {
    let (_sim, svc) = sim_service(Some(PLATE), true).await;
    // Z-only puck: 20 mm tall; it refuses XY routines.
    call(&svc, "goto", json!({ "x": -150, "y": -150, "z": -40, "machine": true })).await;
    call(&svc, "probe", json!({ "kind": "z", "plate": "z_only", "z_thickness": 20 })).await;
    assert!(near(g54(&svc)[2], -70.0), "{:?}", g54(&svc));
    let e = svc.call("probe", json!({ "kind": "xyz", "plate": "z_only" }), Origin::Cli).await.unwrap_err();
    assert!(format!("{e:#}").contains("Z-only"), "{e:#}");

    // 3D probe: touches the stock directly; tip 2 mm, no wall.
    call(&svc, "goto", json!({ "x": -190, "y": -190, "z": -40, "machine": true })).await;
    svc.call("config_set", json!({ "patch": { "probe": { "tip_diameter": 2.0, "z_offset": 0.0 } } }), Origin::Ui).await.unwrap();
    call(&svc, "probe", json!({ "kind": "xyz", "plate": "probe3d" })).await;
    let o = g54(&svc);
    assert!(near(o[2], -50.0) && near(o[0], -199.0) && near(o[1], -199.0), "{o:?}");
}

#[tokio::test]
async fn probe_settings_travel_feed_and_final_lift() {
    let (_sim, svc) = sim_service(Some(PLATE), true).await;
    svc.call("config_set", json!({ "patch": { "probe": { "travel_feed": 900.0, "final_retract": 8.0, "fast_feed": 200.0, "slow_feed": 50.0, "retract": 1.5, "distance": 25.0 } } }), Origin::Ui)
        .await
        .unwrap();
    call(&svc, "goto", json!({ "x": -190, "y": -190, "z": -40, "machine": true })).await;
    call(&svc, "probe", json!({ "kind": "xyz", "xy_thickness": 5, "bit_diameter": 6 })).await;
    let log = call(&svc, "console_log", json!({ "limit": 120 })).await;
    let out: Vec<String> = log.as_array().unwrap().iter().filter(|l| l["dir"] == "out").map(|l| l["text"].as_str().unwrap().to_string()).collect();
    assert!(out.contains(&"G38.2 Z-25 F200".to_string()), "{out:?}");
    assert!(out.contains(&"G38.2 Z-2.5 F50".to_string()), "{out:?}");
    assert!(out.iter().any(|l| l.starts_with("G1 X-15 F900")), "{out:?}");
    // Ends 8 mm above the plate top.
    let z = svc.controller().state().status.mpos[2];
    assert!((z - -42.0).abs() < 0.15, "{z}");
}

#[tokio::test]
async fn plan_shows_the_routine_without_moving_and_circuit_test_reads_the_pin() {
    let (_sim, svc) = sim_service(Some(PLATE), true).await;
    call(&svc, "goto", json!({ "x": -150, "y": -150, "z": -40, "machine": true })).await;
    let before = svc.controller().state().status.mpos;
    let p = call(&svc, "probe_plan", json!({ "kind": "xyz", "corner": "front_left" })).await;
    let lines: Vec<&str> = p["lines"].as_array().unwrap().iter().map(|l| l.as_str().unwrap()).collect();
    assert!(lines[0] == "G91 G21" && lines.iter().any(|l| l.starts_with("G38.2 X")), "{lines:?}");
    assert!(p["path"].as_array().unwrap().len() > 8);
    assert_eq!(svc.controller().state().status.mpos, before, "planning does not move");

    let t = call(&svc, "probe_test", json!({})).await;
    assert_eq!(t["triggered"], json!(false));
    // Push the bit into the plate: the probe input turns on.
    call(&svc, "goto", json!({ "z": -52, "machine": true })).await;
    let w = svc.controller().wait_for(std::time::Duration::from_secs(3), |s| s.status.pins.contains('P')).await;
    assert!(w.is_ok(), "pins: {}", svc.controller().state().status.pins);
    let t = call(&svc, "probe_test", json!({})).await;
    assert_eq!(t["triggered"], json!(true));
}

/// The work offset the board uses on each axis: active G54 + G92 + tool length offset.
fn wco(svc: &xsender_core::Service) -> [f64; 3] {
    let st = svc.controller().state();
    let get = |k: &str| st.offsets.get(k).copied().unwrap_or([0.0; 3]);
    let (g54, g92, tlo) = (get("G54"), get("G92"), get("TLO"));
    [0, 1, 2].map(|i| g54[i] + g92[i] + tlo[i])
}

/// A G92 shift left on the board (the TTC450's own controller sets one when
/// it probes) must not move the zero the probe sets: the touch still reads
/// the plate thickness.
#[tokio::test]
async fn probe_z_counts_a_g92_shift_on_the_board() {
    let (_sim, svc) = sim_service(Some(PLATE), true).await;
    call(&svc, "goto", json!({ "x": -150, "y": -150, "z": -40, "machine": true })).await;
    call(&svc, "console_send", json!({ "line": "G92 Z10" })).await;
    call(&svc, "console_send", json!({ "line": "$#" })).await;
    let g92 = svc.controller().state().offsets.get("G92").copied().unwrap();
    assert!(g92[2].abs() > 1.0, "the test needs a real shift: {g92:?}");
    call(&svc, "probe", json!({ "kind": "z", "plate": "z_only", "z_thickness": 20 })).await;
    call(&svc, "console_send", json!({ "line": "$#" })).await;
    // Plate top at machine Z -50 reads work Z 20: the board's offset is -70.
    assert!(near(wco(&svc)[2], -70.0), "work offset {:?}", wco(&svc));
}

#[tokio::test]
async fn probe_x_counts_a_g92_shift_on_the_board() {
    let (_sim, svc) = sim_service(Some(PLATE), true).await;
    call(&svc, "goto", json!({ "x": -190, "y": -190, "z": -47, "machine": true })).await;
    call(&svc, "console_send", json!({ "line": "G92 X7" })).await;
    call(&svc, "probe", json!({ "kind": "x", "xy_thickness": 5, "bit_diameter": 6 })).await;
    call(&svc, "console_send", json!({ "line": "$#" })).await;
    assert!(near(wco(&svc)[0], -192.0), "work offset {:?}", wco(&svc));
}

#[tokio::test]
async fn probe_z_counts_a_tool_length_offset() {
    let (_sim, svc) = sim_service(Some(PLATE), true).await;
    call(&svc, "goto", json!({ "x": -150, "y": -150, "z": -40, "machine": true })).await;
    call(&svc, "console_send", json!({ "line": "G43.1 Z2" })).await;
    call(&svc, "console_send", json!({ "line": "$#" })).await;
    let tlo = svc.controller().state().offsets.get("TLO").copied().unwrap_or([0.0; 3]);
    assert!(near(tlo[2], 2.0), "xsender reads the tool length offset: {tlo:?}");
    call(&svc, "probe", json!({ "kind": "z", "plate": "z_only", "z_thickness": 20 })).await;
    call(&svc, "console_send", json!({ "line": "$#" })).await;
    assert!(near(wco(&svc)[2], -70.0), "work offset {:?}", wco(&svc));
}
