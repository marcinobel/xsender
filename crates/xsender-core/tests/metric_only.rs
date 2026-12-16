//! Hazard H34: xsender works in millimetres only (owner decision 2026-12-13).
//! Nothing in inches is loaded or sent, and a machine that works in inches by
//! itself is not moved.
mod common;
#[path = "common/fake_grbl11.rs"]
#[allow(dead_code)]
mod fake_grbl11;
use common::*;
use fake_grbl11::Board;
use serde_json::{json, Value};
use xsender_core::{Controller, Origin, Service};

static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
const JOB: &str = "G90\nG0 X1\n";

async fn op(svc: &Service, op: &str, a: Value) -> Result<Value, String> {
    svc.call(op, a, Origin::Cli).await.map_err(|e| format!("{e:#}"))
}

async fn connected(set: impl FnOnce(&mut fake_grbl11::Inner)) -> (Board, Service) {
    home_dir();
    let (b, svc) = (Board::start().await, Service::new(Controller::spawn()));
    set(&mut b.i.lock().unwrap());
    call(&svc, "connect", json!({ "tcp": b.address })).await;
    (b, svc)
}

#[tokio::test]
async fn a_program_in_inches_is_not_loaded() {
    let _turn = TURN.lock().await;
    let (_b, svc) = connected(|_| {}).await;
    call(&svc, "file_load_text", json!({ "name": "mm.nc", "gcode": JOB })).await;
    for code in ["G90\nG20\nG0 X1\n", "G90\nN2g20\nG0 X1\n", "G90\nG 20 G0 X1\n", "G90\nG020 X1\n", "G90\nG21 X1 G20\n"] {
        let r = op(&svc, "file_load_text", json!({ "name": "inch.nc", "gcode": code })).await;
        assert!(r.as_ref().is_err_and(|e| e.contains("inches") && e.contains("line 2")), "{code:?}: {r:?}");
    }
    assert_eq!(svc.loaded_file().unwrap().name, "mm.nc", "the program from before stays");
    call(&svc, "file_load_text", json!({ "name": "comment.nc", "gcode": "(was G20)\nG2 X0 Y0 I1 ; G20\n" })).await;
}

#[tokio::test]
async fn a_command_for_inches_is_not_sent() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected(|_| {}).await;
    b.clear();
    for line in ["G20", "g 20 g0 x1", "$J=G20 G91 X1 F100", "$N0=G20", "$13=1", "$ 13 = 1", "$013=1", "$13.0=1"] {
        let r = op(&svc, "console_send", json!({ "line": line })).await;
        assert!(r.as_ref().is_err_and(|e| e.contains("millimetres only")), "{line}: {r:?}");
    }
    let r = op(&svc, "settings_set", json!({ "key": 13, "value": "1" })).await;
    assert!(r.as_ref().is_err_and(|e| e.contains("millimetres only")), "{r:?}");
    call(&svc, "macro_save", json!({ "name": "inch", "gcode": "G20\nG0 X1" })).await;
    let r = op(&svc, "macro_run", json!({ "name": "inch" })).await;
    assert!(r.as_ref().is_err_and(|e| e.contains("millimetres only")), "{r:?}");
    for line in ["G21", "$13=0"] {
        op(&svc, "console_send", json!({ "line": line })).await.unwrap();
    }
    assert_eq!(b.ran(), ["G21", "$13=0"]);
}

/// Another program, or a start line in the board (`$N0`), left it in G20.
#[tokio::test]
async fn a_board_in_inch_mode_is_not_moved() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected(|_| {}).await;
    call(&svc, "home", json!({})).await;
    call(&svc, "file_load_text", json!({ "name": "mm.nc", "gcode": JOB })).await;
    b.i.lock().unwrap().inch = true;
    b.clear();
    for (name, a) in [("goto", json!({ "z": -1 })), ("set_position", json!({ "x": 5 })), ("job_run", json!({ "force": true }))] {
        let r = op(&svc, name, a).await;
        assert!(r.as_ref().is_err_and(|e| e.contains("send G21")), "{name}: {r:?}");
    }
    assert!(b.ran().is_empty(), "{:?}", b.ran());
    op(&svc, "console_send", json!({ "line": "G21" })).await.unwrap();
    op(&svc, "goto", json!({ "z": -1 })).await.unwrap();
}

/// Its positions would read 25.4 times too small.
#[tokio::test]
async fn a_machine_that_reports_in_inches_is_not_moved_but_can_be_stopped() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected(|i| i.reports_inches = true).await;
    b.clear();
    for (name, a) in [("home", json!({})), ("jog", json!({ "x": 1 })), ("goto", json!({ "z": -1 })), ("console_send", json!({ "line": "G0 X1" }))] {
        let r = op(&svc, name, a).await;
        assert!(r.as_ref().is_err_and(|e| e.contains("$13=0")), "{name}: {r:?}");
    }
    assert!(b.ran().is_empty(), "{:?}", b.ran());
    op(&svc, "feed_hold", json!({})).await.unwrap();
    b.until("the hold", |i| i.rx.contains(&"!".to_string())).await;
    op(&svc, "soft_reset", json!({})).await.unwrap();
    op(&svc, "settings_set", json!({ "key": 13, "value": "0" })).await.unwrap();
    op(&svc, "home", json!({})).await.unwrap();
}

