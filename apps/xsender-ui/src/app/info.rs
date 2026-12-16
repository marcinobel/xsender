//! Info tab: what the controller reports about itself, its active modes and
//! input pins, plus controller actions (full report, sleep, reboot, motor lock).

use crate::ui_kit::{self, badge, Choice, Confirm};
use super::{btn, gate, App};
use crate::theme::Tone;
use crate::theme::{section, space, ty, T};
use egui::{vec2, RichText};
use serde_json::{json, Value};
use xsender_core::state::{ConnState, MachineState};

/// Plain names for the active G-code modes in a `$G` line.
pub fn modal_groups(modal: &str) -> Vec<(&'static str, String)> {
    let mut out: Vec<(&'static str, String)> = Vec::new();
    let mut put = |k: &'static str, v: String| {
        if let Some(e) = out.iter_mut().find(|e| e.0 == k) {
            e.1 = format!("{}, {v}", e.1);
        } else {
            out.push((k, v));
        }
    };
    for w in modal.split_whitespace() {
        let v = match w {
            "G0" => ("Motion", "G0 rapid".to_string()),
            "G1" => ("Motion", "G1 linear".into()),
            "G2" => ("Motion", "G2 arc CW".into()),
            "G3" => ("Motion", "G3 arc CCW".into()),
            "G38.2" | "G38.3" | "G38.4" | "G38.5" => ("Motion", format!("{w} probe")),
            "G80" => ("Motion", "G80 none".into()),
            "G54" | "G55" | "G56" | "G57" | "G58" | "G59" | "G59.1" | "G59.2" | "G59.3" => ("Work offset", w.to_string()),
            "G17" => ("Plane", "G17 XY".into()),
            "G18" => ("Plane", "G18 XZ".into()),
            "G19" => ("Plane", "G19 YZ".into()),
            "G20" => ("Units", "G20 inch – not supported, send G21".into()),
            "G21" => ("Units", "G21 mm".into()),
            "G90" => ("Distance", "G90 absolute".into()),
            "G91" => ("Distance", "G91 relative".into()),
            "G93" => ("Feed mode", "G93 inverse time".into()),
            "G94" => ("Feed mode", "G94 per minute".into()),
            "M3" => ("Spindle", "M3 on CW".into()),
            "M4" => ("Spindle", "M4 on CCW".into()),
            "M5" => ("Spindle", "M5 off".into()),
            "M7" => ("Coolant", "M7 mist".into()),
            "M8" => ("Coolant", "M8 flood".into()),
            "M9" => ("Coolant", "M9 off".into()),
            w if w.starts_with('T') => ("Tool", w.to_string()),
            w if w.starts_with('F') => ("Feed", w[1..].to_string()),
            w if w.starts_with('S') => ("Speed", w[1..].trim_end_matches('.').to_string()),
            _ => continue,
        };
        put(v.0, v.1);
    }
    out
}

/// Input pins shown as lights, with their status-report letters.
pub const PINS: &[(&str, char)] = &[
    ("X limit", 'X'),
    ("Y limit", 'Y'),
    ("Z limit", 'Z'),
    ("A limit", 'A'),
    ("Probe", 'P'),
    ("Tool setter", 'T'),
    ("Door", 'D'),
    ("Hold", 'H'),
    ("Reset", 'R'),
    ("Start", 'S'),
];

