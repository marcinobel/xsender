//! Tool change helper (step by step) and the tool change settings.

use super::{btn, App};
use crate::backend::Shared;
use crate::theme::{section, T};
use egui::RichText;
use serde_json::{json, Value};
use xsender_core::state::MachineState;

/// Plain text for each step: (title, what to do, button).
fn step_text(step: &str, tool: u32) -> (&'static str, String, &'static str) {
    match step {
        "choose" => ("First tool", "No length is known yet. Measure the old tool and the new one, or only the new one?".into(), ""),
        "probe_initial" => ("Measure the old tool", "The tool still in the spindle is measured first. Put the plate or clip in place.".into(), "Measure the old tool"),
        "manual_location" => ("Go to the change spot", "Moves to the place set for tool changes.".into(), "Go to the change spot"),
        "change" => ("Change the tool", format!("Put in tool T{tool}. Keep hands clear while the machine moves."), "I changed the tool"),
        "probe_new" => ("Measure the new tool", "Z is set so the new tool cuts at the same depth.".into(), "Measure the new tool"),
        "probe_length" => ("Measure the tool length", "The length becomes the reference for the next changes.".into(), "Measure the tool length"),
        "set_z" => ("Set Z for the new tool", "Put the touch plate on the work and probe, or zero Z by hand.".into(), "Probe the work surface"),
        _ => ("", String::new(), ""),
    }
}

fn refresh(s: &mut Shared, _: &Value) {
    s.slots.remove("tc");
}

