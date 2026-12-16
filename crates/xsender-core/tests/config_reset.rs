//! "Reset preferences" (`config_reset`, plan A3, owner decision 2026-12-16):
//! it keeps the machine setup and resets only the look, notifications and
//! keyboard, after saving the old preferences next to the settings file.
//! No machine and no simulator: the operation works on the settings alone.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use xsender_core::config::Config;
use xsender_core::{Controller, Origin, Service};

/// Tests in this file share one `XSENDER_HOME` (one process): one at a time.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn home_dir() -> PathBuf {
    use std::sync::OnceLock;
    static H: OnceLock<tempfile::TempDir> = OnceLock::new();
    let d = H.get_or_init(|| tempfile::tempdir().unwrap());
    // SAFETY: set before any service reads it; every test sets the same value.
    unsafe { std::env::set_var("XSENDER_HOME", d.path()) };
    d.path().to_path_buf()
}

/// A settings file as a person may have it: machine setup and window
/// preferences, all away from the defaults.
const SETUP: &str = r#"
safe_height = 12.5
park = [10.0, 20.0, -3.0]
machine_profile = "ttc450_ultra"
spindle_range = [1000.0, 18000.0]
laser_range = [0.0, 255.0]
last_target = { kind = "tcp", address = "10.0.0.9:23" }
dro_decimals = 1
ui_light = true
ui_density = "shop_floor"
ui_scale = 1.5
vis_background = "light"
toast_mode = "off"
sounds_on = false
sounds_off = ["alarm"]
shortcuts_enabled = false
shortcuts_disabled = ["home"]
# Neither listed in KEPT nor in RESET: the every-key check covers them.
jog_hold_ms = 600
announce_step = 25

[[mdi]]
name = "Spindle warm-up"
command = "M3 S8000"

[probe]
z_thickness = 19.6
plate = "z_only"

[toolchange]
strategy = "fixed_sensor"
sensor_position = [-5.0, -280.0, -10.0]

[rotary]
enabled = true
resolution = 44.444
probe_z_offset = 25.0

[machines."tcp 10.0.0.9:23"]
agent_max_jog_mm = 20.0

[shortcuts]
home = "Ctrl+H"
"#;

/// A service started on `file` as the settings file, with nothing connected.
fn service_on(file: &str) -> (Service, PathBuf) {
    let home = home_dir();
    // Only this test's own temporary folder is emptied.
    for e in std::fs::read_dir(&home).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() { std::fs::remove_dir_all(p).unwrap() } else { std::fs::remove_file(p).unwrap() }
    }
    std::fs::write(home.join("config.toml"), file).unwrap();
    (Service::new(Controller::spawn()), home)
}

/// Saved copies of the preferences that a reset left in `home`.
fn exports(home: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(home)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("config-before-reset-"))
        .collect();
    v.sort();
    v
}

/// Machine setup fields of a config, as the daemon reports them.
const KEPT: [&str; 11] = ["probe", "toolchange", "rotary", "machine_profile", "park", "safe_height", "spindle_range", "laser_range", "mdi", "machines", "last_target"];
/// Look, notification and keyboard fields.
const RESET: [&str; 11] = ["dro_decimals", "ui_light", "ui_density", "ui_scale", "vis_background", "toast_mode", "sounds_on", "sounds_off", "shortcuts", "shortcuts_enabled", "shortcuts_disabled"];

/// Every field `Config::with_preferences_reset` sets back to its default:
/// the window's look, notifications and keyboard.
const RESET_ALL: [&str; 27] = [
    "ui_light", "ui_scale", "ui_layout", "ui_density", "reduce_motion", "announce_step", "ask_on_exit", "keep_awake", "big_progress", "theme", "dro_decimals",
    "show_spindle", "show_coolant", "spindle_slider", "macro_bar", "vis_light_theme", "vis_background", "vis_hide_done", "vis_tool_colours", "vis_light_level",
    "toast_mode", "toast_seconds", "sounds_on", "sounds_off", "shortcuts", "shortcuts_enabled", "shortcuts_disabled",
];