/// The last one takes its length from a parameter (grblHAL).
const BY_HAND: [&str; 4] = ["G53 G0 Z-5", "$J=G91 X1 F100", "F600", "G0 X#5221"];

#[tokio::test]
async fn code_without_its_own_units_is_not_sent_to_a_board_in_inch_mode() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected(|i| i.inch = true).await;
    b.clear();
    for line in BY_HAND {
        let r = op(&svc, "console_send", json!({ "line": line })).await;
        assert!(r.as_ref().is_err_and(|e| e.contains("send G21")), "{line}: {r:?}");
    }
    call(&svc, "macro_save", json!({ "name": "lift", "gcode": "M5\nG53 G0 Z-5" })).await;
    let r = op(&svc, "macro_run", json!({ "name": "lift" })).await;
    assert!(r.as_ref().is_err_and(|e| e.contains("send G21")), "{r:?}");
    assert_eq!(b.ran(), ["M5"], "a line without a length goes out");

    op(&svc, "console_send", json!({ "line": "$J=G21 G91 X1 F100" })).await.unwrap();
    svc.controller().wait_for(std::time::Duration::from_secs(5), |s| s.is_idle()).await.unwrap();
    call(&svc, "macro_save", json!({ "name": "mm", "gcode": "G21 G90\nG53 G0 Z-5" })).await;
    op(&svc, "macro_run", json!({ "name": "mm" })).await.unwrap();
    for line in BY_HAND {
        op(&svc, "console_send", json!({ "line": line })).await.unwrap();
    }
}

/// A stop restarts the board, and its start line (`$N0`) can say G20.
#[tokio::test]
async fn the_code_at_stop_moves_nothing_in_inches_but_still_stops_the_spindle() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected(|i| i.starts_in_inches = true).await;
    call(&svc, "config_set", json!({ "patch": { "automations": { "on_stop": "G53 G0 Z-5\nM5" } } })).await;
    call(&svc, "home", json!({})).await;
    call(&svc, "file_load_text", json!({ "name": "mm.nc", "gcode": "G90\nG4 P20\nG0 X1\n" })).await;
    call(&svc, "job_run", json!({ "force": true })).await;
    b.until("the job", |i| i.ran.contains(&"G4 P20".to_string())).await;
    b.clear();
    op(&svc, "job_stop", json!({})).await.unwrap();
    b.until("the spindle stop", |i| i.ran.contains(&"M5".to_string())).await;
    let ran = b.ran();
    call(&svc, "config_set", json!({ "patch": { "automations": { "on_stop": "" } } })).await;
    assert!(!ran.iter().any(|l| l.starts_with("G53")), "{ran:?}");
}

/// They use or save positions from the reports.
#[tokio::test]
async fn positions_in_inches_are_not_used() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected(|i| i.reports_inches = true).await;
    b.clear();
    for (name, a) in [("park_set", json!({})), ("set_position", json!({ "x": 5 })), ("laser_mode", json!({ "enabled": false }))] {
        let r = op(&svc, name, a).await;
        assert!(r.as_ref().is_err_and(|e| e.contains("$13=0")), "{name}: {r:?}");
    }
    assert!(b.ran().is_empty(), "{:?}", b.ran());
}

/// The place of the machine is wrong too, but only a program from there needs it.
#[tokio::test]
async fn surfacing_does_not_start_at_a_position_in_inches() {
    let _turn = TURN.lock().await;
    let (_b, svc) = connected(|i| i.reports_inches = true).await;
    call(&svc, "file_load_text", json!({ "name": "mm.nc", "gcode": JOB })).await;
    let size = json!({ "width": 20, "length": 20, "depth": 0.5, "bit_diameter": 6, "feed": 800, "rpm": 8000 });
    let mut from_here = size.clone();
    from_here["from_current"] = json!(true);
    let r = op(&svc, "surfacing_generate", from_here.clone()).await;
    assert!(r.as_ref().is_err_and(|e| e.contains("$13=0")), "{r:?}");
    assert_eq!(svc.loaded_file().unwrap().name, "mm.nc", "the program from before stays");
    op(&svc, "surfacing_generate", size).await.unwrap();
    op(&svc, "console_send", json!({ "line": "$13=0" })).await.unwrap();
    op(&svc, "surfacing_generate", from_here).await.unwrap();
}

/// The zero point was read in inches at the link; the board tells it again only
/// in every tenth report, so old numbers must not count as mm until then.
#[tokio::test]
async fn positions_are_right_at_once_after_the_switch_to_mm() {
    let _turn = TURN.lock().await;
    let file = home_dir().join("mm-settings.txt");
    std::fs::write(&file, "$13=0\n").unwrap();
    for (name, a) in [
        ("console_send", json!({ "line": "$13=0" })),
        ("settings_set", json!({ "key": 13, "value": "0" })),
        ("settings_set_many", json!({ "values": { "13": "0" } })),
        ("settings_import", json!({ "path": file })),
    ] {
        let (b, svc) = connected(|i| { i.reports_inches = true; i.homing_on = false; i.g54 = [-5.0, -6.0, -50.0]; }).await;
        op(&svc, name, a).await.unwrap();
        b.clear();
        op(&svc, "goto", json!({ "z": -1, "relative": true })).await.unwrap();
        assert!(b.ran().contains(&"G90 G0 Z29".to_string()), "{name}: the machine stands at work Z 30: {:?}", b.ran());
        assert_eq!(svc.controller().state().status.wpos, [-5.0, -4.0, 30.0], "{name}");
    }
}

