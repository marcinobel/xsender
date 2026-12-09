//! Surfacing tool: size, bit, pattern, start point, direction, coolant and
//! spindle wait, each checked as you type; Preview draws the generated
//! program as a ghost in the 3D view, then Make and load puts it in the
//! program card to run.

use super::control::gated_btn;
use super::gate::Gate;
use super::{section, App};
use crate::theme::{space, Tone, T};
use crate::ui_kit::{self, form_row, tone_btn};
use egui::RichText;
use serde_json::{json, Value};
use std::sync::Arc;
use xsender_core::state::MachineState;
use xsender_gcode::{analyze, AnalyzeOptions};

/// Smallest value of a size, speed or step.
const MIN_VALUE: f64 = 0.01;
/// Largest value any field takes.
const MAX_VALUE: f64 = 100_000.0;

/// How a surfacing field is shown and checked.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// A length in mm, shown in the display unit.
    Length,
    /// A feed in mm/min, shown in the display unit per minute.
    Feed,
    /// Spindle speed.
    Rpm,
    /// The stepover, stored as a fraction of the bit and shown in percent.
    Percent,
    /// Seconds; 0 is allowed.
    Seconds,
}

/// (config key, label, kind)
const FIELDS: [(&str, &str, Kind); 10] = [
    ("width", "Width (X)", Kind::Length),
    ("length", "Length (Y)", Kind::Length),
    ("depth", "Depth", Kind::Length),
    ("stepdown", "Step down", Kind::Length),
    ("bit_diameter", "Bit diameter", Kind::Length),
    ("stepover", "Step over", Kind::Percent),
    ("feed", "Feed", Kind::Feed),
    ("rpm", "Spindle", Kind::Rpm),
    ("safe_z", "Safe height", Kind::Length),
    ("spindle_dwell", "Spindle wait", Kind::Seconds),
];

