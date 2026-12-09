//! Spindle or laser panel, and the coolant panel, on the Control tab.

use super::control::outline_btn;
use super::{gate, App, Tab};
use crate::theme::{layout as metrics, section, space, T};
use crate::ui_kit::{self, icons::Icon, Choice, Confirm};
use egui::{vec2, RichText};
use serde_json::{json, Value};
use xsender_core::protocol::Firmware;
use xsender_core::state::{ConnState, JobState, MachineState};

/// Laser off and the spindle's main buttons.
const LASER_OFF_W: f32 = 96.0;
const SPINDLE_BTN_W: f32 = 112.0;

/// The laser mode ($32) is on.
fn laser_mode(m: &MachineState) -> bool {
    m.settings.get(&32).is_some_and(|v| v.trim() == "1")
}

impl App {
    /// Stop spindle, from the panel or the key. While a job runs the feed
    /// goes on after an M5, and a cutter that stops in the material can
    /// break, so it asks first; otherwise (and for a laser) it stops at
    /// once.
    pub(super) fn stop_spindle_request(&mut self, m: Option<&MachineState>) {
        if m.is_some_and(|m| m.job.state == JobState::Running && !laser_mode(m)) {
            self.spindle_stop_ask = true;
        } else {
            self.be.call("spindle", json!({ "state": "off" }));
        }
    }

    /// The "Stop the spindle during the job?" question; "Keep it on" has the
    /// focus. It goes away by itself once the job no longer runs.
    pub(super) fn spindle_stop_modal(&mut self, ctx: &egui::Context, m: &Option<MachineState>) {
        if !self.spindle_stop_ask {
            return;
        }
        if !m.as_ref().is_some_and(|m| m.job.state == JobState::Running) {
            self.spindle_stop_ask = false;
            return;
        }
        let c = Confirm {
            id: "spindle_stop",
            title: "Stop the spindle while the job runs?",
            body: "The job keeps feeding after the spindle stops, and a cutter that stops in the material can break. To stop safely, press Hold first, then stop the spindle.",
            safe: "Keep it on",
            risky: "Stop spindle",
            risky_tone: crate::theme::Tone::Danger,
        };
        match ui_kit::confirm_modal(ctx, &c) {
            Choice::Open => {}
            Choice::Safe => self.spindle_stop_ask = false,
            Choice::Risky => {
                self.spindle_stop_ask = false;
                self.be.call("spindle", json!({ "state": "off" }));
            }
        }
    }