impl App {
    pub(super) fn tab_info(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        if self.info_pages(ui) {
            return;
        }
        self.tips_panel(ui, m);
        let connected = m.connection.state == ConnState::Connected;
        section(ui, "Active modes");
        let modal = m.modal.clone().unwrap_or_default();
        egui::Grid::new("modal_info").num_columns(2).spacing(vec2(space::M, space::XS)).show(ui, |ui| {
            for (k, v) in modal_groups(&modal).into_iter().filter(|g| g.0 != "Tool") {
                ui.label(RichText::new(k).small().color(T.dim));
                ui.label(RichText::new(v).text_style(ty::mono_small()));
                ui.end_row();
            }
            let tool = m.status.tool.map(|t| format!("T{t}")).or_else(|| modal.split_whitespace().find(|w| w.starts_with('T')).map(String::from));
            ui.label(RichText::new("Current tool").small().color(T.dim));
            ui.label(RichText::new(tool.unwrap_or_else(|| "–".into())).text_style(ty::mono_small()).strong());
            ui.end_row();
        });

        section(ui, "Input pins");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = space::XS;
            for (name, letter) in PINS {
                let on = m.status.pins.contains(*letter);
                let c = if on { T.warn } else { T.dim.gamma_multiply(0.6) };
                badge(ui, name, c);
                if on {
                    ui.label(RichText::new("on").small().color(T.warn));
                }
            }
        });

        section(ui, "Controller");
        let c = &m.connection;
        egui::Grid::new("ctl_info").num_columns(2).spacing(vec2(space::M, space::XS)).show(ui, |ui| {
            let kv = |ui: &mut egui::Ui, k: &str, v: String| {
                ui.label(RichText::new(k).small().color(T.dim));
                ui.label(RichText::new(v).text_style(ty::mono_small()));
                ui.end_row();
            };
            let fw = c.firmware.map(|f| format!("{f:?}")).unwrap_or_else(|| "unknown".into());
            if let Some(name) = &c.machine {
                kv(ui, "Machine", name.clone());
            }
            kv(ui, "Firmware", format!("{fw} {}{}", c.version.clone().unwrap_or_default(), if c.firmware_assumed { " (assumed)" } else { "" }));
            if let Some(v) = &c.vendor_firmware {
                kv(ui, "Board firmware", v.clone());
            }
            kv(ui, "Axes", m.axis_letters());
            kv(ui, "Options", c.options.clone().unwrap_or_default());
            kv(ui, "RX buffer", c.rx_buffer.map(|b| b.to_string()).unwrap_or_default());
            kv(ui, "Homed", if m.status.homed { "yes".into() } else { "no".into() });
            for (k, v) in &m.offsets {
                kv(ui, k, format!("{:.3} {:.3} {:.3}", v[0], v[1], v[2]));
            }
        });
        self.machine_setup(ui);
        ui.horizontal_wrapped(|ui| {
            if btn(ui, "Full report", connected) {
                self.be.fetch("status_full", "status_full", json!({}));
            }
            // Both drop the motors and lose the position: never during a
            // job or a move, and only after a confirm.
            let quiet = gate::machine_quiet(m);
            if super::control::gated_btn(ui, "Sleep", &quiet).clicked() {
                self.confirm_power = Some("sleep");
            }
            let hal = c.firmware == Some(xsender_core::protocol::Firmware::GrblHal);
            let reboot = if hal { quiet.clone() } else { gate::Gate::closed("Only grblHAL boards can be restarted from here") };
            if super::control::gated_btn(ui, "Reboot", &reboot).on_hover_text("Restart the controller ($REBOOT, grblHAL)").clicked() {
                self.confirm_power = Some("reboot");
            }
        });
        // The motor hold is a machine setting; it lives in Settings › Machine.
        let locked = m.settings.get(&1).map(|v| v == "255").unwrap_or(false);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(if locked { "Motors stay powered when idle" } else { "Motors power down when idle" }).small().color(T.dim));
            let r = crate::ui_kit::btn_sm(ui, "Motor settings…", true);
            if crate::ui_kit::tip(r, "Settings › Machine: Keep motors powered when idle").clicked() {
                self.switch_tab(super::Tab::Settings);
                if self.tab == super::Tab::Settings {
                    self.settings_search.clear();
                    self.go_settings_page("Machine");
                }
            }
        });
        let full_slot = self.be.shared.lock().unwrap().slots.get("status_full").cloned();
        if let Some(full) = full_slot.filter(|v: &Value| v.is_object()) {
            ui.label(RichText::new(format!("Last full report: {} · buffer {:?}", full["state"].as_str().unwrap_or(""), full["buffer"])).small().color(T.dim));
        }

        if let Some(a) = &m.alarm {
            section(ui, "Alarm");
            ui.label(RichText::new(format!("{} – {}", a.code, a.title)).color(T.err));
            ui.label(RichText::new(&a.help).small());
        }
        let file = self.be.shared.lock().unwrap().status.as_ref().map(|s| s["file"]["info"].clone()).unwrap_or(Value::Null);
        for (k, title) in [("invalid_lines", "Lines the controller may reject"), ("unsupported", "Unsupported commands"), ("machine_moves", "Moves in machine coordinates")] {
            if let Some(a) = file[k].as_array().filter(|a| !a.is_empty()) {
                section(ui, title);
                for n in a.iter().take(30) {
                    ui.label(RichText::new(format!("line {}: {}", n["line"], n["text"].as_str().unwrap_or(""))).text_style(ty::mono_small()));
                }
            }
        }
    }
}

impl App {
    /// "Put the controller to sleep?" / "Restart the controller?" – asked
    /// before either is sent, and checked again on the answer. Keep is
    /// focused.
    pub(super) fn power_modal(&mut self, ctx: &egui::Context, m: &Option<MachineState>) {
        let Some(what) = self.confirm_power else { return };
        let Some(m) = m.as_ref().filter(|m| gate::machine_quiet(m).allowed()) else {
            // A job started or the link dropped: drop the question.
            self.confirm_power = None;
            return;
        };
        let (title, body, safe, risky, op, done) = if what == "reboot" {
            ("Restart the controller?", "The controller restarts ($REBOOT). The machine position is lost: home again before the next job.", "Don't restart", "Yes, restart", "reboot", "Reboot sent")
        } else {
            ("Put the controller to sleep?", "The motors and the spindle switch off ($SLP). The machine position is lost: reset and home before the next job.", "Stay awake", "Yes, sleep", "sleep", "Sleep sent")
        };
        let c = Confirm { id: "power", title, body, safe, risky, risky_tone: Tone::Danger };
        match ui_kit::confirm_modal(ctx, &c) {
            Choice::Open => {}
            Choice::Safe => self.confirm_power = None,
            Choice::Risky => {
                self.confirm_power = None;
                if gate::machine_quiet(m).allowed() {
                    self.be.call_toast(op, json!({}), done);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modal_line_reads_in_plain_words() {
        let g = modal_groups("G0 G55 G17 G21 G90 G94 G40 G49 G98 G50 M3 M8 T2 F500 S12000.");
        let get = |k: &str| g.iter().find(|e| e.0 == k).map(|e| e.1.clone()).unwrap_or_default();
        assert_eq!(get("Work offset"), "G55");
        assert_eq!(get("Plane"), "G17 XY");
        assert_eq!(get("Units"), "G21 mm");
        assert_eq!(get("Distance"), "G90 absolute");
        assert_eq!(get("Feed mode"), "G94 per minute");
        assert_eq!(get("Spindle"), "M3 on CW");
        assert_eq!(get("Coolant"), "M8 flood");
        assert_eq!(get("Tool"), "T2");
        assert_eq!(get("Speed"), "12000");
    }
}
