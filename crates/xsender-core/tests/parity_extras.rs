//! Parity: laser outline with the laser on, and the watch folder.

mod common;
use common::*;
use serde_json::json;
use xsender_core::Origin;

const SQUARE: &str = "G21 G90\nG0 Z5\nG0 X10 Y10\nG1 Z-1 F300\nG1 X40\nG1 Y30\nG1 X10\nG1 Y10\nG0 Z5\nM30\n";

#[tokio::test]
async fn laser_outline_keeps_the_laser_on_at_low_power() {
    let (_sim, svc) = sim_service(None, true).await;
    call(&svc, "goto", json!({ "x": -150, "y": -150, "z": -20, "machine": true })).await;
    call(&svc, "zero", json!({})).await;
    call(&svc, "file_load_text", json!({ "name": "square.nc", "gcode": SQUARE })).await;

    // Spindle mode: the setting does nothing.
    call(&svc, "config_set", json!({ "patch": { "laser_outline_power": 5.0 } })).await;
    let r = call(&svc, "job_outline", json!({ "feed": 2000 })).await;
    assert_eq!(r["laser_power"], json!(0.0));
    assert!(!r["gcode"].to_string().contains("M4"), "{r}");

    // Laser mode, max S 1000: 5 % is S50, on only while tracing.
    call(&svc, "settings_set", json!({ "key": 32, "value": 1 })).await;
    call(&svc, "settings_set", json!({ "key": 30, "value": 1000 })).await;
    let r = call(&svc, "job_outline", json!({ "feed": 0 })).await;
    let g: Vec<String> = serde_json::from_value(r["gcode"].clone()).unwrap();
    assert_eq!(g[3], "M4 S50", "{g:?}");
    assert!(g[2].starts_with("G0 X"), "moves to the start unlit: {g:?}");
    assert!(g[4..g.len() - 1].iter().all(|l| l.starts_with("G1 F1000")), "lit moves are feed moves: {g:?}");
    assert_eq!(g.last().unwrap(), "M5 S0");
    assert_eq!(r["traced"], json!(5));
    let s = svc.controller().state();
    assert!(!s.status.accessories.spindle_cw && !s.status.accessories.spindle_ccw, "laser off afterwards");

    // An agent may not fire the laser this way: by default a person must
    // approve, and with approval off the laser rule still refuses.
    let e = svc.call("job_outline", json!({}), Origin::Agent).await.unwrap_err();
    assert!(format!("{e:#}").contains("APPROVAL_PENDING"), "{e:#}");
    call(&svc, "policy_set", json!({ "policy": { "agent_confirm_motion": false } })).await;
    let e = svc.call("job_outline", json!({}), Origin::Agent).await.unwrap_err();
    assert!(format!("{e:#}").contains("a person must start a laser outline"), "{e:#}");
    call(&svc, "settings_set", json!({ "key": 32, "value": 0 })).await;
}

#[tokio::test]
async fn watch_folder_lists_gcode_newest_first() {
    let (_sim, svc) = sim_service(None, true).await;
    assert_eq!(call(&svc, "watch_files", json!({})).await["files"], json!([]));
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("old.nc"), SQUARE).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    std::fs::write(dir.path().join("new.gcode"), SQUARE).unwrap();
    std::fs::write(dir.path().join("notes.pdf"), "x").unwrap();
    call(&svc, "config_set", json!({ "patch": { "watch_dir": dir.path().to_string_lossy() } })).await;
    let r = call(&svc, "watch_files", json!({})).await;
    let names: Vec<&str> = r["files"].as_array().unwrap().iter().map(|f| f["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["new.gcode", "old.nc"]);
    let path = r["files"][0]["path"].as_str().unwrap().to_string();
    call(&svc, "file_load", json!({ "path": path })).await;
    assert_eq!(call(&svc, "status", json!({})).await["file"]["name"], json!("new.gcode"));
    // A folder that is gone is an error the person can read.
    call(&svc, "config_set", json!({ "patch": { "watch_dir": "/nonexistent/xsender-watch" } })).await;
    let e = svc.call("watch_files", json!({}), Origin::Cli).await.unwrap_err();
    assert!(format!("{e:#}").contains("read watch folder"), "{e:#}");
}
