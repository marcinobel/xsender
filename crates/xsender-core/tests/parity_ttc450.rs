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
    assert!(r["not_on_board"].is_null(), "written, so nothing is pending: {r}");
}

/// Code review: values saved while not connected must not be replaced by the
/// board's values without a word when rotary mode goes on.
#[tokio::test]
async fn rotary_values_saved_offline_are_kept_and_shown() {
    let (b, svc, _turn) = ultra().await;
    call(&svc, "disconnect", json!({})).await;
    let r = call(&svc, "rotary_settings", json!({ "resolution": 40.0 })).await;
    assert_eq!(r["sent"], json!([]), "not connected: nothing written");
    call(&svc, "connect", json!({ "tcp": b.address })).await;
    svc.controller().wait_for(std::time::Duration::from_secs(10), |s| s.setting_f64(113).is_some()).await.expect("settings read");
    let st = call(&svc, "rotary_status", json!({})).await;
    assert_eq!(st["resolution"], json!(35.556), "the board's value is in use: {st}");
    assert_eq!(st["not_on_board"]["resolution"], json!(40.0), "the saved value is shown: {st}");
    let r = call(&svc, "rotary_mode", json!({ "on": true })).await;
    assert_eq!(r["sent"], json!([]), "rotary mode still writes nothing: {r}");
    assert!(b.setting_writes().is_empty(), "{:?}", b.setting_writes());
    let cfg = call(&svc, "config_get", json!({})).await;
    assert_eq!(cfg["rotary"]["resolution"], json!(40.0), "the person's saved value was replaced");
    assert_eq!(r["not_on_board"]["resolution"], json!(40.0), "{r}");
    call(&svc, "rotary_mode", json!({ "on": false })).await;
}

async fn reconnect(b: &fake_ttc450::FakeTtc450, svc: &Service) {
    call(svc, "connect", json!({ "tcp": b.address })).await;
    svc.controller().wait_for(std::time::Duration::from_secs(10), |s| s.setting_f64(113).is_some()).await.expect("settings read");
}

/// Code review: only a value a person saved is shown as waiting. Saving one
/// value to the board does not drop the other.
#[tokio::test]
async fn each_offline_rotary_value_waits_on_its_own() {
    let (b, svc, _turn) = ultra().await;
    call(&svc, "disconnect", json!({})).await;
    call(&svc, "rotary_settings", json!({ "resolution": 40.0 })).await;
    reconnect(&b, &svc).await;
    let st = call(&svc, "rotary_status", json!({})).await;
    assert_eq!((&st["not_on_board"]["resolution"], &st["not_on_board"]["max_rate"]), (&json!(40.0), &json!(null)), "nobody saved a speed: {st}");

    call(&svc, "disconnect", json!({})).await;
    call(&svc, "rotary_settings", json!({ "max_rate": 3000.0 })).await;
    reconnect(&b, &svc).await;
    let r = call(&svc, "rotary_settings", json!({ "resolution": 40.0 })).await;
    assert_eq!(r["sent"], json!(["$103=40"]), "{r}");
    assert_eq!((&r["not_on_board"]["resolution"], &r["not_on_board"]["max_rate"]), (&json!(null), &json!(3000.0)), "the speed still waits: {r}");
    call(&svc, "rotary_mode", json!({ "on": true })).await;
    let cfg = call(&svc, "config_get", json!({})).await;
    assert_eq!(cfg["rotary"]["max_rate"], json!(3000.0), "the person's saved speed was replaced");
    assert_eq!(b.setting_writes(), ["$103=40"], "rotary mode wrote nothing");
    call(&svc, "rotary_mode", json!({ "on": false })).await;
}

