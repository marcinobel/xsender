//! Operation and safety-guard tests against the patched grblHAL simulator.

use serde_json::{json, Value};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use xsender_core::sim::Sim;
use xsender_core::state::JobState;
use xsender_core::{Controller, Origin, Service};

fn home_dir() {
    static H: OnceLock<tempfile::TempDir> = OnceLock::new();
    let d = H.get_or_init(|| tempfile::tempdir().unwrap());
    // SAFETY: set once before any service reads it; tests only read it afterwards.
    unsafe { std::env::set_var("XSENDER_HOME", d.path()) };
}

async fn setup(time: f64, probe: Option<&str>) -> (Sim, Service) {
    home_dir();
    let sim = Sim::start(time, probe).unwrap();
    let svc = Service::new(Controller::spawn());
    svc.call("connect", json!({ "tcp": sim.address() }), Origin::Cli).await.unwrap();
    // Machine like a small router: homing on, soft limits on, 300 x 300 x 100 travel.
    for (k, v) in [(22, "1"), (20, "1"), (130, "300"), (131, "300"), (132, "100"), (110, "3000"), (111, "3000"), (112, "1500")] {
        svc.call("settings_set", json!({ "key": k, "value": v }), Origin::Cli).await.unwrap();
    }
    svc.call("home", json!({}), Origin::Cli).await.unwrap();
    (sim, svc)
}

async fn call(svc: &Service, op: &str, a: Value) -> Value {
    match svc.call(op, a, Origin::Cli).await {
        Ok(v) => v,
        Err(e) => {
            let log = svc.call("console_log", json!({ "limit": 40 }), Origin::Cli).await.unwrap_or_default();
            let lines: Vec<String> = log.as_array().cloned().unwrap_or_default().iter().map(|l| format!("{} {}", l["dir"].as_str().unwrap_or(""), l["text"].as_str().unwrap_or(""))).collect();
            panic!("{op}: {e:#}\n--- console ---\n{}\n--- state: {} {:?}", lines.join("\n"), svc.controller().state().status.state, svc.controller().state().status.mpos)
        }
    }
}

fn st(svc: &Service) -> xsender_core::MachineState {
    svc.controller().state()
}

#[tokio::test]
async fn catalogue_is_complete() {
    home_dir();
    let svc = Service::new(Controller::spawn());
    for op in xsender_core::service::catalog() {
        let r = svc.call(op.name, json!("__probe"), Origin::Ui).await;
        if let Err(e) = r {
            let m = format!("{e:#}");
            assert!(!m.contains("not implemented") && !m.contains("unknown operation"), "{}: {m}", op.name);
        }
    }
}

#[tokio::test]
async fn preflight_blocks_out_of_bounds_and_reports_envelope() {
    let (_sim, svc) = setup(1.0, None).await;
    call(&svc, "goto", json!({ "x": -20, "y": -150, "z": -20, "machine": true })).await;
    call(&svc, "zero", json!({})).await;
    // 50 mm in +X from a zero 20 mm from the end of travel: leaves the machine.
    call(&svc, "file_load_text", json!({ "name": "wide", "gcode": "G21 G90\nM3 S10000\nG0 X0 Y0 Z5\nG1 Z-1 F300\nG1 X50\nG0 Z5\nM5\n" })).await;
    let r = call(&svc, "job_dry_run", json!({})).await;
    assert_eq!(r["ok"], json!(false));
    assert!(r["blocking"].to_string().contains("out_of_bounds_x"), "{r}");
    assert_eq!(r["envelope_work"]["max"][0], json!(50.0));
    assert!((r["envelope_machine"]["max"][0].as_f64().unwrap() - 30.0).abs() < 0.01, "{r}");
    let e = svc.call("job_run", json!({}), Origin::Cli).await.unwrap_err();
    assert!(format!("{e}").contains("blocked"), "{e}");
    assert_eq!(st(&svc).job.state, JobState::Loaded, "nothing ran");
    // Move zero so it fits; now it runs.
    call(&svc, "goto", json!({ "x": -150, "machine": true })).await;
    call(&svc, "zero", json!({ "axes": "X" })).await;
    let r = call(&svc, "job_dry_run", json!({})).await;
    assert_eq!(r["ok"], json!(true), "{r}");
    call(&svc, "job_run", json!({})).await;
    svc.controller().wait_for(Duration::from_secs(60), |s| s.job.state == JobState::Completed).await.unwrap();
}

