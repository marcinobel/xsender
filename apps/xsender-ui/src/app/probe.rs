//! Probe tab: probe type, routine, corner, bit, settings, an animated preview
//! of the moves, a continuity check and a confirm step before any motion.

use super::{big_btn, btn, App};
use crate::theme::{section, T};
use egui::{vec2, Align2, Color32, FontId, RichText, Sense, Stroke};
use serde_json::{json, Value};
use xsender_core::state::{ConnState, MachineState};

/// Common bit sizes: label and diameter in mm.
pub const BITS: &[(&str, f64)] = &[("1/8 in", 3.175), ("1/4 in", 6.35), ("1/2 in", 12.7), ("3 mm", 3.0), ("6 mm", 6.0), ("8 mm", 8.0), ("12 mm", 12.0)];

impl App {
    /// Arguments for `probe` / `probe_plan` from the tab's choices.
    fn probe_args(&self) -> Value {
        let mut a = json!({ "kind": self.probe_kind });
        if self.probe_kind != "z" {
            a["corner"] = json!(self.probe_corner);
            a["bit_diameter"] = json!(self.probe_bit);
        }
        a
    }

    pub(super) fn tab_probe(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let connected = m.connection.state == ConnState::Connected;
        let idle = connected && m.status.state == "Idle";
        let cfg = self.cfg();
        let pc = cfg["probe"].clone();
        let plate = pc["plate"].as_str().unwrap_or("standard").to_string();

        section(ui, "Probe type");
        ui.horizontal(|ui| {
            for (v, l) in [("standard", "Touch plate"), ("z_only", "Z puck"), ("probe3d", "3D probe")] {
                if ui.selectable_label(plate == v, l).clicked() && plate != v {
                    self.cfg_set(json!({ "probe": { "plate": v } }));
                    if v == "z_only" {
                        self.probe_kind = "z".into();
                    }
                }
            }
        });

        section(ui, "Routine");
        ui.horizontal(|ui| {
            for k in ["z", "xyz", "xy", "x", "y"] {
                let allowed = plate != "z_only" || k == "z";
                if ui.add_enabled(allowed, egui::Button::new(k.to_uppercase()).selected(self.probe_kind == k)).clicked() {
                    self.probe_kind = k.to_string();
                }
            }
        });
        if self.probe_kind != "z" {
            egui::ComboBox::from_label("Plate corner").selected_text(self.probe_corner.replace('_', " ")).show_ui(ui, |ui| {
                for c in ["front_left", "front_right", "back_left", "back_right"] {
                    ui.selectable_value(&mut self.probe_corner, c.to_string(), c.replace('_', " "));
                }
            });
            if plate == "probe3d" {
                ui.horizontal(|ui| {
                    ui.label("Tip diameter");
                    let mut t = pc["tip_diameter"].as_f64().unwrap_or(2.0);
                    if ui.add(egui::DragValue::new(&mut t).range(0.1..=20.0).speed(0.05).suffix(" mm")).changed() {
                        self.cfg_set(json!({ "probe": { "tip_diameter": t } }));
                    }
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Bit");
                    for (l, d) in BITS {
                        if ui.selectable_label((self.probe_bit - d).abs() < 1e-6, *l).clicked() {
                            self.probe_bit = *d;
                        }
                    }
                    ui.add(egui::DragValue::new(&mut self.probe_bit).range(0.1..=50.0).speed(0.05).suffix(" mm"));
                });
            }
        }
        // Plate sizes.
        ui.horizontal(|ui| {
            let num = |ui: &mut egui::Ui, label: &str, key: &str, dflt: f64| {
                ui.label(RichText::new(label).small().color(T.dim));
                let mut v = pc[key].as_f64().unwrap_or(dflt);
                if ui.add(egui::DragValue::new(&mut v).range(-50.0..=100.0).speed(0.05).suffix(" mm")).changed() {
                    self.cfg_set(json!({ "probe": { key: v } }));
                }
            };
            match plate.as_str() {
                "probe3d" => num(ui, "Z offset", "z_offset", 0.0),
                "z_only" => num(ui, "Puck height", "z_thickness", 15.0),
                _ => {
                    num(ui, "Z thickness", "z_thickness", 15.0);
                    num(ui, "XY wall", "xy_thickness", 10.0);
                }
            }
        });
        egui::CollapsingHeader::new("Probe settings").id_salt("probe_settings").show(ui, |ui| {
            egui::Grid::new("probe_settings_grid").num_columns(2).spacing(vec2(8.0, 3.0)).show(ui, |ui| {
                for (label, key, sfx, max) in [
                    ("Fast find feed", "fast_feed", " mm/min", 2000.0),
                    ("Slow find feed", "slow_feed", " mm/min", 1000.0),
                    ("Search distance", "distance", " mm", 200.0),
                    ("Back-off between touches", "retract", " mm", 20.0),
                    ("Move speed (0 = rapid)", "travel_feed", " mm/min", 10000.0),
                    ("Final Z lift", "final_retract", " mm", 100.0),
                    ("Side clearance", "xy_clearance", " mm", 100.0),
                    ("Drop beside plate", "xy_depth", " mm", 50.0),
                ] {
                    ui.label(RichText::new(label).small());
                    let mut v = pc[key].as_f64().unwrap_or(0.0);
                    let r = ui.add(egui::DragValue::new(&mut v).range(0.0..=max).speed(0.5).suffix(sfx));
                    if r.changed() {
                        self.cfg_set(json!({ "probe": { key: v } }));
                    }
                    ui.end_row();
                }
            });
        });

        // Preview: fetch the plan when the choices change, then animate it.
        let key = format!("{}|{}", self.probe_args(), pc);
        if self.probe_plan_key != key && self.be.connected() {
            self.probe_plan_key = key;
            self.be.fetch("probe_plan", "probe_plan", self.probe_args());
        }
        let plan = self.be.shared.lock().unwrap().slots.get("probe_plan").cloned().unwrap_or(Value::Null);
        self.probe_preview(ui, &plan);

        // Run: always through a confirm step.
        let pin_on = m.status.pins.contains('P');
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("Probe input: {}", if pin_on { "on" } else { "off" })).small().color(if pin_on { T.warn } else { T.dim }));
            if btn(ui, "Test circuit", connected) {
                self.be.fetch("probe_test", "probe_test", json!({}));
            }
            let t_slot = self.be.shared.lock().unwrap().slots.get("probe_test").cloned();
            if let Some(t) = t_slot.filter(|t| t.is_object()) {
                let ok = t["triggered"].as_bool().unwrap_or(false);
                ui.label(RichText::new(if ok { "Circuit closed – the plate works" } else { "Circuit open – touch the plate to the bit to test" }).small().color(if ok { T.ok } else { T.warn }));
            }
        });
        if !self.probe_confirm {
            if big_btn(ui, "Probe…", T.accent, idle) {
                self.probe_confirm = true;
            }
        } else {
            egui::Frame::new().fill(T.field).corner_radius(6).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                ui.label(RichText::new("Before probing").strong());
                let corner = self.probe_corner.replace('_', " ");
                let place = if self.probe_kind == "z" { "under the bit".to_string() } else { format!("on the {corner} corner of the stock") };
                for line in [format!("Place the plate {place}."), "Attach the clip to the bit.".into(), "Jog the bit a few mm above the plate.".into()] {
                    ui.label(RichText::new(format!("• {line}")).small());
                }
                ui.horizontal(|ui| {
                    if big_btn(ui, "Start probing", T.accent, idle) {
                        self.probe_confirm = false;
                        self.be.call_toast("probe", self.probe_args(), "Probing done; work zero set");
                    }
                    if btn(ui, "Cancel", true) {
                        self.probe_confirm = false;
                    }
                });
            });
        }
        if let Some(p) = &m.probe {
            ui.label(RichText::new(format!("Last touch: {:.3} {:.3} {:.3} ({})", p.mpos[0], p.mpos[1], p.mpos[2], if p.ok { "contact" } else { "no contact" })).small());
        }
    }

    /// Side view (X/Z) of the planned moves with a dot that walks the path.
    fn probe_preview(&mut self, ui: &mut egui::Ui, plan: &Value) {
        let path: Vec<[f64; 3]> = plan["path"].as_array().map(|a| a.iter().filter_map(|p| serde_json::from_value(p.clone()).ok()).collect()).unwrap_or_default();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 110.0), Sense::hover());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 6, T.field);
        if path.len() < 2 {
            p.text(rect.center(), Align2::CENTER_CENTER, "Preview appears when connected", FontId::proportional(11.0), T.dim);
            return;
        }
        // Use the axis with more motion as the horizontal one.
        let span = |i: usize| path.iter().map(|q| q[i]).fold(f64::MIN, f64::max) - path.iter().map(|q| q[i]).fold(f64::MAX, f64::min);
        let h = if span(0) >= span(1) { 0 } else { 1 };
        let (lo, hi) = (
            [path.iter().map(|q| q[h]).fold(f64::MAX, f64::min), path.iter().map(|q| q[2]).fold(f64::MAX, f64::min)],
            [path.iter().map(|q| q[h]).fold(f64::MIN, f64::max), path.iter().map(|q| q[2]).fold(f64::MIN, f64::max)],
        );
        let inner = rect.shrink(14.0);
        let sx = inner.width() as f64 / (hi[0] - lo[0]).max(1.0);
        let sz = inner.height() as f64 / (hi[1] - lo[1]).max(1.0);
        let s = sx.min(sz);
        let to = |q: &[f64; 3]| egui::pos2(inner.left() + ((q[h] - lo[0]) * s) as f32, inner.bottom() - ((q[2] - lo[1]) * s) as f32);
        let pts: Vec<egui::Pos2> = path.iter().map(to).collect();
        p.add(egui::Shape::line(pts.clone(), Stroke::new(1.2, T.cut.gamma_multiply(0.7))));
        // Animate: one segment per 0.35 s, looping.
        let t = ui.input(|i| i.time);
        let n = pts.len() - 1;
        let f = (t / 0.35) % n as f64;
        let i = f.floor() as usize;
        let dot = pts[i].lerp(pts[i + 1], (f - i as f64) as f32);
        p.circle_filled(dot, 4.5, T.warn);
        self.probe_preview_step = i + 1;
        p.text(rect.left_top() + vec2(8.0, 6.0), Align2::LEFT_TOP, format!("Preview: move {} of {n}", i + 1), FontId::proportional(10.5), T.dim);
        p.text(rect.right_top() + vec2(-8.0, 6.0), Align2::RIGHT_TOP, if h == 0 { "side view (X, Z)" } else { "side view (Y, Z)" }, FontId::proportional(10.5), Color32::from_gray(140));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }
}
