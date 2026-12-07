//! Parity: jogging (diagonal and continuous, A axis) and shortcut files.

mod common;
use common::*;
use serde_json::json;
use std::time::Duration;
use xsender_core::{Controller, Origin, Service};

#[tokio::test]
async fn diagonal_continuous_jog_moves_two_axes_and_stops() {
    let (_sim, svc) = sim_service(None, true).await;
    call(&svc, "goto", json!({ "x": -150, "y": -150, "z": -20, "machine": true })).await;
    let before = svc.controller().state().status.mpos;
    let r = call(&svc, "jog_continuous", json!({ "x": 1, "y": -1, "feed": 1500 })).await;
    assert!(r["command"].as_str().unwrap().starts_with("$J=G21 G91 X"), "{r}");
    assert!(r["command"].as_str().unwrap().contains(" Y-"), "{r}");
    for _ in 0..6 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        call(&svc, "jog_keepalive", json!({})).await;
    }
    call(&svc, "jog_stop", json!({})).await;
    wait_state(&svc, 15, "Idle").await;
    let after = svc.controller().state().status.mpos;
    assert!(after[0] > before[0] + 1.0 && after[1] < before[1] - 1.0, "{before:?} → {after:?}");
    assert!((after[2] - before[2]).abs() < 1e-3);
}

#[tokio::test]
async fn a_axis_jog_is_sent_without_clamping() {
    home_dir();
    let g = fake_grbl::start(fake_grbl::Kind::Grbl11).await;
    let svc = Service::new(Controller::spawn());
    call(&svc, "connect", json!({ "tcp": g.address })).await;
    call(&svc, "jog", json!({ "a": 90, "feed": 1000, "wait": false })).await;
    call(&svc, "jog_continuous", json!({ "axis": "a", "direction": -1, "feed": 500 })).await;
    let rx = g.received.lock().unwrap().clone();
    // Feed is capped to the board's max rate ($110=500 on this board).
    assert!(rx.contains(&"$J=G21 G91 A90 F500".to_string()), "{rx:?}");
    assert!(rx.iter().any(|l| l.starts_with("$J=G21 G91 A-100000 F500")), "{rx:?}");
}

#[tokio::test]
async fn shortcuts_export_import_and_printable_list() {
    let home = home_dir();
    let svc = Service::new(Controller::spawn());
    let json_path = home.join("keys.json");
    let html_path = home.join("keys.html");
    let r = call(&svc, "shortcuts_export", json!({ "path": json_path })).await;
    assert!(r["count"].as_u64().unwrap() >= 58);
    call(&svc, "shortcuts_export", json!({ "path": html_path, "format": "html" })).await;
    let html = std::fs::read_to_string(&html_path).unwrap();
    assert!(html.contains("<td>zero x</td><td>Shift+Q</td>"), "{}", &html[..400.min(html.len())]);

    // Change a binding, then import the saved file back.
    svc.call("config_set", json!({ "patch": { "shortcuts": { "zero_x": "Ctrl+1" }, "shortcuts_disabled": ["home"] } }), Origin::Ui).await.unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&json_path).unwrap()).unwrap();
    v["disabled"] = json!(["jog_stop"]);
    std::fs::write(&json_path, v.to_string()).unwrap();
    // Agents cannot import shortcut files; a person can.
    assert!(svc.call("shortcuts_import", json!({ "path": json_path }), Origin::Agent).await.is_err());
    svc.call("shortcuts_import", json!({ "path": json_path }), Origin::Ui).await.unwrap();
    let c = call(&svc, "config_get", json!({})).await;
    assert_eq!(c["shortcuts"]["zero_x"], json!("Shift+Q"));
    assert_eq!(c["shortcuts_disabled"], json!(["jog_stop"]));
}
