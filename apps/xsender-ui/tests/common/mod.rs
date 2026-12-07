//! Headless window harness: the app runs with an offline backend, the test sets
//! the machine status and reads back the operations the window asked for.
#![allow(dead_code)]

use egui_kittest::Harness;
use serde_json::{json, Value};
use xsender_core::state::{ConnState, MachineState};
use xsender_ui::app::{App, Tab};
use xsender_ui::backend::Backend;

pub fn machine(state: &str) -> MachineState {
    let mut m = MachineState::default();
    m.connection.state = ConnState::Connected;
    m.connection.target = Some(xsender_core::Target::Tcp { address: "127.0.0.1:23".into() });
    m.status.state = state.into();
    m.status.homed = true;
    for (k, v) in [(130, "300"), (131, "300"), (132, "100"), (22, "1"), (20, "1"), (110, "3000")] {
        m.settings.insert(k, v.into());
    }
    m
}

pub fn status(m: &MachineState) -> Value {
    json!({
        "machine": m,
        "file": null,
        "zeroed_since_home": [false, false, false],
        "approvals": [],
        "policy": { "agent_confirm_motion": true, "require_homing": false, "block_out_of_bounds": true, "agent_max_jog_mm": 100.0, "approval_timeout_s": 300 },
    })
}

pub fn harness(tab: Tab, status: Value) -> Harness<'static, App> {
    let mut h = Harness::builder().with_size(egui::vec2(1600.0, 1000.0)).build_eframe(move |cc| {
        let be = Backend::offline(cc.egui_ctx.clone());
        {
            let mut s = be.shared.lock().unwrap();
            s.status = Some(status);
            let cfg = serde_json::to_value(xsender_core::config::Config::default()).unwrap();
            s.slots.insert("config".into(), cfg.clone());
            s.slots.insert("canned:config_get".into(), cfg);
        }
        App::with_backend(&cc.egui_ctx, be, tab, None)
    });
    h.run_steps(3);
    h
}

pub fn set_status(h: &mut Harness<'static, App>, status: Value) {
    h.state().be.shared.lock().unwrap().status = Some(status);
    h.run_steps(2);
}

pub fn recorded(h: &Harness<'static, App>) -> Vec<(String, Value)> {
    h.state().be.shared.lock().unwrap().recorded.clone()
}

pub fn clear(h: &Harness<'static, App>) {
    h.state().be.shared.lock().unwrap().recorded.clear();
}

/// The last call to `op`, or panic with what was recorded.
pub fn last(h: &Harness<'static, App>, op: &str) -> Value {
    let r = recorded(h);
    r.iter().rev().find(|(o, _)| o == op).map(|(_, a)| a.clone()).unwrap_or_else(|| panic!("no `{op}` call; recorded: {r:?}"))
}

/// Changes xsender settings as the daemon would after `config_set` (merge).
pub fn patch_config(h: &mut Harness<'static, App>, patch: Value) {
    {
        let mut s = h.state().be.shared.lock().unwrap();
        let cfg = s.slots.get_mut("config").unwrap();
        merge(cfg, &patch);
    }
    h.run_steps(2);
}

fn merge(a: &mut Value, b: &Value) {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                merge(a.entry(k.clone()).or_insert(Value::Null), v);
            }
        }
        (a, b) => *a = b.clone(),
    }
}

/// All recorded calls to `op`.
pub fn calls(h: &Harness<'static, App>, op: &str) -> Vec<Value> {
    recorded(h).into_iter().filter(|(o, _)| o == op).map(|(_, a)| a).collect()
}

/// Presses a key chord (down and up) and lets the window react.
pub fn chord(h: &mut Harness<'static, App>, mods: egui::Modifiers, key: egui::Key) {
    h.key_press_modifiers(mods, key);
    h.run_steps(3);
}