    pub(super) fn spindle_panel(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let cfg = self.cfg();
        if !cfg["show_spindle"].as_bool().unwrap_or(true) {
            return;
        }
        let connected = m.connection.state == ConnState::Connected;
        // Turning the spindle or laser on, or switching between them, waits
        // until the machine is free; switching it off never does.
        let free = gate::machine_free(m);
        let laser = laser_mode(m);
        let max = m.settings.get(&30).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(24000.0);
        let min = m.settings.get(&31).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(0.0);
        let a = &m.status.accessories;
        ui.horizontal(|ui| {
            section(ui, if laser { "Laser" } else { "Spindle" });
            ui.add_space(space::S);
            // Switch between spindle and laser ($32, ranges and offset
            // follow): one shared track, like every other set of options.
            let mut on = laser;
            let r = ui.add_enabled_ui(free.allowed(), |ui| ui_kit::segmented(ui, &mut on, &[(false, "Spindle"), (true, "Laser")]));
            free.explain(r.response);
            if r.inner && on != laser {
                self.be.call_toast("laser_mode", json!({ "enabled": on }), if on { "Laser mode on" } else { "Spindle mode on" });
            }
        });
        if connected && !free.allowed() {
            self.off_line_once(ui, "Spindle and laser switch is off", free.reason());
        }

        // Spindle choice on grblHAL boards with more than one.
        let job_on = matches!(m.job.state, xsender_core::state::JobState::Running | xsender_core::state::JobState::Paused);
        if connected && !job_on && m.connection.firmware == Some(Firmware::GrblHal) && !self.spindles_asked {
            self.spindles_asked = true;
            self.be.fetch("spindles", "spindles_list", json!({}));
        }
        let list = self.be.shared.lock().unwrap().slots.get("spindles").cloned().unwrap_or(Value::Null);
        if let Some(sp) = list.as_array().filter(|l| l.len() > 1) {
            let cur = sp.iter().find(|s| s["current"] == json!(true)).and_then(|s| s["name"].as_str()).unwrap_or("–").to_string();
            // Switching spindles (M104) changes the machine: only when free.
            let combo = ui.add_enabled_ui(free.allowed(), |ui| egui::ComboBox::from_label("Active spindle").selected_text(cur).show_ui(ui, |ui| {
                for s in sp {
                    let name = s["name"].as_str().unwrap_or("");
                    if ui_kit::menu_option(ui, s["current"] == json!(true), name).clicked() {
                        let n = s["number"].as_u64().unwrap_or(0);
                        self.be.call_then("spindle_select", json!({ "number": n }), None, Some(|s: &mut crate::backend::Shared, _: &Value| {
                            s.slots.remove("spindles");
                        }));
                        self.spindles_asked = false;
                    }
                }
            }));
            free.explain(combo.inner.response);
        }

        if laser {
            ui.horizontal(|ui| {
                let l = ui.label(RichText::new("Power").small().color(T.dim));
                ui.add(egui::DragValue::new(&mut self.laser_power).range(min..=max.max(min + 1.0)).speed(0.0).max_decimals(0)).labelled_by(l.id);
                let r = ui_kit::choice_btn(ui, a.spindle_cw, "Laser on", free.allowed(), vec2(0.0, metrics::current().control_h));
                if free.explain(r).clicked() {
                    self.be.call("spindle", json!({ "state": "cw", "rpm": self.laser_power }));
                }
                ui.add_space(space::M - ui.spacing().item_spacing.x);
                let r = outline_btn(ui, Some(Icon::Stop), "Laser off", "Laser off", T.err, vec2(LASER_OFF_W, metrics::current().control_h), connected);
                if ui_kit::tip(r, "Laser off (M5)").clicked() {
                    self.be.call("spindle", json!({ "state": "off" }));
                }
            });
            ui.horizontal(|ui| {
                let l = ui.label(RichText::new("Test fire for").small().color(T.dim));
                ui.add(egui::DragValue::new(&mut self.laser_secs).range(0.1..=10.0).speed(0.1).suffix(" s")).labelled_by(l.id);
                let r = ui_kit::btn_h(ui, "Test fire", free.allowed(), metrics::current().control_h);
                if free.explain(r).on_hover_text("Fires the laser at this power without moving").clicked() {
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
                let r = ui_kit::choice_btn(ui, a.spindle_cw, "CW", free.allowed(), vec2(0.0, metrics::current().control_h));
                if free.explain(r).on_hover_text("Spindle on, clockwise (M3)").clicked() {
                    self.be.call("spindle", json!({ "state": "cw", "rpm": self.rpm }));
                }
                let r = ui_kit::choice_btn(ui, a.spindle_ccw, "CCW", free.allowed(), vec2(0.0, metrics::current().control_h));
                if free.explain(r).on_hover_text("Spindle on, counter-clockwise (M4)").clicked() {
                    self.be.call("spindle", json!({ "state": "ccw", "rpm": self.rpm }));
                }
                // Off is a stop: red, and kept apart from the start buttons.
                ui.add_space(space::M - ui.spacing().item_spacing.x);
                let size = vec2(SPINDLE_BTN_W, metrics::current().control_h);
                let r = outline_btn(ui, Some(Icon::Stop), "Stop spindle", "Stop spindle", T.err, size, connected);
                if ui_kit::tip(r, "Spindle off (M5); asks first while a job runs").clicked() {
                    self.stop_spindle_request(Some(m));
                }
            });
            if m.status.spindle_rpm > 0.0 {
                ui.label(RichText::new(format!("{:.0} rpm now", m.status.spindle_rpm)).text_style(egui::TextStyle::Small).color(T.warn));
            }
        }
        self.spindle_range(ui, laser, min, max);
    }

    /// The range lives in the firmware ($31 min, $30 max): shown here, edited
    /// on Settings › Firmware.
    fn spindle_range(&mut self, ui: &mut egui::Ui, laser: bool, min: f64, max: f64) {
        ui.horizontal_wrapped(|ui| {
            let (what, unit) = if laser { ("Power range", "") } else { ("Speed range", " rpm") };
            ui.label(RichText::new(what).text_style(egui::TextStyle::Small).color(T.dim));
            ui.label(RichText::new(format!("{min:.0}–{max:.0}{unit}")).monospace());
            let r = ui.link(RichText::new("Edit in Firmware").text_style(egui::TextStyle::Small));
            if ui_kit::tip(r, "Open Settings › Firmware at $30 and $31").clicked() {
                self.panel_hidden = false;
                self.switch_tab(Tab::Settings);
                if self.tab == Tab::Settings {
                    self.settings_page = "Firmware";
                    self.settings_group = "All".into();
                    self.settings_filter = "spindle speed".into();
                }
            }
        });
    }

    pub(super) fn coolant_panel(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        if !self.cfg()["show_coolant"].as_bool().unwrap_or(true) {
            return;
        }
        let connected = m.connection.state == ConnState::Connected;
        let a = &m.status.accessories;
        section(ui, "Coolant");
        ui.horizontal(|ui| {
            // The kit's buttons: the density's height, the check mark on
            // what is on, and the shared disabled look (UX-L13).
            let size = vec2(0.0, metrics::current().small_h);
            let hint = |r: egui::Response, tip: &str| ui_kit::tip(r, if connected { tip } else { "Connect a machine first" });
            if hint(ui_kit::choice_btn(ui, a.mist, "Mist", connected, size), "Mist on (M7)").clicked() {
                self.be.call("coolant", json!({ "mist": true }));
            }
            if hint(ui_kit::choice_btn(ui, a.flood, "Flood", connected, size), "Flood on (M8)").clicked() {
                self.be.call("coolant", json!({ "flood": true }));
            }
            if hint(ui_kit::btn_sm(ui, "Coolant off", connected), "All coolant off (M9)").clicked() {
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
