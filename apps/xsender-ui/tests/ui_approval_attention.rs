//! Real-machine lesson (2026-12-11): the person could not find the Allow box,
//! because the agent's terminal was in front. A new agent request brings the
//! window up, asks for attention and plays a cue, once per request.

mod common;
use common::*;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use xsender_ui::app::Tab;

fn commands(h: &egui_kittest::Harness<'static, xsender_ui::app::App>) -> Vec<egui::ViewportCommand> {
    h.output().viewport_output.get(&egui::ViewportId::ROOT).map(|v| v.commands.clone()).unwrap_or_default()
}

#[test]
fn agent_request_brings_the_window_up_once() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    assert!(!commands(&h).contains(&egui::ViewportCommand::Focus), "no request yet, no focus");
    {
        let mut s = h.state().be.shared.lock().unwrap();
        let mut st = s.status.clone().unwrap();
        st["approvals"] = json!([{ "id": 7, "op": "home", "summary": "home all axes", "args": {}, "age_s": 0.0, "state": "pending" }]);
        s.status = Some(st);
    }
    h.step();
    let c = commands(&h);
    assert!(c.contains(&egui::ViewportCommand::Focus), "{c:?}");
    assert!(c.contains(&egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Critical)), "{c:?}");
    h.run_steps(5);
    assert!(!commands(&h).contains(&egui::ViewportCommand::Focus), "only on the first frame of the request");
    assert_eq!(h.state().be.shared.lock().unwrap().played, vec!["approval"], "one cue per request");
    assert!(h.get_all_by_label("Allow").count() >= 1, "the Allow box is open");
}

#[test]
fn the_approval_cue_can_be_switched_off() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    patch_config(&mut h, json!({ "sounds_off": ["approval"] }));
    {
        let mut s = h.state().be.shared.lock().unwrap();
        let mut st = s.status.clone().unwrap();
        st["approvals"] = json!([{ "id": 8, "op": "jog", "summary": "jog X+10", "args": { "x": 10.0 }, "age_s": 0.0, "state": "pending" }]);
        s.status = Some(st);
    }
    h.run_steps(4);
    assert!(h.state().be.shared.lock().unwrap().played.is_empty());
}