/// What is wrong with the surfacing values: errors per field (block Make)
/// and warnings per field (shown, but Make stays open).
#[derive(Default, Debug, PartialEq)]
pub struct SurfCheck {
    pub errors: Vec<(&'static str, String)>,
    pub warnings: Vec<(&'static str, String)>,
}

impl SurfCheck {
    fn error(&self, key: &str) -> Option<&str> {
        self.errors.iter().find(|(k, _)| *k == key).map(|(_, e)| e.as_str())
    }
    fn warning(&self, key: &str) -> Option<&str> {
        self.warnings.iter().find(|(k, _)| *k == key).map(|(_, e)| e.as_str())
    }
}

/// Checks the surfacing values (mm, fraction for the stepover). `max_rpm`
/// is the controller's $30 when known; `unit` names the display unit for
/// the messages.
pub fn check_surfacing(v: &Value, max_rpm: Option<f64>, unit: &str) -> SurfCheck {
    let mut c = SurfCheck::default();
    let get = |k: &str| v[k].as_f64().unwrap_or(0.0);
    for (k, _, kind) in FIELDS {
        let x = get(k);
        match kind {
            Kind::Seconds if x < 0.0 => c.errors.push((k, "Can not be below 0 s".into())),
            Kind::Seconds => {}
            Kind::Percent if x * 100.0 < 1.0 => c.errors.push((k, "At least 1 %".into())),
            Kind::Percent if x > 1.0 => c.errors.push((k, "At most 100 % of the bit".into())),
            Kind::Percent => {}
            _ if x < MIN_VALUE => c.errors.push((k, format!("At least {MIN_VALUE} {}", match kind { Kind::Feed => format!("{unit}/min"), Kind::Rpm => "rpm".into(), _ => unit.to_string() }))),
            _ => {}
        }
    }
    if c.error("stepdown").is_none() && c.error("depth").is_none() && get("stepdown") > get("depth") {
        c.warnings.push(("stepdown", "More than the depth: it cuts the full depth in one pass".into()));
    }
    if let Some(max) = max_rpm.filter(|m| *m > 0.0 && get("rpm") > *m) {
        c.warnings.push(("rpm", format!("Above the spindle's maximum ($30 = {max:.0} rpm): the controller runs it at {max:.0}")));
    }
    c
}

impl App {
    pub(super) fn surfacing_panel(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let inch = self.inch();
        let unit = self.unit();
        let u = if inch { "in" } else { "mm" };
        let check = check_surfacing(&self.surf, m.setting_f64(30), u);
        section(ui, "Surfacing");
        ui_kit::help(ui, "Flattens the stock. Check the ghost in the 3D view, then make the program and run it.");

        section(ui, "Size and bit");
        ui_kit::inset(ui, Tone::Neutral, |ui| {
            for (k, label, kind) in &FIELDS[..6] {
                self.surf_field(ui, k, label, *kind, unit, u, &check);
            }
        });
        section(ui, "Speeds");
        ui_kit::inset(ui, Tone::Neutral, |ui| {
            for (k, label, kind) in &FIELDS[6..] {
                self.surf_field(ui, k, label, *kind, unit, u, &check);
            }
        });
        section(ui, "Path");
        ui_kit::inset(ui, Tone::Neutral, |ui| {
            let mut pick = |ui: &mut egui::Ui, label: &str, key: &str, opts: &[(&str, &str)]| {
                form_row(ui, label, |ui| {
                    let mut cur = self.surf[key].as_str().unwrap_or("").to_string();
                    let opts: Vec<(String, &str)> = opts.iter().map(|(v, t)| (v.to_string(), *t)).collect();
                    if ui_kit::segmented(ui, &mut cur, &opts) {
                        self.surf[key] = json!(cur);
                    }
                });
            };
            pick(ui, "Pattern", "pattern", &[("zigzag", "Zigzag"), ("spiral", "Spiral")]);
            pick(ui, "Start point", "start", &[("lower_left", "Lower-left corner"), ("center", "Centre")]);
            pick(ui, "Passes along", "direction", &[("x", "X"), ("y", "Y")]);
            form_row(ui, "Coolant", |ui| {
                for (k, text) in [("flood", "Flood"), ("mist", "Mist")] {
                    let mut on = self.surf[k].as_bool().unwrap_or(false);
                    if ui.checkbox(&mut on, text).changed() {
                        self.surf[k] = json!(on);
                    }
                }
            });
            let mut here = self.surf["from_current"].as_bool().unwrap_or(false);
            if ui.checkbox(&mut here, "Start at the current position (not at work zero)").changed() {
                self.surf["from_current"] = json!(here);
            }
        });

        let fields_ok = if check.errors.is_empty() { Gate::open() } else { Gate::closed("Fix the fields marked with ! first") };
        let load = super::job::load_gate(Some(m));
        let make = if !fields_ok.allowed() { fields_ok.clone() } else { load };
        ui.add_space(space::S);
        ui.horizontal(|ui| {
            if gated_btn(ui, "Preview", &fields_ok).clicked() {
                let mut a = self.surf.clone();
                a["load"] = json!(false);
                self.be.fetch("surf_preview", "surfacing_generate", a);
            }
            ui.add_space(space::M);
            if make.explain(tone_btn(ui, "Make and load", Tone::Primary, make.allowed())).clicked() {
                let mut a = self.surf.clone();
                a["load"] = json!(true);
                self.surf_ghost = None;
                self.be.shared.lock().unwrap().slots.remove("surf_preview");
                self.be.call_toast("surfacing_generate", a, "Surfacing program loaded. Check it, then press Run.");
            }
        });
        self.surf_preview_info(ui);
        ui_kit::about(
            ui,
            "surfacing",
            "Zero X and Y where the start point should be (or tick Start at the current position) and Z on the stock top. Depth is how much comes off in total; Step down is how much each pass takes. Step over is the share of the bit that each pass overlaps the next.",
        );
    }

    /// One number field: value in display units, an error (blocks Make) or a
    /// warning under it.
    #[allow(clippy::too_many_arguments)]
    fn surf_field(&mut self, ui: &mut egui::Ui, k: &str, label: &str, kind: Kind, unit: f64, u: &str, check: &SurfCheck) {
        let stored = self.surf[k].as_f64().unwrap_or(0.0);
        let (scale, suffix, speed, decimals) = match kind {
            Kind::Length => (unit, format!(" {u}"), 0.05 / unit, if unit > 1.0 { 4 } else { 2 }),
            Kind::Feed => (unit, format!(" {u}/min"), 10.0 / unit, if unit > 1.0 { 1 } else { 0 }),
            Kind::Rpm => (1.0, " rpm".to_string(), 100.0, 0),
            Kind::Percent => (0.01, " %".to_string(), 1.0, 0),
            Kind::Seconds => (1.0, " s".to_string(), 0.1, 1),
        };
        let error = check.error(k);
        super::prefs::field_id(ui, label, |ui, l| {
            let mut v = stored / scale;
            let mut dv = egui::DragValue::new(&mut v).speed(speed).range(0.0..=MAX_VALUE).max_decimals(decimals).suffix(suffix);
            if kind == Kind::Percent {
                dv = dv.range(0.0..=100.0);
            }
            let r = ui.scope(|ui| {
                if error.is_some() {
                    let w = &mut ui.visuals_mut().widgets;
                    for s in [&mut w.inactive, &mut w.hovered, &mut w.active] {
                        s.bg_stroke = egui::Stroke::new(1.5, T.err);
                    }
                }
                ui.add(dv).labelled_by(l)
            });
            if r.inner.changed() {
                self.surf[k] = json!(v * scale);
            }
        });
        if let Some(e) = error {
            ui_kit::field_error(ui, &format!("{label}: {e}"));
        } else if let Some(w) = check.warning(k) {
            ui_kit::field_warning(ui, w);
        }
    }

    /// After Preview: line count, Copy G-code and the code itself behind a
    /// header; the toolpath is drawn as a ghost in the 3D view.
    fn surf_preview_info(&mut self, ui: &mut egui::Ui) {
        let got = self.be.shared.lock().unwrap().slots.get("surf_preview").cloned();
        let Some(code) = got.as_ref().and_then(|p| p["gcode"].as_str()).map(String::from) else {
            self.surf_ghost = None;
            return;
        };
        if self.surf_ghost.as_ref().is_none_or(|(c, _)| *c != code) {
            let a = analyze(&code, &AnalyzeOptions { keep_segments: true, ..Default::default() });
            self.surf_ghost = Some((code.clone(), Arc::new(a.segments)));
        }
        let lines = code.lines().count();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("{lines} lines")).small().strong());
            ui_kit::help(ui, "· drawn in the 3D view");
            if ui_kit::btn_sm(ui, "Copy G-code", true).clicked() {
                ui.ctx().copy_text(code.clone());
            }
            if ui_kit::btn_sm(ui, "Clear preview", true).clicked() {
                self.be.shared.lock().unwrap().slots.remove("surf_preview");
                self.surf_ghost = None;
            }
        });
        egui::CollapsingHeader::new(RichText::new("G-code").small()).id_salt("surf_code_header").show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("surf_code").max_height(140.0).show(ui, |ui| {
                ui.label(RichText::new(&code).monospace());
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn surf() -> Value {
        json!({ "width": 200.0, "length": 150.0, "depth": 1.0, "stepdown": 1.0, "bit_diameter": 25.4, "stepover": 0.4, "feed": 2000.0, "rpm": 18000.0, "safe_z": 5.0, "spindle_dwell": 3.0 })
    }

    #[test]
    fn defaults_pass() {
        assert_eq!(check_surfacing(&surf(), Some(24000.0), "mm"), SurfCheck::default());
    }

    #[test]
    fn zero_and_out_of_range_values_are_errors() {
        let mut v = surf();
        v["stepdown"] = json!(0.0);
        v["stepover"] = json!(1.5);
        v["spindle_dwell"] = json!(0.0);
        let c = check_surfacing(&v, None, "mm");
        assert_eq!(c.error("stepdown"), Some("At least 0.01 mm"));
        assert_eq!(c.error("stepover"), Some("At most 100 % of the bit"));
        assert_eq!(c.error("spindle_dwell"), None, "no wait is fine");
    }

    #[test]
    fn rpm_above_the_maximum_and_deep_steps_warn() {
        let mut v = surf();
        v["rpm"] = json!(30000.0);
        v["stepdown"] = json!(2.0);
        let c = check_surfacing(&v, Some(24000.0), "mm");
        assert!(c.errors.is_empty());
        assert!(c.warning("rpm").unwrap().contains("$30 = 24000 rpm"));
        assert!(c.warning("stepdown").is_some());
        // $30 unknown or 0: no rpm warning.
        assert!(check_surfacing(&v, Some(0.0), "mm").warning("rpm").is_none());
    }
}