#[tokio::test]
async fn config_reset_keeps_machine_setup() {
    let _turn = TURN.lock().await;
    let (svc, _home) = service_on(SETUP);
    let before = svc.call("config_get", json!({}), Origin::Ui).await.unwrap();
    assert_eq!(before["probe"]["z_thickness"], json!(19.6), "the test file was read");
    let after = svc.call("config_reset", json!({}), Origin::Ui).await.unwrap();
    let defaults = serde_json::to_value(Config::default()).unwrap();
    for k in KEPT {
        assert_eq!(after[k], before[k], "`{k}` is machine setup and stays");
        assert_ne!(after[k], defaults[k], "`{k}` in the test file differs from the default");
    }
    for k in RESET {
        assert_eq!(after[k], defaults[k], "`{k}` goes back to its default");
    }
    // Review R2-m5: every key, not a hand-picked few. Each field the reset
    // names is at its default; every other one is as it was.
    let (before_keys, after_keys) = (before.as_object().unwrap(), after.as_object().unwrap());
    assert_eq!(after_keys.keys().collect::<Vec<_>>(), before_keys.keys().collect::<Vec<_>>(), "the same keys before and after");
    for (k, v) in after_keys {
        if RESET_ALL.contains(&k.as_str()) {
            assert_eq!(v, &defaults[k], "`{k}` is a preference and goes back to its default");
        } else {
            assert_eq!(v, &before[k], "`{k}` is not a preference and stays");
        }
    }
    // The answer is what the daemon keeps, and what the next start reads.
    assert_eq!(svc.call("config_get", json!({}), Origin::Ui).await.unwrap(), after);
    assert_eq!(serde_json::to_value(Config::load()).unwrap(), after, "saved to the settings file");
}

#[tokio::test]
async fn config_reset_saves_an_export_first() {
    let _turn = TURN.lock().await;
    let (svc, home) = service_on(SETUP);
    let before: Config = serde_json::from_value(svc.call("config_get", json!({}), Origin::Ui).await.unwrap()).unwrap();
    assert!(exports(&home).is_empty());
    svc.call("config_reset", json!({}), Origin::Ui).await.unwrap();
    let saved = exports(&home);
    assert_eq!(saved.len(), 1, "one copy next to the settings file: {saved:?}");
    let back: Config = toml::from_str(&std::fs::read_to_string(&saved[0]).unwrap()).unwrap();
    assert_eq!(back, before, "the copy holds the preferences from before the reset");
    // config_import takes it back: look and keyboard as they were.
    let c = svc.call("config_import", json!({ "path": saved[0] }), Origin::Ui).await.unwrap();
    assert_eq!((c["dro_decimals"].clone(), c["ui_density"].clone()), (json!(1), json!("shop_floor")));
}

#[tokio::test]
async fn config_reset_is_the_same_from_the_window_and_the_command_line() {
    let _turn = TURN.lock().await;
    let (svc, _) = service_on(SETUP);
    let from_window = svc.call("config_reset", json!({}), Origin::Ui).await.unwrap();
    let (svc, _) = service_on(SETUP);
    let from_cli = svc.call("config_reset", json!({}), Origin::Cli).await.unwrap();
    assert_eq!(from_cli, from_window);
}

#[tokio::test]
async fn agents_cannot_reset_preferences() {
    let _turn = TURN.lock().await;
    let (svc, home) = service_on(SETUP);
    let before = svc.call("config_get", json!({}), Origin::Ui).await.unwrap();
    let e = svc.call("config_reset", json!({}), Origin::Agent).await.unwrap_err();
    assert!(format!("{e:#}").contains("config_reset"), "{e:#}");
    assert_eq!(svc.call("config_get", json!({}), Origin::Ui).await.unwrap(), before, "nothing changed");
    assert!(exports(&home).is_empty(), "nothing saved");
    // The MCP server offers only what agents may call.
    let ops = xsender_core::service::catalog();
    let spec = ops.iter().find(|o| o.name == "config_reset").unwrap();
    assert!(!spec.agent_allowed);
}

