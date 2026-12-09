//! Parity: firmware settings (snapshot, changed, reset one, apply many,
//! import/export, firmware reset, grbl groups and types) and xsender's own
//! preferences (export/import/reset, settings backup schedule).

mod common;
use common::*;
use serde_json::{json, Value};
use std::time::Duration;
use xsender_core::{Controller, Origin, Service};

fn row(list: &Value, key: u32) -> Value {
    list.as_array().unwrap().iter().find(|r| r["key"] == json!(key)).cloned().unwrap_or(Value::Null)
}

#[tokio::test]
async fn snapshot_shows_changes_and_resets_one_setting() {
    let (_sim, svc) = sim_service(None, false).await;
    call(&svc, "settings_snapshot", json!({})).await;
    let l = call(&svc, "settings_list", json!({})).await;
    assert!(l.as_array().unwrap().iter().all(|r| r["changed"] == json!(false)), "nothing changed right after a snapshot");
    assert_eq!(row(&l, 112)["group"], json!("Z-axis"));

    call(&svc, "settings_set", json!({ "key": 112, "value": "1200" })).await;
    let l = call(&svc, "settings_list", json!({})).await;
    assert_eq!(row(&l, 112)["changed"], json!(true));
    assert_eq!(row(&l, 112)["snapshot"], json!("1500.000"), "{}", row(&l, 112));
    assert_eq!(l.as_array().unwrap().iter().filter(|r| r["changed"] == json!(true)).count(), 1);

    call(&svc, "settings_reset", json!({ "key": 112 })).await;
    let l = call(&svc, "settings_list", json!({})).await;
    assert_eq!(row(&l, 112)["changed"], json!(false));
}

#[tokio::test]
async fn apply_many_export_import_and_firmware_reset() {
    let (_sim, svc) = sim_service(None, false).await;
    let r = call(&svc, "settings_set_many", json!({ "values": { "130": "280", "131": "290" } })).await;
    assert_eq!(r["applied"], json!(["$130=280", "$131=290"]));
    let st = svc.controller().state();
    assert_eq!((st.setting_f64(130), st.setting_f64(131)), (Some(280.0), Some(290.0)));

    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("fw.txt").to_string_lossy().to_string();
    let r = call(&svc, "settings_export", json!({ "path": p })).await;
    assert!(r["exported"].as_u64().unwrap() > 20);
    assert!(std::fs::read_to_string(&p).unwrap().contains("$130=280"));
    call(&svc, "settings_set", json!({ "key": 130, "value": "100" })).await;
    let r = call(&svc, "settings_import", json!({ "path": p })).await;
    assert_eq!(r["errors"], json!([]), "{r}");
    assert_eq!(svc.controller().state().setting_f64(130), Some(280.0));

    call(&svc, "settings_restore_defaults", json!({})).await;
    let s = svc.controller().wait_for(Duration::from_secs(10), |s| s.setting_f64(130) != Some(280.0)).await;
    assert!(s.is_ok(), "firmware defaults are back: $130={:?}", svc.controller().state().setting_f64(130));
}

#[tokio::test]
async fn grbl_boards_get_groups_and_input_types() {
    home_dir();
    let g = fake_grbl::start(fake_grbl::Kind::Grbl11).await;
    let svc = Service::new(Controller::spawn());
    call(&svc, "connect", json!({ "tcp": g.address })).await;
    let l = call(&svc, "settings_list", json!({})).await;
    assert_eq!(row(&l, 22)["kind"], json!("bool"));
    assert_eq!(row(&l, 22)["group"], json!("Homing"));
    assert_eq!(row(&l, 110)["group"], json!("X-axis"));
    assert_eq!(row(&l, 110)["kind"], json!("decimal"));
    assert_eq!(row(&l, 1)["group"], json!("Stepper"));
}

/// The window's own settings (density, 3D background, reduce motion, big
/// progress, probe corner) are kept by the daemon: `config_set` returns
/// them, `config_get` reads them back, and unknown values are refused.
#[tokio::test]
async fn window_settings_round_trip_through_config_set() {
    home_dir();
    let svc = Service::new(Controller::spawn());
    let get = |svc: &Service| {
        let svc = svc.clone();
        async move { svc.call("config_get", json!({}), Origin::Ui).await.unwrap() }
    };
    let c = get(&svc).await;
    assert_eq!(c["ui_density"], json!("comfortable"));
    assert_eq!(c["vis_background"], json!("follow"));
    assert_eq!(c["reduce_motion"], Value::Null, "unset until the person picks");
    assert_eq!(c["big_progress"], json!(false));
    assert_eq!(c["probe"]["corner"], json!("front_left"));
    for (patch, path, want) in [
        (json!({ "ui_density": "shop_floor" }), "/ui_density", json!("shop_floor")),
        (json!({ "vis_background": "light" }), "/vis_background", json!("light")),
        (json!({ "vis_background": "dark" }), "/vis_background", json!("dark")),
        (json!({ "reduce_motion": true }), "/reduce_motion", json!(true)),
        (json!({ "reduce_motion": false }), "/reduce_motion", json!(false)),
        (json!({ "big_progress": true }), "/big_progress", json!(true)),
        (json!({ "probe": { "corner": "back_right" } }), "/probe/corner", json!("back_right")),
    ] {
        let r = svc.call("config_set", json!({ "patch": patch }), Origin::Ui).await.unwrap();
        assert_eq!(r.pointer(path), Some(&want), "config_set {patch} answers with it");
        assert_eq!(get(&svc).await.pointer(path), Some(&want), "config_get {patch} keeps it");
    }
    // A corner patch leaves the other probe settings alone.
    assert_eq!(get(&svc).await["probe"]["z_thickness"], json!(15.0));
    // Only real corners are taken; the setting stays as it was.
    assert!(svc.call("config_set", json!({ "patch": { "probe": { "corner": "middle" } } }), Origin::Ui).await.is_err());
    assert_eq!(get(&svc).await["probe"]["corner"], json!("back_right"));
}