/// Code review: with the rotary on the Y port and rotary mode on, a value saved
/// while not connected is shown as waiting, and turning the mode on writes it.
#[tokio::test]
async fn an_offline_value_reaches_the_y_port() {
    let (b, svc, _turn) = ultra().await;
    call(&svc, "config_set", json!({ "patch": { "rotary": { "port": "y_port" } } })).await;
    call(&svc, "rotary_mode", json!({ "on": true })).await;
    call(&svc, "disconnect", json!({})).await;
    call(&svc, "rotary_settings", json!({ "resolution": 50.0 })).await;
    reconnect(&b, &svc).await;
    let st = call(&svc, "rotary_status", json!({})).await;
    assert_eq!(st["not_on_board"]["resolution"], json!(50.0), "the board still has the old value: {st}");
    let r = call(&svc, "rotary_mode", json!({ "on": true })).await;
    assert_eq!(r["sent"], json!(["$101=50"]), "{r}");
    assert!(r["not_on_board"].is_null(), "{r}");
    call(&svc, "rotary_mode", json!({ "on": false })).await;
    assert_eq!(b.settings.lock().unwrap()[&101], "533.000", "the machine's own Y value is back");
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

// Lessons from the second real-machine session (2026-12-15).

/// A connected board with `setup`, from xsender's default settings.
async fn ultra_with(setup: fake_ttc450::Setup) -> (fake_ttc450::FakeTtc450, Service, tokio::sync::MutexGuard<'static, ()>) {
    let turn = TURN.lock().await;
    home_dir();
    let b = fake_ttc450::start_with(setup).await;
    let svc = Service::new(Controller::spawn());
    call(&svc, "config_set", json!({ "patch": { "machine_profile": "generic" } })).await;
    call(&svc, "connect", json!({ "tcp": b.address })).await;
    (b, svc, turn)
}

/// A stop during homing: the board answers ALARM:8, unlocks itself and says
/// Idle at a position nobody knows. xsender must not trust it: not homed, and
/// no sideways go-to.
#[tokio::test]
async fn a_stop_while_homing_leaves_the_machine_not_homed() {
    let (_b, svc, _turn) = ultra().await;
    call(&svc, "home", json!({})).await;
    assert!(svc.controller().state().status.homed);
    let s = svc.clone();
    let homing = tokio::spawn(async move { s.call("home", json!({}), xsender_core::Origin::Cli).await });
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    call(&svc, "job_stop", json!({})).await;
    let h = tokio::time::timeout(std::time::Duration::from_secs(10), homing).await.expect("homing ends").unwrap();
    assert!(h.is_err(), "a stopped homing is no homing: {h:?}");
    // The board's answer to the reset ends with its banner.
    let answered = svc.controller().wait_for(std::time::Duration::from_secs(5), |s| s.status.state == "Idle" && s.interruptions > 0 && !s.status.homed).await;
    let log = call(&svc, "console_log", json!({ "limit": 20 })).await;
    let st = answered.unwrap_or_else(|_| panic!("the board unlocked itself, but xsender still counts the machine as homed; traffic: {log}"));
    assert_eq!(st.connection.state, ConnState::Connected);
    assert!(log.as_array().unwrap().iter().any(|l| l["text"] == "ALARM:8"), "the board's answer arrived: {log}");
    let r = svc.call("goto", json!({ "x": 100, "y": 100 }), xsender_core::Origin::Cli).await;
    assert!(r.as_ref().is_err_and(|e| format!("{e:#}").contains("not homed")), "{r:?}");
}

/// The board never shows `Pn:P`, so the touch test cannot see the plate.
/// It must say so instead of "not touched", which reads as a broken clip.
#[tokio::test]
async fn the_probe_test_says_this_board_does_not_show_the_probe() {
    let (_b, svc, _turn) = ultra().await;
    let t = call(&svc, "probe_test", json!({})).await;
    assert_eq!(t["board_reports_probe"], json!(false), "{t}");
    assert!(t["note"].as_str().is_some_and(|n| n.contains("does not show the probe")), "{t}");
}

/// The probe itself works on this board: the touch sets work Z.
#[tokio::test]
async fn the_probe_works_though_the_board_never_shows_the_pin() {
    let (_b, svc, _turn) = ultra_with(fake_ttc450::Setup { plate_z: Some(-20.0), ..Default::default() }).await;
    call(&svc, "probe", json!({ "kind": "z", "plate": "z_only", "z_thickness": 19 })).await;
    call(&svc, "console_send", json!({ "line": "$#" })).await;
    let g54 = svc.controller().state().offsets.get("G54").copied().unwrap();
    assert!((g54[2] - -39.0).abs() < 0.01, "{g54:?}");
}

/// Seen on the real machine: the board's own hand controller probed and left
/// G92 Z-27.201; xsender's probe then put work Z zero 27.2 mm too low.
#[tokio::test]
async fn the_probe_counts_the_shift_the_hand_controller_left() {
    let (_b, svc, _turn) = ultra_with(fake_ttc450::Setup { plate_z: Some(-20.0), g92: [0.0, 0.0, -27.201, 0.0] }).await;
    call(&svc, "probe", json!({ "kind": "z", "plate": "z_only", "z_thickness": 19 })).await;
    call(&svc, "console_send", json!({ "line": "$#" })).await;
    let st = svc.controller().state();
    let z = st.offsets.get("G54").unwrap()[2] + st.offsets.get("G92").unwrap()[2];
    assert!((z - -39.0).abs() < 0.01, "the plate top reads 19: work offset {z}");
}
