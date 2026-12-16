//! The daemon's counts behind the window's position mark (hazard H70), end
//! to end through the service on fake boards, no simulator: a full `$H`
//! raises `full_homings` by exactly one, and an alarm that may lose the
//! position raises `position_alarms`, also when the board unlocks itself
//! right after.

mod common;
use common::*;
use serde_json::json;
use std::time::Duration;
use xsender_core::state::PositionAlarms;
use xsender_core::{Controller, Origin, Service};

/// The tests share one settings file: one at a time.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Classic Grbl 1.1, silent while it homes (the TTC450 Ultra too): only the
/// `ok` to `$H` tells the homing ended well.
#[tokio::test]
async fn one_home_on_a_silent_board_counts_once() {
    let _turn = TURN.lock().await;
    home_dir();
    let b = fake_grbl11::Board::start().await;
    let svc = Service::new(Controller::spawn());
    call(&svc, "connect", json!({ "tcp": b.address })).await;
    let before = svc.controller().state().full_homings;
    call(&svc, "home", json!({})).await;
    // A few more reports, so a report from after the homing could count it again.
    let seq = svc.controller().state().status.seq;
    svc.controller().wait_for(Duration::from_secs(5), |s| s.status.seq >= seq + 3).await.expect("reports come after the homing");
    let st = svc.controller().state();
    assert_eq!(st.full_homings, before + 1, "one `$H`, one full homing");
    assert_eq!(st.position_alarms, PositionAlarms::default(), "no alarm on the way");
}

/// The TTC450 Ultra stopped while it homes: `ALARM:8`, then it unlocks
/// itself and reports Idle at a position nobody knows. The daemon never
/// shows the Alarm state, so only the count tells a front end.
#[tokio::test]
async fn a_stop_while_homing_on_the_ttc450_counts_alarm_8() {
    let _turn = TURN.lock().await;
    home_dir();
    let b = fake_ttc450::start().await;
    let svc = Service::new(Controller::spawn());
    call(&svc, "config_set", json!({ "patch": { "machine_profile": "generic" } })).await;
    call(&svc, "connect", json!({ "tcp": b.address })).await;
    let s = svc.clone();
    let homing = tokio::spawn(async move { s.call("home", json!({}), Origin::Cli).await });
    // The fake stays silent for six seconds while it homes.
    tokio::time::sleep(Duration::from_secs(2)).await;
    call(&svc, "job_stop", json!({})).await;
    let h = tokio::time::timeout(Duration::from_secs(10), homing).await.expect("homing ends").unwrap();
    assert!(h.is_err(), "a stopped homing is no homing: {h:?}");
    // The board's answer to the reset ends with its banner.
    let log = banner_after_alarm_8(&svc).await;
    let st = svc.controller().state();
    assert_eq!(st.status.state, "Idle", "the board unlocked itself: {log}");
    assert_eq!(st.position_alarms, PositionAlarms { count: 1, last: Some(8) }, "{log}");
    assert_eq!(st.full_homings, 0, "the stopped homing does not count");
}

/// Waits until the console shows `ALARM:8` and then the board's banner, and
/// returns the console; panics with it after five seconds.
async fn banner_after_alarm_8(svc: &Service) -> serde_json::Value {
    let mut log = json!([]);
    for _ in 0..100 {
        log = call(svc, "console_log", json!({ "limit": 15 })).await;
        let texts: Vec<&str> = log.as_array().into_iter().flatten().filter_map(|l| l["text"].as_str()).collect();
        let alarm = texts.iter().position(|t| *t == "ALARM:8");
        if alarm.is_some_and(|i| texts[i..].iter().any(|t| t.starts_with("Grbl 1.1h"))) {
            // One report after the banner, so the state is from after it.
            let seq = svc.controller().state().status.seq;
            svc.controller().wait_for(Duration::from_secs(5), |s| s.status.seq > seq).await.expect("a report after the banner");
            return log;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("no ALARM:8 and banner from the board; console: {log}");
}
