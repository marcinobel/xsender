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

/// Tests in this file share one settings file: start each one from the
/// default rotary settings and the generic profile.
async fn fresh_rotary(svc: &xsender_core::Service) {
    call(svc, "config_set", json!({ "patch": { "machine_profile": "generic", "rotary": serde_json::to_value(xsender_core::config::RotaryConfig::default()).unwrap() } })).await;
}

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
    fresh_rotary(&svc).await;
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
    fresh_rotary(&svc).await;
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
    fresh_rotary(&svc).await;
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

#[tokio::test]
async fn rotary_surfacing_turns_the_stock_on_the_a_axis() {
    let (_sim, svc) = sim_service_axes(None, true, 4).await;
    fresh_rotary(&svc).await;
    call(&svc, "goto", json!({ "x": -250, "y": -150, "z": -60, "machine": true })).await;
    call(&svc, "zero", json!({})).await;
    let r = call(&svc, "rotary_surfacing_generate", json!({ "length": 20, "start_diameter": 30, "final_diameter": 26, "stepdown": 1, "bit_diameter": 6, "stepover": 50, "feed": 1500, "spindle_rpm": 10000 })).await;
    let g = r["gcode"].as_str().unwrap();
    // Two passes of 1 mm off the radius: 15 -> 14 -> 13.
    assert!(g.contains("(pass 1 at diameter 28)") && g.contains("(pass 2 at diameter 26)") && !g.contains("pass 3"), "{g}");
    // Pass 1 ends at 2 + 20/3 + 1 turns = 3480°; pass 2 turns back.
    assert!(g.contains("G1 X20 A3120\nG1 A3480\n(pass 2") && g.contains("G1 Z13 A3120"), "pass 2 ramps down turning back: {g}");
    assert!(g.ends_with("M5\nG10 L20 P0 A0\nM30\n"));
    assert_eq!(r["info"]["a_used"], json!(true));
    // Coarse, fast A values so the simulator runs the 3480° job within the
    // time limit (the values rotary mode used to write). Rotary mode now
    // keeps the board's own values (hazard H52), so the test sets them.
    call(&svc, "console_send", json!({ "line": "$103=19.753" })).await;
    call(&svc, "console_send", json!({ "line": "$113=8000" })).await;
    call(&svc, "console_send", json!({ "line": "$$" })).await;
    call(&svc, "rotary_mode", json!({ "on": true })).await;
    run_to_end(&svc).await;
    let s = svc.controller().state();
    assert!(s.status.a.unwrap().abs() < 0.05, "A set back to 0 without unwinding: {:?}", s.status.a);
    assert!(s.status.wpos[1].abs() < 0.001 && s.status.wpos[0].abs() < 0.001, "{:?}", s.status.wpos);
    // Bad sizes are refused.
    let e = svc.call("rotary_surfacing_generate", json!({ "start_diameter": 20, "final_diameter": 30 }), Origin::Cli).await.unwrap_err();
    assert!(format!("{e:#}").contains("larger than the final"), "{e:#}");
}

#[tokio::test]
async fn track_holes_bore_each_hole() {
    let (_sim, svc) = sim_service(None, true).await;
    fresh_rotary(&svc).await;
    // Layout geometry.
    let r = call(&svc, "rotary_track_holes_generate", json!({ "layout": "ten_holes460", "load": false })).await;
    assert_eq!(r["holes"], json!(10));
    let g = r["gcode"].as_str().unwrap();
    assert!(g.contains("G0 X1182.825 Y80") && g.contains("(hole 10)"), "last column at X 1180 (+ 2.825 mm path radius)");
    assert_eq!(g.matches("G1 Z0 F").count(), 10);
    // One pair runs on the machine: 12 mm holes with a 1/8\" bit, 3 mm deep.
    call(&svc, "goto", json!({ "x": -150, "y": -200, "z": -10, "machine": true })).await;
    call(&svc, "zero", json!({})).await;
    let r = call(&svc, "rotary_track_holes_generate", json!({ "layout": "single_pair", "bit_diameter": 3.175, "depth": 3, "pitch": 1 })).await;
    let g = r["gcode"].as_str().unwrap();
    assert_eq!(g.matches("G2 ").count(), 2 * 4, "3 helix turns and a flat turn per hole: {g}");
    let b = &r["info"]["bounds"];
    assert!((b["min"][2].as_f64().unwrap() + 3.0).abs() < 1e-6 && (b["max"][1].as_f64().unwrap() - 84.4125).abs() < 1e-3, "{b}");
    run_to_end(&svc).await;
    let e = svc.call("rotary_track_holes_generate", json!({ "bit_diameter": 12 }), Origin::Cli).await.unwrap_err();
    assert!(format!("{e:#}").contains("wider than the bit"));
}

