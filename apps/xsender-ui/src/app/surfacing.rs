//! Surfacing tool: size, bit, pattern, start point, direction, coolant and
//! spindle wait; preview with copy, then load into the main view to run.

use super::{big_btn, btn, section, App};
use crate::theme::T;
use egui::{vec2, RichText};
use serde_json::json;

impl App {
    pub(super) fn surfacing_panel(&mut self, ui: &mut egui::Ui) {
        section(ui, "Surfacing");
        ui.label(RichText::new("Flattens the stock. Generates a program you can check, then run.").small().color(T.dim));
        egui::Grid::new("surf").num_columns(2).spacing(vec2(10.0, 4.0)).show(ui, |ui| {
            for (k, label, unit, speed) in [
                ("width", "Width (X)", "mm", 1.0),
                ("length", "Length (Y)", "mm", 1.0),
                ("depth", "Depth", "mm", 0.05),
                ("stepdown", "Step down", "mm", 0.05),
                ("bit_diameter", "Bit diameter", "mm", 0.1),
                ("stepover", "Step over", "× bit", 0.01),
                ("feed", "Feed", "mm/min", 10.0),
                ("rpm", "Spindle", "rpm", 100.0),
                ("safe_z", "Safe height", "mm", 0.5),
                ("spindle_dwell", "Spindle wait", "s", 0.1),
            ] {
                let l = ui.label(RichText::new(label).small());
                let mut v = self.surf[k].as_f64().unwrap_or(0.0);
                if ui.add(egui::DragValue::new(&mut v).speed(speed).range(0.0..=100000.0).suffix(format!(" {unit}"))).labelled_by(l.id).changed() {
                    self.surf[k] = json!(v);
                }
                ui.end_row();
            }
            let mut choice = |ui: &mut egui::Ui, label: &str, key: &str, opts: &[(&str, &str)]| {
                ui.label(RichText::new(label).small());
                ui.horizontal(|ui| {
                    for (v, text) in opts {
                        if ui.selectable_label(self.surf[key] == json!(v), *text).clicked() {
                            self.surf[key] = json!(v);
                        }
                    }
                });
                ui.end_row();
            };
            choice(ui, "Pattern", "pattern", &[("zigzag", "Zigzag"), ("spiral", "Spiral")]);
            choice(ui, "Start point is the", "start", &[("lower_left", "Lower-left corner"), ("center", "Centre")]);
            choice(ui, "Passes along", "direction", &[("x", "X"), ("y", "Y")]);
            ui.label(RichText::new("Coolant").small());
            ui.horizontal(|ui| {
                for (k, text) in [("flood", "Flood"), ("mist", "Mist")] {
                    let mut on = self.surf[k].as_bool().unwrap_or(false);
                    if ui.checkbox(&mut on, text).changed() {
                        self.surf[k] = json!(on);
                    }
                }
            });
            ui.end_row();
        });
        let mut here = self.surf["from_current"].as_bool().unwrap_or(false);
        if ui.checkbox(&mut here, "Start at the current position (not at work zero)").changed() {
            self.surf["from_current"] = json!(here);
        }
        ui.horizontal(|ui| {
            if btn(ui, "Preview", true) {
                let mut a = self.surf.clone();
                a["load"] = json!(false);
                self.be.fetch("surf_preview", "surfacing_generate", a);
            }
            if big_btn(ui, "Load and show", T.accent, true) {
                let mut a = self.surf.clone();
                a["load"] = json!(true);
                self.be.call_toast("surfacing_generate", a, "Surfacing program loaded. Check it, then press Run.");
            }
        });
        let got = self.be.shared.lock().unwrap().slots.get("surf_preview").cloned();
        if let Some(code) = got.as_ref().and_then(|p| p["gcode"].as_str()) {
            let lines = code.lines().count();
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{lines} lines")).small().strong());
                if ui.small_button("Copy G-code").clicked() {
                    ui.ctx().copy_text(code.to_string());
                }
            });
            egui::ScrollArea::vertical().id_salt("surf_code").max_height(140.0).show(ui, |ui| {
                ui.label(RichText::new(code).monospace().size(11.0));
            });
        }
    }
}