#[tokio::test]
async fn without_the_new_zero_point_positions_are_not_used() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected(|i| { i.reports_inches = true; i.g54 = [-5.0, -6.0, -50.0]; }).await;
    b.i.lock().unwrap().hides_offsets = true;
    op(&svc, "console_send", json!({ "line": "$13=0" })).await.unwrap();
    b.clear();
    for (name, a) in [("goto", json!({ "z": -1, "relative": true })), ("park_set", json!({})), ("set_position", json!({ "x": 5 }))] {
        let r = op(&svc, name, a).await;
        assert!(r.as_ref().is_err_and(|e| e.contains("not known in mm yet")), "{name}: {r:?}");
    }
    assert!(b.ran().is_empty(), "{:?}", b.ran());
    b.i.lock().unwrap().hides_offsets = false;
    op(&svc, "offsets", json!({})).await.unwrap();
    op(&svc, "park_set", json!({})).await.unwrap();
}

/// A stop just after `$13=0` drops the question for the zero point.
#[tokio::test]
async fn a_reset_before_the_new_zero_point_came_does_not_block_motion() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected(|i| { i.reports_inches = true; i.homing_on = false; i.g54 = [-5.0, -6.0, -50.0]; }).await;
    b.i.lock().unwrap().late_offsets = true;
    op(&svc, "console_send", json!({ "line": "$13=0" })).await.unwrap();
    op(&svc, "soft_reset", json!({})).await.unwrap();
    b.clear();
    op(&svc, "goto", json!({ "z": -1, "relative": true })).await.unwrap();
    assert!(b.ran().contains(&"G90 G0 Z29".to_string()), "{:?}", b.ran());
}

#[tokio::test]
async fn a_typed_setting_counts_at_once() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected(|i| i.reports_inches = true).await;
    op(&svc, "console_send", json!({ "line": "$13=0" })).await.unwrap();
    op(&svc, "home", json!({})).await.unwrap();
    // The factory settings of this board report in inches.
    b.i.lock().unwrap().reports_inches = true;
    op(&svc, "console_send", json!({ "line": "$RST=$" })).await.unwrap();
    let r = op(&svc, "home", json!({})).await;
    assert!(r.as_ref().is_err_and(|e| e.contains("$13=0")), "{r:?}");
}

#[tokio::test]
async fn without_an_answer_about_the_units_nothing_is_sent() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected(|_| {}).await;
    call(&svc, "home", json!({})).await;
    call(&svc, "file_load_text", json!({ "name": "mm.nc", "gcode": JOB })).await;
    b.i.lock().unwrap().hides_modes = true;
    b.clear();
    for (name, a) in [("set_position", json!({ "x": 5 })), ("job_run", json!({ "force": true })), ("laser_mode", json!({ "enabled": false })), ("console_send", json!({ "line": "G0 X1" }))] {
        let r = op(&svc, name, a).await;
        assert!(r.as_ref().is_err_and(|e| e.contains("mm or inches")), "{name}: {r:?}");
    }
    assert!(b.ran().is_empty(), "{:?}", b.ran());
}

#[tokio::test]
async fn a_settings_file_from_before_still_loads() {
    let _turn = TURN.lock().await;
    let dir = home_dir();
    let (_b, svc) = connected(|_| {}).await;
    call(&svc, "config_set", json!({ "patch": { "safe_height": 7.5 } })).await;
    let file = dir.join("config.toml");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, format!("units = \"inch\"\n{text}")).unwrap();
    let again = Service::new(Controller::spawn());
    assert_eq!(call(&again, "config_get", json!({})).await["safe_height"], json!(7.5));
    std::fs::write(&file, text).unwrap();
}

/// Review of hazard H66: the probe takes the board's G92 shift off the work
/// offset it sets. A G92 kept from an older `$#` may be out of date (the
/// board's own controller changes it), so an answer without one stops the
/// probe before it moves.
#[tokio::test]
async fn a_probe_needs_the_g92_shift_of_the_newest_answer() {
    let _turn = TURN.lock().await;
    let (b, svc) = connected(|i| { i.homing_on = false; i.touches = true; }).await;
    op(&svc, "offsets", json!({})).await.unwrap();
    b.i.lock().unwrap().hides_offsets = true;
    b.clear();
    let r = op(&svc, "probe", json!({ "kind": "z" })).await;
    assert!(r.as_ref().is_err_and(|e| e.contains("G92")), "{r:?}");
    assert!(!b.ran().iter().any(|l| l.contains("G38")), "no probe move: {:?}", b.ran());
}
