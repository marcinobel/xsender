//! Lessons from the first real-machine session (TwoTrees TTC450 Ultra,
//! 2026-12-11), each checked against a fake board built from that session's
//! recorded traffic (`common/fake_ttc450.rs`).

mod common;
use common::*;
use serde_json::json;
use xsender_core::protocol::Firmware;
use xsender_core::state::ConnState;
use xsender_core::{Controller, Service};

/// The tests share one settings file: one at a time.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Connected to a fresh fake board, from xsender's default settings (generic
/// profile, default rotary values 19.753 steps/° and 8000 °/min).
async fn ultra() -> (fake_ttc450::FakeTtc450, Service, tokio::sync::MutexGuard<'static, ()>) {
    let turn = TURN.lock().await;
    home_dir();
    let b = fake_ttc450::start().await;
    let svc = Service::new(Controller::spawn());
    call(&svc, "config_set", json!({ "patch": { "machine_profile": "generic", "rotary": serde_json::to_value(xsender_core::config::RotaryConfig::default()).unwrap() } })).await;
    call(&svc, "connect", json!({ "tcp": b.address })).await;
    (b, svc, turn)
}

/// Item 7: the board names itself; xsender reads that and picks the profile.
#[tokio::test]
async fn board_name_and_firmware_are_read() {
    let (_b, svc, _turn) = ultra().await;
    let c = svc.controller().state().connection;
    assert_eq!(c.machine.as_deref(), Some("LKS_TTC-450Ultra"));
    assert_eq!(c.vendor_firmware.as_deref(), Some("1.0.41"));
    assert_eq!(c.firmware, Some(Firmware::Grbl));
    assert!(!c.firmware_assumed, "`$I` showed classic Grbl, not a guess");
    let p = call(&svc, "machine_profiles", json!({})).await;
    assert_eq!((p["suggested"].clone(), p["suggested_by"].clone()), (json!("twotrees_ttc450_ultra"), json!("name")), "{p}");
}

/// Item 8: one answer to "which axes does this board have".
#[tokio::test]
async fn axes_answer_agrees_everywhere() {
    let (_b, svc, _turn) = ultra().await;
    let s = call(&svc, "machine_summary", json!({})).await;
    let r = call(&svc, "rotary_status", json!({})).await;
    assert_eq!(s["axes"], json!("XYZA"), "{s}");
    assert_eq!(r["board_has_a"], json!(true), "{r}");
}

/// Items 3 and 6: homing through a silent cycle keeps the link, and xsender
/// knows the machine is homed although classic Grbl does not say so.
#[tokio::test]
async fn silent_homing_works_and_counts_as_homed() {
    let (_b, svc, _turn) = ultra().await;
    assert!(!svc.controller().state().status.homed);
    let r = call(&svc, "home", json!({})).await;
    assert_eq!(r["homed"], json!(true), "{r}");
    let st = svc.controller().state();
    assert_eq!(st.connection.state, ConnState::Connected, "{:?}", st.connection.last_error);
    assert!(st.status.homed, "a full `$H` that ended in ok counts as homed");
}

/// Items 9 and 10: each jog is capped by the axes that move, and the reply
/// tells the rotary angle.
#[tokio::test]
async fn jog_speed_follows_the_moving_axes_and_reports_a() {
    let (b, svc, _turn) = ultra().await;
    let jog = |a: serde_json::Value| call(&svc, "jog", a);
    let r = jog(json!({ "x": 10, "feed": 3000 })).await;
    assert_eq!(r["feed"], json!(3000.0), "X is not slowed to Z's 800: {r}");
    let r = jog(json!({ "z": -5, "feed": 3000 })).await;
    assert_eq!(r["feed"], json!(800.0), "Z keeps its own limit: {r}");
    let r = jog(json!({ "a": 90, "feed": 5000 })).await;
    assert_eq!(r["feed"], json!(4000.0), "A is capped by $113: {r}");
    assert_eq!(r["delta_a"], json!(90.0), "{r}");
    assert!((r["a"].as_f64().unwrap() - 90.0).abs() < 0.01, "{r}");
    let sent = b.received.lock().unwrap().clone();
    for l in ["$J=G21 G91 X10 F3000", "$J=G21 G91 Z-5 F800", "$J=G21 G91 A90 F4000"] {
        assert!(sent.iter().any(|s| s == l), "{l} not in {sent:?}");
    }
}

/// Item 1: rotary mode keeps the board's own A values (it wrote xsender's
/// 19.753 steps/° and 8000 °/min over them before).
#[tokio::test]
async fn rotary_mode_keeps_the_board_values() {
    let (b, svc, _turn) = ultra().await;
    let r = call(&svc, "rotary_status", json!({})).await;
    assert_eq!((r["resolution"].clone(), r["max_rate"].clone(), r["values_from"].clone()), (json!(35.556), json!(4000.0), json!("board")), "{r}");
    let r = call(&svc, "rotary_mode", json!({ "on": true })).await;
    assert_eq!(r["sent"], json!([]), "{r}");
    assert!(b.setting_writes().is_empty(), "nothing written: {:?}", b.setting_writes());
    assert_eq!(b.settings.lock().unwrap()[&103], "35.556");
    assert_eq!(b.settings.lock().unwrap()[&113], "4000.000");
    let cfg = call(&svc, "config_get", json!({})).await;
    assert_eq!((cfg["rotary"]["resolution"].clone(), cfg["rotary"]["max_rate"].clone()), (json!(35.556), json!(4000.0)), "xsender took the board's values");
    call(&svc, "rotary_mode", json!({ "on": false })).await;
    // A person saving new values still writes them (on purpose).
    let r = call(&svc, "rotary_settings", json!({ "resolution": 36.0 })).await;
    assert_eq!(r["sent"], json!(["$103=36"]), "{r}");
}

/// Item 2: the TTC450 Ultra profile matches the real machine and never
/// raises Z above its 800 mm/min.
#[tokio::test]
async fn ultra_profile_matches_the_real_machine() {
    let (b, svc, _turn) = ultra().await;
    let r = call(&svc, "machine_profile_set", json!({ "id": "twotrees_ttc450_ultra", "apply_settings": true })).await;
    let s = b.settings.lock().unwrap().clone();
    for (k, v) in [(110, 3000.0), (111, 3000.0), (112, 800.0), (130, 465.0), (131, 465.0), (132, 100.0)] {
        assert_eq!(s[&k].parse::<f64>().unwrap(), v, "${k} after the profile: {r}");
    }
    assert!(!b.setting_writes().iter().any(|w| w.starts_with("$103=") || w.starts_with("$113=") || w.starts_with("$10")), "no steps or rotary writes: {:?}", b.setting_writes());
    let st = call(&svc, "rotary_status", json!({})).await;
    assert_eq!((st["resolution"].clone(), st["max_rate"].clone()), (json!(35.556), json!(4000.0)), "{st}");
    let p = call(&svc, "machine_profiles", json!({})).await;
    assert_eq!(p["current"], json!("twotrees_ttc450_ultra"));
}