#[tokio::test]
async fn find_center_touches_both_sides_and_sets_y_and_z() {
    // Stock 40 mm wide (machine Y -170..-130), top at machine Z -60.
    let (_sim, svc) = sim_service(Some("-300,0,-170,-130,-60"), true).await;
    fresh_rotary(&svc).await;
    call(&svc, "goto", json!({ "x": -150, "y": -147, "z": -40, "machine": true })).await;
    let r = call(&svc, "rotary_find_center", json!({ "offset": 20 })).await;
    assert!((r["rear_y"].as_f64().unwrap() + 130.0).abs() < 0.05 && (r["front_y"].as_f64().unwrap() + 170.0).abs() < 0.05, "{r}");
    assert!((r["width"].as_f64().unwrap() - 40.0).abs() < 0.1, "{r}");
    call(&svc, "console_send", json!({ "line": "$#" })).await;
    let g54 = svc.controller().state().offsets.get("G54").copied().unwrap();
    assert!((g54[1] + 150.0).abs() < 0.05, "Y 0 at the centre: {g54:?}");
    assert!((g54[2] + 80.0).abs() < 0.1, "Z 0 is 20 mm below the top: {g54:?}");
    let s = svc.controller().state();
    assert!((s.status.mpos[1] + 150.0).abs() < 0.05 && (s.status.mpos[2] + 58.0).abs() < 0.1, "{:?}", s.status.mpos);
    // On a Y-port rotary in rotary mode the Y axis turns the rotary: refused.
    call(&svc, "rotary_mode", json!({ "on": true })).await;
    let e = svc.call("rotary_find_center", json!({}), Origin::Cli).await.unwrap_err();
    assert!(format!("{e:#}").contains("turn rotary mode off first"), "{e:#}");
    call(&svc, "rotary_mode", json!({ "on": false })).await;
}

#[tokio::test]
async fn twotrees_ultra_profile_sets_travel_and_rotary() {
    let (_sim, svc) = sim_service_axes(Some("-465,0,-465,0,-90"), true, 4).await;
    fresh_rotary(&svc).await;
    // The board's factory rotary values, as on a real TTC450 Ultra.
    call(&svc, "console_send", json!({ "line": "$103=35.556" })).await;
    call(&svc, "console_send", json!({ "line": "$113=4000" })).await;
    let r = call(&svc, "machine_profiles", json!({})).await;
    assert_eq!(r["current"], json!("generic"));
    assert!(r["profiles"].as_array().unwrap().iter().any(|p| p["id"] == "twotrees_ttc450_ultra"));
    let before_steps = setting(&svc, 100);
    let r = call(&svc, "machine_profile_set", json!({ "id": "twotrees_ttc450_ultra", "apply_settings": true })).await;
    assert_eq!(r["sent"].as_array().unwrap().len(), 9, "{r}");
    assert!(r["before"]["$130"].is_string(), "old values come back: {r}");
    assert_eq!((setting(&svc, 130), setting(&svc, 131), setting(&svc, 132), setting(&svc, 110), setting(&svc, 112)), (465.0, 465.0, 100.0, 3000.0, 800.0));
    assert_eq!(setting(&svc, 100), before_steps, "no guessed steps per mm");
    let r = call(&svc, "machine_profiles", json!({})).await;
    assert_eq!((r["current"].clone(), r["suggested"].clone()), (json!("twotrees_ttc450_ultra"), json!("twotrees_ttc450_ultra")));
    // The rotary preset: a real A axis, TwoTrees chuck values.
    let s = call(&svc, "rotary_status", json!({})).await;
    assert_eq!((s["port"].clone(), s["resolution"].clone(), s["axis_height"].clone()), (json!("a_axis"), json!(35.556), json!(50.0)), "{s}");
    // Rotary mode keeps the board's own A values: nothing to write.
    let r = call(&svc, "rotary_mode", json!({ "on": true })).await;
    assert_eq!(r["sent"], json!([]), "{r}");
    assert_eq!((setting(&svc, 103), setting(&svc, 113)), (35.556, 4000.0));
    // Zero Z on the rotation axis by touching the bed 50 mm below it.
    // The board forgets its homing when the travel changes.
    call(&svc, "home", json!({})).await;
    call(&svc, "goto", json!({ "x": -200, "y": -200, "z": -70, "machine": true })).await;
    call(&svc, "rotary_probe_z", json!({ "offset": -50 })).await;
    call(&svc, "console_send", json!({ "line": "$#" })).await;
    let g54 = svc.controller().state().offsets.get("G54").copied().unwrap();
    assert!((g54[2] + 40.0).abs() < 0.1, "bed at machine Z -90 reads Z -50: {g54:?}");
    // Profile change waits while rotary mode is on.
    let e = svc.call("machine_profile_set", json!({ "id": "generic" }), Origin::Cli).await.unwrap_err();
    assert!(format!("{e:#}").contains("turn rotary mode off"), "{e:#}");
    call(&svc, "rotary_mode", json!({ "on": false })).await;
    let e = svc.call("machine_profile_set", json!({ "id": "nope" }), Origin::Cli).await.unwrap_err();
    assert!(format!("{e:#}").contains("unknown machine profile"));
}