#[tokio::test]
async fn config_reset_help_says_what_stays_and_what_is_saved() {
    let ops = xsender_core::service::catalog();
    let s = ops.iter().find(|o| o.name == "config_reset").unwrap().summary;
    for w in ["look", "notifications", "keyboard", "machine setup", "probe", "config-before-reset-"] {
        assert!(s.contains(w), "`{w}` missing from: {s}");
    }
    // Lead's request (wave 4): "Make the help text say
    // "config-before-reset-<UTC date and time>.toml"" – the name holds the
    // date and the time, not only the date.
    assert!(s.contains("config-before-reset-<UTC date and time>.toml"), "{s}");
}

/// A settings file from before the newer fields (only a few keys, an old
/// look switch) still loads and resets.
#[tokio::test]
async fn an_old_settings_file_loads_and_resets() {
    let _turn = TURN.lock().await;
    let (svc, home) = service_on("theme = \"light\"\nvis_light_theme = true\n[probe]\nz_thickness = 12.0\n");
    let c = svc.call("config_reset", json!({}), Origin::Cli).await.unwrap();
    assert_eq!(c["probe"]["z_thickness"], json!(12.0), "kept");
    assert_eq!((c["theme"].clone(), c["vis_light_theme"].clone()), (json!("dark"), json!(false)), "old look switches reset");
    let saved = exports(&home);
    let old: Value = serde_json::to_value(toml::from_str::<Config>(&std::fs::read_to_string(&saved[0]).unwrap()).unwrap()).unwrap();
    assert_eq!(old["theme"], json!("light"));
}

/// Two resets in one second: each saves its own copy, and the first copy
/// still holds the preferences from before both (review R1-M6, R4-m5).
#[tokio::test]
async fn two_resets_in_a_row_keep_both_copies() {
    let _turn = TURN.lock().await;
    let (svc, home) = service_on(SETUP);
    let before: Config = serde_json::from_value(svc.call("config_get", json!({}), Origin::Ui).await.unwrap()).unwrap();
    svc.call("config_reset", json!({}), Origin::Ui).await.unwrap();
    svc.call("config_reset", json!({}), Origin::Ui).await.unwrap();
    let saved = exports(&home);
    assert_eq!(saved.len(), 2, "one copy per reset: {saved:?}");
    let copies: Vec<Config> = saved.iter().map(|p| toml::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()).collect();
    assert!(copies.contains(&before), "the copy from before the first reset is kept: {saved:?}");
}

/// The xsender folder is gone (a new computer, a cleaned home): the reset
/// makes it and saves the copy there first (review R4-m5).
#[tokio::test]
async fn config_reset_creates_the_folder_first() {
    let _turn = TURN.lock().await;
    let (svc, home) = service_on(SETUP);
    svc.call("config_get", json!({}), Origin::Ui).await.unwrap();
    std::fs::remove_dir_all(&home).unwrap();
    let r = svc.call("config_reset", json!({}), Origin::Ui).await;
    // The next test needs the folder whatever happened here.
    std::fs::create_dir_all(&home).unwrap();
    let after = r.unwrap();
    assert_eq!(after["dro_decimals"], json!(3), "reset");
    assert_eq!(exports(&home).len(), 1, "the copy is in the new folder");
}

/// The settings file cannot be written: nothing is reset, neither in the
/// file nor in what the daemon keeps (review R4-m5).
#[tokio::test]
async fn a_failed_save_resets_nothing() {
    let _turn = TURN.lock().await;
    let (svc, home) = service_on(SETUP);
    let before = svc.call("config_get", json!({}), Origin::Ui).await.unwrap();
    // A folder where the settings file should be: writing it fails.
    std::fs::remove_file(home.join("config.toml")).unwrap();
    std::fs::create_dir(home.join("config.toml")).unwrap();
    let e = svc.call("config_reset", json!({}), Origin::Ui).await.unwrap_err();
    assert!(format!("{e:#}").contains("config.toml"), "{e:#}");
    assert_eq!(svc.call("config_get", json!({}), Origin::Ui).await.unwrap(), before, "the daemon keeps the preferences as they were");
}
