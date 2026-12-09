//! Calibration helpers: movement tuning (steps/mm) and XY squaring, each with
//! its own small jog pad.

use super::control::gated_btn;
use super::gate::{self, Gate};
use super::{btn, App};
use crate::backend::Shared;
use crate::theme::T;
use egui::{vec2, RichText};
use serde_json::{json, Value};

/// The helper jog buttons (X−, X+ …).
const HELPER_JOG: egui::Vec2 = vec2(34.0, 22.0);

pub struct Tuning {
    pub axis: char,
    pub distance: f64,
    pub measured: f64,
    pub moved: bool,
}

pub struct Squaring {
    pub width: f64,
    pub height: f64,
    pub point: usize,
    pub diag_a: f64,
    pub diag_b: f64,
}

impl App {
    pub(super) fn open_calibration(&mut self, axis: Option<char>) {
        let a = axis.unwrap_or('X');
        self.tuning = Some(Tuning { axis: a, distance: 100.0, measured: 100.0, moved: false });
        self.be.shared.lock().unwrap().slots.remove("tuning");
    }

    pub(super) fn open_squaring(&mut self) {
        self.squaring = Some(Squaring { width: 100.0, height: 100.0, point: 1, diag_a: 141.42, diag_b: 141.42 });
        self.be.shared.lock().unwrap().slots.remove("squaring");
    }

    /// Jog and move gates for the helper windows, from this frame's state.
    fn helper_gates(&self) -> (Gate, Gate, Gate) {
        let none = || Gate::closed("Connect a machine first");
        match self.frame_machine.as_ref() {
            Some(m) => (gate::can_jog(m), gate::machine_free(m), gate::machine_quiet(m)),
            None => (none(), none(), none()),
        }
    }

