//! Spindle or laser panel, and the coolant panel, on the Control tab.

use super::App;
use crate::theme::{section, T};
use egui::{vec2, RichText};
use serde_json::{json, Value};
use xsender_core::protocol::Firmware;
use xsender_core::state::{ConnState, MachineState};

impl App {
    pub(super) fn spindle_panel(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let cfg = self.cfg();
        if !cfg["show_spindle"].as_bool().unwrap_or(true) {
            return;
        }
        let connected = m.connection.state == ConnState::Connected;
        let laser = m.settings.get(&32).is_some_and(|v| v.trim() == "1");
        let max = m.settings.get(&30).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(24000.0);
        let min = m.settings.get(&31).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(0.0);
        let a = &m.status.accessories;
        ui.horizontal(|ui| {
            section(ui, if laser { "Laser" } else { "Spindle" });
            ui.add_space(8.0);
            // Switch between spindle and laser ($32, ranges and offset follow).
            for (on, l) in [(false, "Spindle"), (true, "Laser")] {
                if ui.add_enabled(connected, egui::Button::new(RichText::new(l).small()).selected(laser == on)).clicked() && laser != on {
                    self.be.call_toast("laser_mode", json!({ "enabled": on }), if on { "Laser mode on" } else { "Spindle mode on" });
                }
            }
        });

        // Spindle choice on grblHAL boards with more than one.
        let job_on = matches!(m.job.state, xsender_core::state::JobState::Running | xsender_core::state::JobState::Paused);
        if connected && !job_on && m.connection.firmware == Some(Firmware::GrblHal) && !self.spindles_asked {
            self.spindles_asked = true;
            self.be.fetch("spindles", "spindles_list", json!({}));
        }
        let list = self.be.shared.lock().unwrap().slots.get("spindles").cloned().unwrap_or(Value::Null);
        if let Some(sp) = list.as_array().filter(|l| l.len() > 1) {
            let cur = sp.iter().find(|s| s["current"] == json!(true)).and_then(|s| s["name"].as_str()).unwrap_or("–").to_string();
            egui::ComboBox::from_label("Active spindle").selected_text(cur).show_ui(ui, |ui| {
                for s in sp {
                    let name = s["name"].as_str().unwrap_or("");
                    if ui.selectable_label(s["current"] == json!(true), name).clicked() {
                        let n = s["number"].as_u64().unwrap_or(0);
                        self.be.call_then("spindle_select", json!({ "number": n }), None, Some(|s: &mut crate::backend::Shared, _: &Value| {
                            s.slots.remove("spindles");
                        }));
                        self.spindles_asked = false;
                    }
                }
            });
        }

        if laser {
            ui.horizontal(|ui| {
                let l = ui.label(RichText::new("Power").small().color(T.dim));
                ui.add(egui::DragValue::new(&mut self.laser_power).range(min..=max.max(min + 1.0)).speed(1.0)).labelled_by(l.id);
                if ui.add_enabled(connected, egui::Button::new("Laser on").selected(a.spindle_cw)).clicked() {
                    self.be.call("spindle", json!({ "state": "cw", "rpm": self.laser_power }));
                }
                if ui.add_enabled(connected, egui::Button::new("Off")).clicked() {
                    self.be.call("spindle", json!({ "state": "off" }));
                }
            });
            ui.horizontal(|ui| {
                let l = ui.label(RichText::new("Test fire for").small().color(T.dim));
                ui.add(egui::DragValue::new(&mut self.laser_secs).range(0.1..=10.0).speed(0.1).suffix(" s")).labelled_by(l.id);
                if ui.add_enabled(connected && m.status.state == "Idle", egui::Button::new("Test fire")).on_hover_text("Fires the laser at this power without moving").clicked() {
                    self.be.call_toast("laser_test", json!({ "power": self.laser_power, "seconds": self.laser_secs }), "Test fire done");
                }
            });
        } else {
            let slider = cfg["spindle_slider"].as_bool().unwrap_or(false);
            ui.horizontal(|ui| {
                if slider {
                    let r = ui.add(egui::Slider::new(&mut self.rpm, min..=max.max(min + 1.0)).suffix(" rpm").step_by(100.0));
                    r.widget_info(|| egui::WidgetInfo::slider(true, self.rpm, "Spindle speed"));
                } else {
                    let l = ui.label(RichText::new("Speed").small().color(T.dim));
                    ui.add(egui::DragValue::new(&mut self.rpm).range(0.0..=max.max(1.0)).speed(100).suffix(" rpm")).labelled_by(l.id);
                }
            });
            ui.horizontal(|ui| {
                if ui.add_enabled(connected, egui::Button::new("CW").selected(a.spindle_cw)).on_hover_text("Spindle on, clockwise (M3)").clicked() {
                    self.be.call("spindle", json!({ "state": "cw", "rpm": self.rpm }));
                }
                if ui.add_enabled(connected, egui::Button::new("CCW").selected(a.spindle_ccw)).on_hover_text("Spindle on, counter-clockwise (M4)").clicked() {
                    self.be.call("spindle", json!({ "state": "ccw", "rpm": self.rpm }));
                }
                if ui.add_enabled(connected, egui::Button::new("Stop spindle")).on_hover_text("Spindle off (M5)").clicked() {
                    self.be.call("spindle", json!({ "state": "off" }));
                }
                if m.status.spindle_rpm > 0.0 {
                    ui.label(RichText::new(format!("{:.0} rpm now", m.status.spindle_rpm)).small().color(T.warn));
                }
            });
        }
        // Range, kept in the firmware ($30 max, $31 min).
        ui.horizontal(|ui| {
            ui.label(RichText::new(if laser { "Power range" } else { "Speed range" }).small().color(T.dim));
            for (key, cur, name) in [(31u32, min, "Minimum"), (30, max, "Maximum")] {
                let mut v = self.range_edit.get(&key).copied().unwrap_or(cur);
                let r = ui.add_enabled(connected, egui::DragValue::new(&mut v).range(0.0..=100000.0).speed(10.0));
                r.widget_info(|| egui::WidgetInfo::slider(connected, v, format!("{name} {}", if laser { "power" } else { "speed" })));
                if r.changed() {
                    self.range_edit.insert(key, v);
                }
                // Send when the drag or typing ends (or at once for a direct value change).
                let done = r.lost_focus() || r.drag_stopped() || (r.changed() && !r.dragged() && !r.has_focus());
                if done && self.range_edit.contains_key(&key) {
                    let v = self.range_edit.remove(&key).unwrap_or(cur);
                    self.be.call("settings_set", json!({ "key": key, "value": xsender_gcode::fmt_num(v) }));
                }
            }
        });
        let _ = vec2;
    }

    pub(super) fn coolant_panel(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        if !self.cfg()["show_coolant"].as_bool().unwrap_or(true) {
            return;
        }
        let connected = m.connection.state == ConnState::Connected;
        let a = &m.status.accessories;
        section(ui, "Coolant");
        ui.horizontal(|ui| {
            if ui.add_enabled(connected, egui::Button::new("Mist").selected(a.mist)).on_hover_text("Mist on (M7)").clicked() {
                self.be.call("coolant", json!({ "mist": true }));
            }
            if ui.add_enabled(connected, egui::Button::new("Flood").selected(a.flood)).on_hover_text("Flood on (M8)").clicked() {
                self.be.call("coolant", json!({ "flood": true }));
            }
            if ui.add_enabled(connected, egui::Button::new("Coolant off")).on_hover_text("All coolant off (M9)").clicked() {
                self.be.call("coolant", json!({ "flood": false, "mist": false }));
            }
            let now = match (a.mist, a.flood) {
                (true, true) => "mist and flood on",
                (true, false) => "mist on",
                (false, true) => "flood on",
                _ => "off",
            };
            ui.label(RichText::new(format!("Now: {now}")).small().color(if now == "off" { T.dim } else { T.accent }));
        });
    }
}
