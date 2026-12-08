//! Rotary (A axis): the Rotary page, the rotary 3D view, the rotary file
//! prompt and the mode shortcut.

use super::{btn, App, Program};
use crate::theme::{section, T};
use egui::RichText;
use serde_json::{json, Value};
use std::sync::Arc;
use xsender_core::state::{ConnState, MachineState};
use xsender_gcode::Segment;

/// The rotary is on the Y port and rotary mode is on: Y carries the angle.
pub fn y_port_active(cfg: &Value, m: &MachineState) -> bool {
    let r = &cfg["rotary"];
    if !r["enabled"].as_bool().unwrap_or(false) {
        return false;
    }
    match r["port"].as_str().unwrap_or("auto") {
        "y_port" => true,
        "a_axis" => false,
        _ => !(m.connection.axes.as_deref().is_some_and(|a| a.contains('A')) || m.status.a.is_some()),
    }
}

/// Live rotary angle in degrees.
pub fn current_a(cfg: &Value, m: &MachineState) -> f64 {
    if y_port_active(cfg, m) {
        m.status.wpos[1]
    } else {
        m.status.a.unwrap_or(0.0)
    }
}

#[derive(Default)]
pub struct RotaryUi {
    cache: Option<(u64, i64, i64, Arc<Vec<Segment>>)>,
    pub prompt_seen: Option<u64>,
    pub resolution: Option<f64>,
    pub max_rate: Option<f64>,
    pub probe_offset: Option<f64>,
}

impl App {
    /// The toolpath to draw for a rotary file, and where the tool sits.
    pub(super) fn rotary_scene(&mut self, prog: &Program, status: &Option<Value>, m: &Option<MachineState>) -> Option<(Arc<Vec<Segment>>, Option<[f64; 3]>)> {
        if !prog.segments.iter().any(|s| s.a != [0.0, 0.0]) {
            return None;
        }
        let cfg = self.cfg();
        let info = status.as_ref().map(|s| s["file"]["info"].clone()).unwrap_or(Value::Null);
        let dia = info["cylinder_diameter"].as_f64();
        let shift = match dia {
            Some(d) if cfg["rotary"]["diameter_offset"].as_bool().unwrap_or(false) && !info["y_used"].as_bool().unwrap_or(false) => d / 2.0,
            _ => 0.0,
        };
        let a = m.as_ref().map(|m| current_a(&cfg, m)).unwrap_or(0.0);
        let key = (prog.revision, (a * 10.0).round() as i64, (shift * 100.0).round() as i64);
        let segs = match &self.rot.cache {
            Some((r, ka, ks, s)) if (*r, *ka, *ks) == key => s.clone(),
            _ => {
                let s = Arc::new(crate::viewport::rotary_segments(&prog.segments, a, shift));
                self.rot.cache = Some((key.0, key.1, key.2, s.clone()));
                s
            }
        };
        let tool = m.as_ref().filter(|m| m.connection.state == ConnState::Connected).map(|m| {
            let w = m.status.wpos;
            let y = if y_port_active(&cfg, m) { 0.0 } else { w[1] };
            [w[0], y, w[2] + shift]
        });
        Some((segs, tool))
    }