#[tokio::test]
async fn dry_run_check_mode_finds_bad_lines() {
    let (_sim, svc) = setup(1.0, None).await;
    call(&svc, "goto", json!({ "x": -150, "y": -150, "z": -30, "machine": true })).await;
    call(&svc, "zero", json!({})).await;
    call(&svc, "file_load_text", json!({ "name": "bad", "gcode": "G21\nG1 X1 F100\nG2 X5\nG1 X0\n" })).await;
    let r = call(&svc, "job_dry_run", json!({ "check": true })).await;
    let errs = r["check_mode"]["errors"].as_array().unwrap();
    assert!(!errs.is_empty(), "{r}");
    assert!(errs[0].as_str().unwrap().contains("line 3"), "{r}");
    // No motion happened, and the machine is usable again.
    assert_eq!(st(&svc).status.mpos, [-150.0, -150.0, -30.0]);
    call(&svc, "console_send", json!({ "line": "G4 P0" })).await;
}

#[tokio::test]
async fn agent_motion_waits_for_approval() {
    let (_sim, svc) = setup(1.0, None).await;
    let svc2 = svc.clone();
    let agent = tokio::spawn(async move { svc2.call("jog", json!({ "x": -10 }), Origin::Agent).await });
    // The request shows up as pending; nothing moved yet.
    let deadline = Instant::now() + Duration::from_secs(5);
    let id = loop {
        let a = svc.approvals();
        if let Some(x) = a.first() {
            break x.id;
        }
        assert!(Instant::now() < deadline, "no approval request appeared");
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert_eq!(st(&svc).status.mpos[0], -1.0);
    // Agents cannot approve themselves.
    let e = svc.call("approve", json!({ "id": id }), Origin::Agent).await.unwrap_err();
    assert!(format!("{e}").contains("reserved"), "{e}");
    call(&svc, "approve", json!({ "id": id })).await;
    let r = agent.await.unwrap().unwrap();
    assert_eq!(r["moved"], json!(true));
    assert!((st(&svc).status.mpos[0] + 11.0).abs() < 1e-3);
    // Denied requests do not move.
    let svc3 = svc.clone();
    let agent = tokio::spawn(async move { svc3.call("jog", json!({ "x": -10 }), Origin::Agent).await });
    let id = loop {
        if let Some(x) = svc.approvals().first() { break x.id; }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    call(&svc, "deny", json!({ "id": id })).await;
    assert!(agent.await.unwrap().is_err());
    assert!((st(&svc).status.mpos[0] + 11.0).abs() < 1e-3);
    // Safety rules cannot be changed by an agent; a person can turn approval off.
    assert!(svc.call("policy_set", json!({ "policy": { "agent_confirm_motion": false } }), Origin::Agent).await.is_err());
    call(&svc, "policy_set", json!({ "policy": { "agent_confirm_motion": false, "require_homing": false, "block_out_of_bounds": true, "agent_max_jog_mm": 100.0, "approval_timeout_s": 300 } })).await;
    let r = svc.call("jog", json!({ "x": -10 }), Origin::Agent).await.unwrap();
    assert_eq!(r["moved"], json!(true));
    // Agents may not force a blocked run, nor jog further than allowed.
    assert!(svc.call("job_run", json!({ "force": true }), Origin::Agent).await.is_err());
    assert!(format!("{}", svc.call("jog", json!({ "x": -150 }), Origin::Agent).await.unwrap_err()).contains("longer"));
}

#[tokio::test]
async fn jog_is_clamped_to_travel() {
    let (_sim, svc) = setup(1.0, None).await;
    let r = call(&svc, "jog", json!({ "x": -1000, "feed": 3000 })).await;
    assert_eq!(r["clamped_to_limits"], json!(true));
    let x = st(&svc).status.mpos[0];
    assert!(x >= -300.0 && x <= -299.0, "{x}");
    assert_ne!(st(&svc).status.state, "Alarm");
    // Already at the edge: nothing to do.
    let r = call(&svc, "jog", json!({ "x": -5 })).await;
    assert_eq!(r["moved"], json!(false));
}

#[tokio::test]
async fn continuous_jog_stops_without_keepalive() {
    let (_sim, svc) = setup(1.0, None).await;
    call(&svc, "jog_continuous", json!({ "axis": "x", "direction": -1, "feed": 1000 })).await;
    svc.controller().wait_for(Duration::from_secs(2), |s| s.status.state == "Jog").await.unwrap();
    // No keepalive: the dead-man cancels within about half a second.
    let s = svc.controller().wait_for(Duration::from_secs(3), |s| s.status.state == "Idle").await.unwrap();
    assert!(s.status.mpos[0] > -30.0, "jog ran on: {:?}", s.status.mpos);
}

#[tokio::test]
async fn hold_and_reset_work_with_a_full_queue() {
    let (_sim, svc) = setup(1.0, None).await;
    call(&svc, "goto", json!({ "x": -150, "y": -150, "z": -50, "machine": true })).await;
    call(&svc, "zero", json!({})).await;
    // 600 short moves (0.2 s each): fills the controller planner and buffer,
    // and leaves most of the job waiting in xsender's queue.
    let mut g = String::from("G21 G91 F600\n");
    for i in 0..600 {
        g.push_str(if i % 2 == 0 { "G1 X2 Y0.01\n" } else { "G1 X-2 Y0.01\n" });
    }
    call(&svc, "file_load_text", json!({ "name": "busy", "gcode": g })).await;
    call(&svc, "policy_set", json!({ "policy": { "agent_confirm_motion": true, "require_homing": false, "block_out_of_bounds": false, "agent_max_jog_mm": 100.0, "approval_timeout_s": 300 } })).await;
    call(&svc, "job_run", json!({})).await;
    // Under a loaded test run the simulator can report "Run" late.
    if let Err(e) = svc.controller().wait_for(Duration::from_secs(30), |s| s.status.state == "Run").await {
        let log = svc.call("console_log", json!({ "limit": 400 }), Origin::Cli).await.unwrap_or_default();
        panic!("not running: {e} state={:?} job={:?} log={log}", st(&svc).status, st(&svc).job);
    }
    tokio::time::sleep(Duration::from_millis(3000)).await;
    let s = st(&svc);
    // Our queue holds most of the job and the controller planner is busy.
    assert!(s.job.sent < 400, "most lines still queued: sent {}", s.job.sent);
    assert!(s.status.buffer.map(|b| b.0 < 90).unwrap_or(false), "planner busy: {:?}", s.status.buffer);
    let t = Instant::now();
    // An agent can always hold; no approval needed.
    svc.call("job_pause", json!({}), Origin::Agent).await.unwrap();
    let write_ms = t.elapsed().as_millis();
    // xsender's guarantee: the hold byte goes out at once, ahead of every queued line.
    let log = svc.call("console_log", json!({ "limit": 60 }), Origin::Cli).await.unwrap();
    let log = log.as_array().unwrap();
    let pos = log.iter().rposition(|l| l["text"].as_str().unwrap_or("").starts_with("! (feed hold)")).expect("hold written");
    assert!(log[pos + 1..].iter().all(|l| l["dir"] == json!("in")), "no line was sent after the hold: {:?}", &log[pos..]);
    assert!(write_ms < 100, "hold written after {write_ms} ms");
    // The simulator reads its input slowly, so the machine-side hold takes longer
    // there than on real hardware (where real-time bytes are handled on arrival).
    if let Err(e) = svc.controller().wait_for(Duration::from_secs(10), |s| s.status.state == "Hold").await {
        panic!("no hold: {e} state={:?} job={:?}", st(&svc).status, st(&svc).job.state);
    }
    let hold_ms = t.elapsed().as_millis();
    let t = Instant::now();
    svc.call("job_stop", json!({}), Origin::Agent).await.unwrap();
    let s = svc.controller().wait_for(Duration::from_secs(5), |s| s.job.state == JobState::Stopped && s.status.state == "Idle").await.unwrap();
    let stop_ms = t.elapsed().as_millis();
    assert!(stop_ms < 10000, "stop took {stop_ms} ms");
    let p = s.status.mpos;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(p, st(&svc).status.mpos, "queued moves must not run after stop");
    eprintln!("hold byte written in {write_ms} ms, machine held after {hold_ms} ms, stopped after {stop_ms} ms");
}

#[tokio::test]
async fn probe_xyz_sets_zero_on_the_plate() {
    // Plate block: X -200..-100, Y -200..-100, top at Z -50 (machine).
    let (_sim, svc) = setup(1.0, Some("-200,-100,-200,-100,-50")).await;
    call(&svc, "goto", json!({ "x": -190, "y": -190, "z": -40, "machine": true })).await;
    let r = call(&svc, "probe", json!({ "kind": "xyz", "z_thickness": 10, "xy_thickness": 5, "bit_diameter": 6 })).await;
    let s = st(&svc);
    // Z0 is 10 mm below the plate top; X0/Y0 is 3 (radius) + 5 (wall) inside the plate edge.
    let g54 = s.offsets.get("G54").copied().unwrap();
    assert!((g54[2] - (-60.0)).abs() < 0.05, "{g54:?} {r}");
    assert!((g54[0] - (-200.0 + 3.0 + 5.0)).abs() < 0.05, "{g54:?} {r}");
    assert!((g54[1] - (-200.0 + 3.0 + 5.0)).abs() < 0.05, "{g54:?} {r}");
    // Probing refuses with the spindle on.
    call(&svc, "spindle", json!({ "state": "cw", "rpm": 1000 })).await;
    svc.controller().wait_for(Duration::from_secs(2), |s| s.status.accessories.spindle_cw).await.unwrap();
    let e = svc.call("probe", json!({ "kind": "z" }), Origin::Cli).await.unwrap_err();
    assert!(format!("{e}").contains("spindle"), "{e}");
    call(&svc, "spindle", json!({ "state": "off" })).await;
}

#[tokio::test]
async fn probe_fails_cleanly_without_contact() {
    let (_sim, svc) = setup(1.0, Some("-200,-100,-200,-100,-95")).await;
    let e = svc.call("probe", json!({ "kind": "z" }), Origin::Cli).await.unwrap_err();
    assert!(format!("{e:#}").to_lowercase().contains("probe") || format!("{e:#}").contains("ALARM"), "{e:#}");
}

#[tokio::test]
async fn start_from_line_restores_state() {
    let (_sim, svc) = setup(1.0, None).await;
    call(&svc, "goto", json!({ "x": -150, "y": -150, "z": -30, "machine": true })).await;
    call(&svc, "zero", json!({})).await;
    let g = "G21 G90\nM3 S8000\nG0 Z5\nG0 X10 Y10\nG1 Z-1 F300\nG1 X20\nG1 Y20\nG1 X10\nG0 Z5\nM5\nM30\n";
    call(&svc, "file_load_text", json!({ "name": "sfl", "gcode": g })).await;
    call(&svc, "job_run", json!({ "start_line": 7 })).await;
    let s = svc.controller().wait_for(Duration::from_secs(60), |s| s.job.state == JobState::Completed).await.unwrap();
    assert!(s.job.errors.is_empty(), "{:?}", s.job.errors);
    let log = call(&svc, "console_log", json!({ "limit": 400 })).await.to_string();
    assert!(log.contains("M3 S8000"), "spindle restored");
    assert!(log.contains("G0 X20 Y10"), "moved to the line's start point");
    assert!(!log.contains("G1 X20\""), "skipped earlier lines");
}

#[tokio::test]
async fn outline_traces_bounds() {
    let (_sim, svc) = setup(1.0, None).await;
    call(&svc, "goto", json!({ "x": -150, "y": -150, "z": -30, "machine": true })).await;
    call(&svc, "zero", json!({})).await;
    call(&svc, "file_load_text", json!({ "name": "o", "gcode": "G0 X0 Y0\nG1 X40 Y0 F500\nG1 X20 Y30\nG1 X0 Y0\n" })).await;
    let r = call(&svc, "job_outline", json!({ "style": "square" })).await;
    assert!(r["gcode"].to_string().contains("X40 Y30"), "{r}");
    let s = st(&svc);
    assert!((s.status.wpos[0]).abs() < 1e-3 && (s.status.wpos[1]).abs() < 1e-3, "ends at the first corner");
}

#[tokio::test]
async fn surfacing_macros_settings_roundtrip() {
    let (_sim, svc) = setup(1.0, None).await;
    let r = call(&svc, "surfacing_generate", json!({ "width": 60, "length": 40, "depth": 1, "bit_diameter": 20, "feed": 2000, "rpm": 12000 })).await;
    assert_eq!(r["loaded"], json!(true));
    call(&svc, "macro_save", json!({ "name": "lift", "gcode": "G91 G0 Z1\nG90\n%wait\n(at [posx])" })).await;
    let before = st(&svc).status.mpos[2];
    let r = call(&svc, "macro_run", json!({ "name": "lift" })).await;
    assert!((st(&svc).status.mpos[2] - before - 1.0).abs() < 1e-3, "{r}");
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("settings.txt");
    call(&svc, "settings_export", json!({ "path": p })).await;
    call(&svc, "settings_set", json!({ "key": 110, "value": "2500" })).await;
    let r = call(&svc, "settings_import", json!({ "path": p })).await;
    assert!(r["errors"].as_array().map(|e| e.len()).unwrap_or(0) < 5, "{r}");
    assert_eq!(st(&svc).setting_f64(110), Some(3000.0));
    let r = call(&svc, "calibrate_steps", json!({ "axis": "x", "commanded_mm": 100, "measured_mm": 99 })).await;
    assert!(r["new"].as_f64().unwrap() > r["current"].as_f64().unwrap());
}

#[tokio::test]
async fn overrides_change_status() {
    let (_sim, svc) = setup(1.0, None).await;
    call(&svc, "override", json!({ "target": "feed", "value": 130 })).await;
    svc.controller().wait_for(Duration::from_secs(3), |s| s.status.overrides.feed == 130).await.unwrap();
    call(&svc, "override", json!({ "target": "feed", "action": "minus10" })).await;
    svc.controller().wait_for(Duration::from_secs(3), |s| s.status.overrides.feed == 120).await.unwrap();
    call(&svc, "override", json!({ "target": "rapid", "action": "50" })).await;
    svc.controller().wait_for(Duration::from_secs(3), |s| s.status.overrides.rapid == 50).await.unwrap();
    call(&svc, "coolant", json!({ "flood": true })).await;
    svc.controller().wait_for(Duration::from_secs(3), |s| s.status.accessories.flood).await.unwrap();
    call(&svc, "coolant", json!({ "flood": false })).await;
    svc.controller().wait_for(Duration::from_secs(3), |s| !s.status.accessories.flood).await.unwrap();
}