#[tokio::test]
async fn preferences_export_import_reset_and_backup_schedule() {
    let (sim, svc) = sim_service(None, false).await;
    // Preferences file round trip; machine safety rules are kept.
    svc.call("config_set", json!({ "patch": { "units": "inch", "dro_decimals": 2 } }), Origin::Ui).await.unwrap();
    call(&svc, "policy_set", json!({ "policy": { "agent_confirm_motion": false, "require_homing": false, "block_out_of_bounds": true, "agent_max_jog_mm": 50.0, "approval_timeout_s": 60 } })).await;
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("prefs.toml").to_string_lossy().to_string();
    call(&svc, "config_export", json!({ "path": p })).await;
    let c = svc.call("config_reset", json!({}), Origin::Ui).await.unwrap();
    assert_eq!((c["units"].clone(), c["dro_decimals"].clone()), (json!("mm"), json!(3)));
    assert_eq!(call(&svc, "policy_get", json!({})).await["policy"]["agent_max_jog_mm"], json!(50.0), "safety rules survive a reset");
    let c = svc.call("config_import", json!({ "path": p }), Origin::Ui).await.unwrap();
    assert_eq!((c["units"].clone(), c["dro_decimals"].clone()), (json!("inch"), json!(2)));
    // Agents cannot change preferences files.
    assert!(svc.call("config_reset", json!({}), Origin::Agent).await.is_err());

    // Backups: every connect makes one; daily makes none twice in a day.
    let key = xsender_core::config::machine_file(&format!("tcp://{}", sim.address()));
    let mine = |l: &Value| l.as_array().unwrap().iter().filter(|f| f.as_str().unwrap().contains(&key)).count();
    svc.call("config_set", json!({ "patch": { "settings_backup": "every_connect" } }), Origin::Ui).await.unwrap();
    call(&svc, "disconnect", json!({})).await;
    let r = call(&svc, "connect", json!({ "tcp": sim.address() })).await;
    let f = r["backup"].as_str().unwrap_or_else(|| panic!("no backup: {r}")).to_string();
    assert!(std::fs::read_to_string(&f).unwrap().contains("$130="));
    assert_eq!(mine(&call(&svc, "backups_list", json!({})).await), 1);
    svc.call("config_set", json!({ "patch": { "settings_backup": "daily" } }), Origin::Ui).await.unwrap();
    call(&svc, "disconnect", json!({})).await;
    let r = call(&svc, "connect", json!({ "tcp": sim.address() })).await;
    assert!(r["backup"].is_null(), "{r}");
    assert_eq!(mine(&call(&svc, "backups_list", json!({})).await), 1);
    svc.call("config_set", json!({ "patch": { "settings_backup": "off" } }), Origin::Ui).await.unwrap();
}

#[tokio::test]
async fn calibration_saves_steps_and_measures_squareness() {
    let (_sim, svc) = sim_service(None, false).await;
    call(&svc, "settings_set", json!({ "key": 100, "value": "250" })).await;
    let r = call(&svc, "calibrate_steps", json!({ "axis": "x", "commanded_mm": 100, "measured_mm": 99.5, "apply": true })).await;
    assert_eq!(r["new"], json!(251.256));
    assert!((svc.controller().state().setting_f64(100).unwrap() - 251.256).abs() < 0.001);

    // A 100 × 100 square with diagonals 141.6 and 141.2: about 0.23° skew.
    let q = call(&svc, "squaring_calc", json!({ "diagonal_a": 141.6, "diagonal_b": 141.2, "width": 100, "height": 100 })).await;
    let skew = q["skew_degrees"].as_f64().unwrap();
    assert!((skew - 0.162).abs() < 0.01, "{q}");
    assert_eq!(q["square"], json!(true));
    let q = call(&svc, "squaring_calc", json!({ "diagonal_a": 142.4, "diagonal_b": 140.4, "width": 100, "height": 100 })).await;
    assert_eq!(q["square"], json!(false));
}