    /// A rotary file is loaded while rotary mode is off: offer to turn it on.
    pub(super) fn rotary_prompt(&mut self, ui: &mut egui::Ui, file: &Value, m: Option<&MachineState>) {
        let rev = file["revision"].as_u64();
        let info = &file["info"];
        let a = info["a_used"].as_bool().unwrap_or(false);
        if !a || rev.is_none() || self.rot.prompt_seen == rev {
            return;
        }
        let cfg = self.cfg();
        let on = cfg["rotary"]["enabled"].as_bool().unwrap_or(false);
        let four = info["y_used"].as_bool().unwrap_or(false);
        let y_port = m.is_some_and(|m| {
            let mut c = cfg.clone();
            c["rotary"]["enabled"] = json!(true);
            y_port_active(&c, m)
        });
        let (title, text) = if four && y_port {
            ("4-axis file loaded", "The program moves A and Y together. With the rotary on the Y port it cannot run.")
        } else if !on {
            ("Rotary file loaded", "The program turns the A axis. Turn rotary mode on if the rotary is fitted.")
        } else {
            return;
        };
        egui::Frame::new().fill(T.field).corner_radius(6).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
            ui.label(RichText::new(title).strong().color(T.warn));
            ui.label(RichText::new(text).small());
            ui.horizontal(|ui| {
                if !(four && y_port) && btn(ui, "Turn rotary mode on", m.is_some_and(|m| m.status.state == "Idle")) {
                    self.be.call_toast("rotary_mode", json!({ "on": true }), "Rotary mode on");
                    self.rot.prompt_seen = rev;
                }
                if btn(ui, "Close", true) {
                    self.rot.prompt_seen = rev;
                }
            });
        });
    }

    pub(super) fn toggle_rotary(&mut self, m: &Option<MachineState>) {
        if m.as_ref().is_some_and(|m| m.status.state == "Idle") {
            let on = !self.cfg()["rotary"]["enabled"].as_bool().unwrap_or(false);
            self.be.call_toast("rotary_mode", json!({ "on": on }), if on { "Rotary mode on" } else { "Rotary mode off" });
        }
    }

    /// The Rotary page in Tools.
    pub(super) fn rotary_page(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let cfg = self.cfg();
        let r = &cfg["rotary"];
        let on = r["enabled"].as_bool().unwrap_or(false);
        let idle = m.connection.state == ConnState::Connected && m.status.state == "Idle";
        let has_a = m.connection.axes.as_deref().is_some_and(|a| a.contains('A')) || m.status.a.is_some();
        let port = r["port"].as_str().unwrap_or("auto").to_string();
        let y_port = port == "y_port" || (port == "auto" && !has_a);

        section(ui, "Rotary");
        ui.horizontal(|ui| {
            ui.label(RichText::new(if on { "Rotary mode is on" } else { "Rotary mode is off" }).strong().color(if on { T.ok } else { T.dim }));
            if btn(ui, if on { "Turn rotary mode off" } else { "Turn rotary mode on" }, idle) {
                self.be.call_toast("rotary_mode", json!({ "on": !on }), if on { "Rotary mode off" } else { "Rotary mode on" });
            }
        });
        let a = current_a(&cfg, m);
        ui.label(RichText::new(format!("A {a:.2}°")).monospace().size(18.0));
        ui.label(
            RichText::new(if y_port {
                "Wiring: rotary on the Y port. In rotary mode xsender puts the rotary values into $101/$111 and sends A moves as Y; it puts your values back when you turn it off."
            } else {
                "Wiring: the board has its own A axis (for example TwoTrees TTC450 Ultra or TTC6050). A moves go to A; Y is never used for the rotary."
            })
            .small()
            .color(T.dim),
        );
        ui.horizontal(|ui| {
            ui.label("Wiring");
            for (v, t) in [("auto", "Auto"), ("a_axis", "A axis"), ("y_port", "Y port")] {
                if ui.add_enabled(!on, egui::Button::selectable(port == v, t)).on_hover_text("Change with rotary mode off. Auto uses A when the board reports it.").clicked() {
                    self.cfg_set(json!({ "rotary": { "port": v } }));
                }
            }
        });

        section(ui, "Rotary settings");
        let res = *self.rot.resolution.get_or_insert(r["resolution"].as_f64().unwrap_or(19.75308642));
        let max = *self.rot.max_rate.get_or_insert(r["max_rate"].as_f64().unwrap_or(8000.0));
        let (mut res2, mut max2) = (res, max);
        ui.horizontal(|ui| {
            let l = ui.label("Steps per degree");
            ui.add(egui::DragValue::new(&mut res2).range(0.001..=100000.0).speed(0.01).max_decimals(5)).labelled_by(l.id);
        });
        ui.horizontal(|ui| {
            let l = ui.label("Max speed");
            ui.add(egui::DragValue::new(&mut max2).range(1.0..=1_000_000.0).speed(10.0).suffix(" °/min")).labelled_by(l.id);
        });
        self.rot.resolution = Some(res2);
        self.rot.max_rate = Some(max2);
        let fw = m.setting_f64(if y_port { 101 } else { 103 });
        ui.label(RichText::new(match fw {
            Some(v) if !y_port || on => format!("Board now: {v} steps/°"),
            _ => "Written to the board when rotary mode is on.".into(),
        }).small().color(T.dim));
        if btn(ui, "Save rotary settings", idle || !(on || !y_port)) {
            self.be.call_toast("rotary_settings", json!({ "resolution": res2, "max_rate": max2 }), "Rotary settings saved");
        }
        if y_port {
            for (k, t) in [("force_soft_limits", "Keep soft limits on in rotary mode ($20)"), ("force_hard_limits", "Keep hard limits on in rotary mode ($21)")] {
                let mut v = r[k].as_bool().unwrap_or(false);
                if ui.add_enabled(!on, egui::Checkbox::new(&mut v, t)).changed() {
                    self.cfg_set(json!({ "rotary": { k: v } }));
                }
            }
        }
        let mut d = r["diameter_offset"].as_bool().unwrap_or(false);
        if ui.checkbox(&mut d, "3D view: files zeroed on the stock surface").on_hover_text("Uses the \"Cylinder Dia:\" comment in the file to draw it around the axis. Default: off").changed() {
            self.cfg_set(json!({ "rotary": { "diameter_offset": d } }));
        }

        section(ui, "Test and probe");
        ui.horizontal(|ui| {
            ui.label("Turn A");
            for (t, v) in [("−10°", -10.0), ("+10°", 10.0)] {
                let resp = ui.add_enabled(idle, egui::Button::new(t));
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, idle, format!("Jog A {v:+}°")));
                if resp.clicked() {
                    self.be.call("jog", json!({ "a": v, "feed": 1000 }));
                }
            }
        });
        let off = *self.rot.probe_offset.get_or_insert(r["probe_z_offset"].as_f64().unwrap_or(39.0));
        let mut off2 = off;
        ui.horizontal(|ui| {
            let l = ui.label("Surface above the axis");
            ui.add(egui::DragValue::new(&mut off2).range(0.0..=500.0).speed(0.1).suffix(" mm")).labelled_by(l.id)
                .on_hover_text("For round stock: half its diameter. The touch sets Z so 0 is the rotation axis.");
        });
        self.rot.probe_offset = Some(off2);
        if btn(ui, "Probe rotary Z", idle && (on || !y_port)) {
            self.be.call_toast("rotary_probe_z", json!({ "offset": off2 }), "Rotary Z set");
        }
    }
}
