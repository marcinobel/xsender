//! Parity: macros (language, save/rename/move/delete, import/export, run)
//! and the console (send, saved commands, clear).

mod common;
use common::*;
use serde_json::json;
use std::time::Duration;
use xsender_core::Origin;

fn names(v: &serde_json::Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap().to_string()).collect()
}

#[tokio::test]
async fn macros_with_math_globals_conditions_and_waits_run_on_the_machine() {
    let (_sim, svc) = sim_service(None, true).await;
    call(&svc, "goto", json!({ "x": -150, "y": -150, "z": -50, "machine": true })).await;
    call(&svc, "zero", json!({})).await;
    let g = "%lift = 2 * 3\nG91 G0 Z[lift]\nG90\n%wait\n%if modal.units == \"G21\"\nG0 X[posx + 4]\n%else\nG0 X99\n%endif";
    call(&svc, "macro_save", json!({ "name": "lift and step", "gcode": g })).await;
    let r = call(&svc, "macro_run", json!({ "name": "lift and step" })).await;
    assert_eq!(r["sent"], json!(["G91 G0 Z6", "G90", "G0 X4"]));
    let s = svc.controller().wait_for(Duration::from_secs(10), |s| s.is_idle() && (s.status.wpos[0] - 4.0).abs() < 0.01).await.unwrap();
    assert!((s.status.wpos[2] - 6.0).abs() < 0.01);
    assert_eq!(call(&svc, "macro_globals", json!({})).await, json!({ "lift": 6.0 }));
    // A second macro reads the saved value.
    call(&svc, "macro_save", json!({ "name": "down", "gcode": "G0 Z[global.lift - 6]" })).await;
    assert_eq!(call(&svc, "macro_run", json!({ "name": "down" })).await["sent"], json!(["G0 Z0"]));
}

#[tokio::test]
async fn macros_are_checked_renamed_moved_exported_and_deleted() {
    let (_sim, svc) = sim_service(None, false).await;
    let e = svc.call("macro_save", json!({ "name": "bad", "gcode": "G0 X[1 +]" }), Origin::Cli).await.unwrap_err();
    assert!(format!("{e:#}").contains("mistake"), "{e:#}");
    for n in ["m-a", "m-b", "m-c"] {
        call(&svc, "macro_save", json!({ "name": n, "gcode": "G4 P0", "description": "test" })).await;
    }
    let mine = |v: &serde_json::Value| names(v).into_iter().filter(|n| n.starts_with("m-")).collect::<Vec<_>>();
    // Rename keeps the place.
    call(&svc, "macro_save", json!({ "name": "m-b2", "old_name": "m-b", "gcode": "G4 P0.1" })).await;
    assert_eq!(mine(&call(&svc, "macro_list", json!({})).await), ["m-a", "m-b2", "m-c"]);
    let all = names(&call(&svc, "macro_list", json!({})).await);
    let first = all.iter().position(|n| n == "m-a").unwrap();
    call(&svc, "macro_move", json!({ "name": "m-c", "index": first })).await;
    assert_eq!(mine(&call(&svc, "macro_list", json!({})).await), ["m-c", "m-a", "m-b2"]);

    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("macros.json").to_string_lossy().to_string();
    call(&svc, "macro_export", json!({ "path": p })).await;
    call(&svc, "macro_delete", json!({ "name": "m-a" })).await;
    assert!(!names(&call(&svc, "macro_list", json!({})).await).contains(&"m-a".to_string()));
    call(&svc, "macro_import", json!({ "path": p })).await;
    assert!(names(&call(&svc, "macro_list", json!({})).await).contains(&"m-a".to_string()));
    for n in ["m-a", "m-b2", "m-c"] {
        call(&svc, "macro_delete", json!({ "name": n })).await;
    }
}

#[tokio::test]
async fn console_sends_lines_keeps_saved_commands_and_clears() {
    let (_sim, svc) = sim_service(None, false).await;
    let r = call(&svc, "console_send", json!({ "line": "$G", "wait": true })).await;
    assert!(r["reply"][0].as_str().unwrap().starts_with("[GC:"), "{r}");
    let log = call(&svc, "console_log", json!({ "limit": 20 })).await;
    assert!(log.to_string().contains("$G") && log.to_string().contains("[GC:"));

    call(&svc, "mdi_save", json!({ "name": "Modes", "command": "$G" })).await;
    call(&svc, "mdi_save", json!({ "name": "Park", "command": "G53 G0 Z-1" })).await;
    let l = call(&svc, "mdi_list", json!({})).await;
    assert_eq!(l, json!([{ "name": "Modes", "command": "$G" }, { "name": "Park", "command": "G53 G0 Z-1" }]));
    call(&svc, "mdi_delete", json!({ "name": "Park" })).await;
    assert_eq!(call(&svc, "mdi_list", json!({})).await.as_array().unwrap().len(), 1);

    call(&svc, "console_clear", json!({})).await;
    let log = call(&svc, "console_log", json!({ "limit": 20 })).await;
    assert!(!log.to_string().contains("[GC:"), "{log}");
}
