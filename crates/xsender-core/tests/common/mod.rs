//! Shared helpers for core integration tests.
#![allow(dead_code)]

pub mod fake_grbl;
pub mod fake_grbl11;
pub mod fake_late_grbl;
pub mod fake_ttc450;

use serde_json::{json, Value};
use std::time::Duration;
use xsender_core::sim::Sim;
use xsender_core::{Controller, Origin, Service};

/// Each test binary gets its own xsender home (set once, before any service reads it).
pub fn home_dir() -> std::path::PathBuf {
    use std::sync::OnceLock;
    static H: OnceLock<tempfile::TempDir> = OnceLock::new();
    let d = H.get_or_init(|| tempfile::tempdir().unwrap());
    // SAFETY: set once before services read it; afterwards only read.
    unsafe { std::env::set_var("XSENDER_HOME", d.path()) };
    d.path().to_path_buf()
}

pub async fn call(svc: &Service, op: &str, a: Value) -> Value {
    match svc.call(op, a, Origin::Cli).await {
        Ok(v) => v,
        Err(e) => {
            let log = svc.call("console_log", json!({ "limit": 40 }), Origin::Cli).await.unwrap_or_default();
            let lines: Vec<String> = log.as_array().cloned().unwrap_or_default().iter().map(|l| format!("{} {}", l["dir"].as_str().unwrap_or(""), l["text"].as_str().unwrap_or(""))).collect();
            panic!("{op}: {e:#}\n--- console ---\n{}\n--- state: {} {:?}", lines.join("\n"), svc.controller().state().status.state, svc.controller().state().status.mpos)
        }
    }
}

/// Simulator + connected service, configured like a small router and homed.
pub async fn sim_service(probe: Option<&str>, homed: bool) -> (Sim, Service) {
    sim_service_axes(probe, homed, 3).await
}

/// Like [`sim_service`], with a 3- or 4-axis (XYZA) simulator.
#[allow(dead_code)]
pub async fn sim_service_axes(probe: Option<&str>, homed: bool, axes: u8) -> (Sim, Service) {
    home_dir();
    let sim = Sim::start_axes(1.0, probe, axes).unwrap();
    let svc = Service::new(Controller::spawn());
    call(&svc, "connect", json!({ "tcp": sim.address() })).await;
    for (k, v) in [(22, "1"), (20, "1"), (130, "300"), (131, "300"), (132, "100"), (110, "3000"), (111, "3000"), (112, "1500")] {
        call(&svc, "settings_set", json!({ "key": k, "value": v })).await;
    }
    if homed {
        call(&svc, "home", json!({})).await;
    }
    (sim, svc)
}

pub async fn wait_state(svc: &Service, secs: u64, what: &str) -> xsender_core::MachineState {
    let w = what.to_string();
    svc.controller().wait_for(Duration::from_secs(secs), move |s| s.status.state == w).await.unwrap_or_else(|_| panic!("state never became {what}: {:?}", svc.controller().state().status))
}
