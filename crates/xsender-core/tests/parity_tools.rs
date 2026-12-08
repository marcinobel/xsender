//! Parity: tools (surfacing from the current position, run on the machine).

mod common;
use common::*;
use serde_json::json;
use std::time::Duration;
use xsender_core::state::JobState;

#[tokio::test]
async fn surfacing_from_the_current_position_runs_to_the_end() {
    let (_sim, svc) = sim_service(None, true).await;
    call(&svc, "goto", json!({ "x": -150, "y": -150, "z": -40, "machine": true })).await;
    call(&svc, "zero", json!({})).await;
    call(&svc, "jog", json!({ "x": 20, "y": 10, "feed": 3000 })).await;
    svc.controller().wait_for(Duration::from_secs(10), |s| s.is_idle() && (s.status.wpos[0] - 20.0).abs() < 0.01).await.unwrap();
    let p = json!({ "width": 30, "length": 20, "depth": 0.5, "stepdown": 0.5, "bit_diameter": 10, "stepover": 0.5,
        "feed": 3000, "rpm": 10000, "pattern": "spiral", "safe_z": 2, "spindle_dwell": 0, "flood": true,
        "from_current": true, "load": true });
    let r = call(&svc, "surfacing_generate", p).await;
    let b = &r["info"]["cut_bounds"];
    assert_eq!(b["min"][0], json!(25.0), "{r}");
    assert_eq!(b["min"][1], json!(15.0), "{r}");
    assert!(r["gcode"].as_str().unwrap().contains("M8"));
    call(&svc, "job_run", json!({})).await;
    let done = svc.controller().wait_for(Duration::from_secs(120), |s| s.job.state == JobState::Completed).await.unwrap();
    assert!(done.job.errors.is_empty(), "{:?}", done.job.errors);
    assert!(done.job.acked >= 15, "{}", done.job.acked);
}