impl App {
    pub(super) fn toolchange_panel(&mut self, ui: &mut egui::Ui, tool: u32, line: usize) {
        let have = self.be.shared.lock().unwrap().slots.get("tc").cloned();
        if (have.is_none() || have.as_ref().is_some_and(|t| t["active"] != json!(true))) && !self.be.busy("toolchange_status") && !self.be.busy("toolchange_step") {
            self.be.fetch("tc", "toolchange_status", json!({}));
        }
        let t = have.unwrap_or(json!({}));
        let steps: Vec<String> = serde_json::from_value(t["steps"].clone()).unwrap_or_default();
        let done: Vec<String> = serde_json::from_value(t["done"].clone()).unwrap_or_default();
        let busy = self.be.busy("toolchange_step") || self.be.busy("toolchange_continue");
        egui::Frame::new().fill(T.field).corner_radius(6).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Tool change: T{tool}")).strong().color(T.warn));
                ui.label(RichText::new(format!("line {line}")).small().color(T.dim));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let text = if self.tc_small { "Show steps" } else { "Hide steps" };
                    if ui.small_button(text).clicked() {
                        self.tc_small = !self.tc_small;
                    }
                });
            });
            if !self.tc_small {
                // The next step to do is the first one not done.
                let next = steps.iter().find(|s| !done.contains(s)).cloned();
                for (i, s) in steps.iter().enumerate() {
                    let (title, detail, button) = step_text(s, tool);
                    let is_done = done.contains(s);
                    let is_next = next.as_deref() == Some(s.as_str());
                    ui.horizontal(|ui| {
                        let mark = if is_done { "✓" } else { "·" };
                        ui.label(RichText::new(format!("{mark} {}. {title}", i + 1)).color(if is_done { T.ok } else if is_next { T.text } else { T.dim }));
                    });
                    if !is_next {
                        continue;
                    }
                    ui.label(RichText::new(detail).small());
                    ui.horizontal(|ui| {
                        if s == "choose" {
                            for (b, step) in [("Measure both tools", "choose_full"), ("Only the new tool's length", "choose_probe_only")] {
                                if btn(ui, b, !busy) {
                                    self.be.call_then("toolchange_step", json!({ "step": step }), None, Some(refresh));
                                }
                            }
                        } else {
                            let step = if s == "set_z" { "probe_plate" } else { s.as_str() };
                            if btn(ui, button, !busy) {
                                self.be.call_then("toolchange_step", json!({ "step": step }), None, Some(refresh));
                            }
                            if s == "set_z" && btn(ui, "Zero Z here (paper method)", !busy) {
                                self.be.call_then("toolchange_step", json!({ "step": "zero_here" }), None, Some(refresh));
                            }
                        }
                    });
                }
            }
            let ready = steps.iter().all(|s| done.contains(s) || s == "choose");
            if !steps.is_empty() && !ready {
                ui.label(RichText::new("Finish the steps above before the job goes on.").small().color(T.dim));
            } else {
                ui.label(RichText::new("The job goes back to where it stopped and goes on.").small().color(T.dim));
            }
            ui.horizontal(|ui| {
                if btn(ui, "Continue the job", ready && !busy) {
                    self.be.call_then("toolchange_continue", json!({}), None, Some(refresh));
                }
                if btn(ui, "Stop job", true) {
                    self.be.call("job_stop", json!({}));
                }
                if !ready {
                    if self.tc_force_ask {
                        ui.label(RichText::new("Z may be wrong for the new tool.").small().color(T.err));
                        if ui.small_button("Go on anyway").clicked() {
                            self.tc_force_ask = false;
                            self.be.call_then("toolchange_continue", json!({ "force": true }), None, Some(refresh));
                        }
                    } else if ui.small_button("Skip the steps…").clicked() {
                        self.tc_force_ask = true;
                    }
                }
            });
        });
    }

    pub(super) fn toolchange_settings(&mut self, ui: &mut egui::Ui, c: &Value, m: Option<&MachineState>) {
        section(ui, "Tool changes (M6)");
        let tc = &c["toolchange"];
        let strategy = tc["strategy"].as_str().unwrap_or("pause").to_string();
        let set = |me: &mut App, patch: Value| me.cfg_set(json!({ "toolchange": patch }));
        ui.horizontal_wrapped(|ui| {
            for (v, t) in [("ignore", "Ignore"), ("pause", "Pause"), ("standard", "Standard re-zero"), ("flexible", "Flexible re-zero"), ("fixed_sensor", "Fixed tool sensor"), ("code", "Run code")] {
                if ui.selectable_label(strategy == v, t).clicked() {
                    set(self, json!({ "strategy": v }));
                }
            }
        });
        let help = match strategy.as_str() {
            "ignore" => "M6 is left out and the job goes on.",
            "pause" => "The job waits. Change the tool and set Z yourself.",
            "standard" => "The job waits. After the change, probe the work surface with the touch plate.",
            "flexible" => "Measure the old tool on a plate kept off the work, change, measure the new one. Z keeps the same depth.",
            "fixed_sensor" => "Like flexible, on a tool sensor at a fixed place.",
            _ => "Your G-code runs before and after the change.",
        };
        ui.label(RichText::new(help).small().color(T.dim));
        let mut flags = |ui: &mut egui::Ui, key: &str, text: &str| {
            let mut on = tc[key].as_bool().unwrap_or(false);
            if ui.checkbox(&mut on, text).changed() {
                set(self, json!({ key: on }));
            }
        };
        flags(ui, "passthrough", "Also send M6 to the controller as it is");
        if matches!(strategy.as_str(), "pause" | "code") {
            flags(ui, "skip_dialog", "Do not wait for me (pause: no message; code: run both parts at once)");
        }
        let here = m.map(|m| m.status.mpos);
        let pos_row = |me: &mut App, ui: &mut egui::Ui, key: &str, label: &str| {
            let p: [f64; 3] = serde_json::from_value(tc[key].clone()).unwrap_or([0.0; 3]);
            ui.horizontal(|ui| {
                ui.label(label);
                ui.label(RichText::new(format!("X{:.1} Y{:.1} Z{:.1}", p[0], p[1], p[2])).monospace().small());
                let r = ui.small_button("Use current position");
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, here.is_some(), format!("Use current position for {label}")));
                if r.clicked() {
                    if let Some(h) = here {
                        set(me, json!({ key: h }));
                    }
                }
            });
        };
        if strategy == "fixed_sensor" {
            pos_row(self, ui, "sensor_position", "Sensor (machine)");
            let first = tc["first_tool"].as_str().unwrap_or("full_wizard").to_string();
            ui.horizontal(|ui| {
                ui.label("First tool in a job");
                for (v, t) in [("full_wizard", "Measure both"), ("probe_only", "Only measure length"), ("prompt", "Ask me")] {
                    if ui.selectable_label(first == v, t).clicked() {
                        set(self, json!({ "first_tool": v }));
                    }
                }
            });
            let mut manual = tc["move_to_manual"].as_bool().unwrap_or(false);
            if ui.checkbox(&mut manual, "Offer a move to a handy change spot").changed() {
                set(self, json!({ "move_to_manual": manual }));
            }
            if manual {
                pos_row(self, ui, "manual_position", "Change spot (machine)");
            }
            if btn(ui, "Measure tool length now", m.is_some_and(|m| m.status.state == "Idle")) {
                self.be.call_toast("tool_length_probe", json!({}), "Tool length measured");
            }
        }
        if strategy == "code" {
            for (key, label) in [("pre_code", "Before the change"), ("post_code", "After the change")] {
                let buf = self.tc_code.entry(key.to_string()).or_insert_with(|| tc[key].as_str().unwrap_or("").to_string());
                let l = ui.label(label);
                let r = ui.add(egui::TextEdit::multiline(buf).code_editor().desired_rows(2)).labelled_by(l.id);
                if r.lost_focus() {
                    let v = buf.clone();
                    set(self, json!({ key: v }));
                }
            }
        }
    }
}