    /// Small jog pad used inside the helpers; jogs only when `can_jog`
    /// allows.
    fn mini_jog(&mut self, ui: &mut egui::Ui, axes: &str, jog: &Gate) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Jog").small().color(T.dim));
            let l = ui.label(RichText::new("step").small().color(T.dim));
            ui.add(egui::DragValue::new(&mut self.wizard_step).range(0.01..=50.0).speed(0.1).suffix(" mm")).labelled_by(l.id);
            for ax in axes.chars() {
                for (s, sign) in [("−", -1.0), ("+", 1.0)] {
                    let t = format!("{ax}{s}");
                    let label = format!("Helper jog {t}");
                    let r = ui.add_enabled(jog.allowed(), egui::Button::new(&t).min_size(HELPER_JOG));
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, jog.allowed(), &label));
                    if jog.explain(r).clicked() {
                        let mut a = json!({ "feed": 1000.0 });
                        a[ax.to_ascii_lowercase().to_string()] = json!(self.wizard_step * sign);
                        self.be.call("jog", a);
                    }
                }
            }
        });
    }

    pub(super) fn calibration_windows(&mut self, ctx: &egui::Context) {
        if self.tuning.is_none() && self.squaring.is_none() {
            return;
        }
        // The helper moves run only when the machine is free, the same as
        // every other motion control; saving steps per mm waits for a quiet
        // machine.
        let (jog, free, quiet) = self.helper_gates();
        if let Some(mut t) = self.tuning.take() {
            let mut open = true;
            egui::Window::new("Movement tuning").open(&mut open).default_width(380.0).show(ctx, |ui| {
                ui.label(RichText::new("Checks that the machine moves exactly as far as it is told, and fixes the steps per mm.").small());
                ui.horizontal(|ui| {
                    ui.label("Axis");
                    for a in ['X', 'Y', 'Z'] {
                        if ui.selectable_label(t.axis == a, a.to_string()).clicked() {
                            t.axis = a;
                            t.moved = false;
                        }
                    }
                    let l = ui.label("Distance");
                    ui.add(egui::DragValue::new(&mut t.distance).range(1.0..=1000.0).suffix(" mm")).labelled_by(l.id);
                });
                self.mini_jog(ui, &t.axis.to_string(), &jog);
                ui.label(RichText::new("1. Mark where the tool is now (tape and a pen).").small());
                if gated_btn(ui, &format!("2. Move {} by {} mm", t.axis, t.distance), &free).clicked() {
                    let mut a = json!({ "feed": 1000.0 });
                    a[t.axis.to_ascii_lowercase().to_string()] = json!(t.distance);
                    self.be.call("jog", a);
                    t.moved = true;
                }
                ui.add_enabled_ui(t.moved, |ui| {
                    ui.horizontal(|ui| {
                        let l = ui.label("3. Measured distance");
                        ui.add(egui::DragValue::new(&mut t.measured).range(0.1..=2000.0).speed(0.05).suffix(" mm")).labelled_by(l.id);
                        if btn(ui, "Work it out", true) {
                            self.be.fetch("tuning", "calibrate_steps", json!({ "axis": t.axis.to_string(), "commanded_mm": t.distance, "measured_mm": t.measured }));
                        }
                    });
                });
                // Read the slot first: the lock must be free before any call below.
                let got = self.be.shared.lock().unwrap().slots.get("tuning").cloned();
                if let Some(r) = got.filter(|r| r.is_object()) {
                    ui.label(RichText::new(format!("Steps per mm: now {}, should be {}", r["current"], r["new"])).strong());
                    if r["applied"] == json!(true) {
                        ui.label(RichText::new("Saved in the firmware.").color(T.ok));
                    } else if gated_btn(ui, "Save new steps per mm", &quiet).clicked() {
                        let a = json!({ "axis": t.axis.to_string(), "commanded_mm": t.distance, "measured_mm": t.measured, "apply": true });
                        self.be.call_then("calibrate_steps", a, Some("tuning".into()), Some(|s: &mut Shared, _: &Value| {
                            s.slots.remove("settings");
                        }));
                    }
                }
            });
            if open {
                self.tuning = Some(t);
            }
        }

        if let Some(mut q) = self.squaring.take() {
            let mut open = true;
            egui::Window::new("XY squaring").open(&mut open).default_width(400.0).show(ctx, |ui| {
                ui.label(RichText::new("Checks that X and Y meet at a right angle. The machine draws the corners of a rectangle; you mark them and measure the diagonals.").small());
                ui.horizontal(|ui| {
                    let l = ui.label("Width");
                    ui.add(egui::DragValue::new(&mut q.width).range(10.0..=1000.0).suffix(" mm")).labelled_by(l.id);
                    let l = ui.label("Height");
                    ui.add(egui::DragValue::new(&mut q.height).range(10.0..=1000.0).suffix(" mm")).labelled_by(l.id);
                });
                self.mini_jog(ui, "XYZ", &jog);
                // Corner moves: 1 → 2 (+X) → 3 (+Y) → 4 (−X) → 1 (−Y).
                let moves = [(q.width, 0.0), (0.0, q.height), (-q.width, 0.0), (0.0, -q.height)];
                ui.label(RichText::new(format!("Mark point {} now.", q.point)).strong());
                let next = if q.point == 4 { 1 } else { q.point + 1 };
                if gated_btn(ui, &format!("Move to point {next}"), &free).clicked() {
                    let (dx, dy) = moves[q.point - 1];
                    self.be.call("jog", json!({ "x": dx, "y": dy, "feed": 1500.0 }));
                    q.point = next;
                }
                ui.separator();
                ui.horizontal(|ui| {
                    let l = ui.label("Diagonal 1 → 3");
                    ui.add(egui::DragValue::new(&mut q.diag_a).range(1.0..=2000.0).speed(0.05).suffix(" mm")).labelled_by(l.id);
                    let l = ui.label("Diagonal 2 → 4");
                    ui.add(egui::DragValue::new(&mut q.diag_b).range(1.0..=2000.0).speed(0.05).suffix(" mm")).labelled_by(l.id);
                });
                if btn(ui, "Check squareness", true) {
                    self.be.fetch("squaring", "squaring_calc", json!({ "diagonal_a": q.diag_a, "diagonal_b": q.diag_b, "width": q.width, "height": q.height }));
                }
                // Read the slot first: the lock must be free before any call below.
                let got = self.be.shared.lock().unwrap().slots.get("squaring").cloned();
                if let Some(r) = got.filter(|r| r.is_object()) {
                    let ok = r["square"] == json!(true);
                    ui.label(RichText::new(format!("Off by {:.3}° ({:.2} mm over the height)", r["skew_degrees"].as_f64().unwrap_or(0.0), r["y_gantry_offset_mm_over_height"].as_f64().unwrap_or(0.0))).strong().color(if ok { T.ok } else { T.warn }));
                    ui.label(RichText::new(r["advice"].as_str().unwrap_or("")).small());
                }
            });
            if open {
                self.squaring = Some(q);
            }
        }
    }
}
