//! Display: light or dark look, size, motion, ask before close, keep the
//! screen awake, screen-reader announcements and the tips panel.

use super::{btn, App};
use crate::theme::{section, T};
use egui::RichText;
use serde_json::{json, Value};
use xsender_core::state::{ConnState, JobState, MachineState};

/// Program card width when the panels stack: the 3D view keeps the rest.
pub fn narrow_program_width(full: egui::Rect) -> f32 {
    (full.width() * 0.5).clamp(300.0, 420.0)
}

/// How the two side panels sit.
pub fn narrow(cfg: &Value, full: egui::Rect) -> bool {
    match cfg["ui_layout"].as_str().unwrap_or("auto") {
        "narrow" => true,
        "wide" => false,
        _ => full.width() < 900.0 || full.height() > full.width() * 1.1,
    }
}

#[derive(Default)]
pub struct Display {
    applied: Option<(bool, u32, bool)>,
    pub close_ask: bool,
    pub close_ok: bool,
    awake: Option<std::process::Child>,
    awake_on: bool,
}

fn job_active(m: &Option<MachineState>) -> bool {
    m.as_ref().is_some_and(|m| matches!(m.job.state, JobState::Running | JobState::Paused))
}

/// Text for the screen reader: machine state and job progress in steps.
pub fn announcement(m: &MachineState, step: u32) -> String {
    let st = match &m.alarm {
        Some(a) if m.status.state == "Alarm" => format!("Alarm {}: {}", a.code, a.title),
        _ => format!("Machine {}", m.status.state),
    };
    if step == 0 || !matches!(m.job.state, JobState::Running | JobState::Paused) {
        return st;
    }
    let pct = (m.job.current_line * 100 / m.job.total_lines.max(1)) as u32;
    format!("{st}. Job {}% done", pct / step * step)
}

/// Tips that fit the machine's state right now.
pub fn tips(m: &MachineState, status: &Option<Value>, light_level_off: bool) -> Vec<&'static str> {
    let mut t = Vec::new();
    let connected = m.connection.state == ConnState::Connected;
    if !connected {
        t.push("Not connected. Pick Network or USB at the top, then Connect. No machine? Run `xsender sim` and connect to 127.0.0.1:23000.");
    }
    match m.status.state.as_str() {
        "Alarm" if m.alarm.as_ref().is_some_and(|a| a.code == 11) => t.push("The machine must home first. Press Home and keep clear."),
        "Alarm" if m.alarm.as_ref().is_some_and(|a| a.code == 1 || a.code == 2) => {
            t.push("A limit was hit. Unlock, then jog away from the limit slowly before you do anything else.")
        }
        "Alarm" => t.push("Read the alarm text at the top. Unlock clears it once the cause is fixed."),
        "Door" => t.push("The safety door is open. Close it, then press Resume."),
        "Hold" | "Hold:0" | "Hold:1" => t.push("The machine is on hold. Resume goes on; Reset stops."),
        _ => {}
    }
    let file = status.as_ref().map(|s| s["file"].clone()).unwrap_or(Value::Null);
    if file.is_null() || file["name"].is_null() {
        t.push("No program loaded. Open a file in the program card, or drop one on the window.");
    } else if light_level_off {
        t.push("The 3D view is off for this file (lightweight mode). Switch it on in Settings → xsender → 3D view.");
    }
    if connected && m.status.state == "Idle" && !m.status.homed {
        t.push("The machine is not homed. Positions and limits are only right after homing.");
    }
    if t.is_empty() {
        t.push("All good. Shortcuts are listed in Settings → Keyboard.");
    }
    t
}

impl App {
    /// Applies the display settings and the guards each frame.
    pub(super) fn display_tick(&mut self, ctx: &egui::Context, m: &Option<MachineState>) {
        let c = self.cfg();
        let light = c["ui_light"].as_bool().unwrap_or(false);
        let scale = (c["ui_scale"].as_f64().unwrap_or(1.0).clamp(0.75, 2.0) * 100.0).round() as u32;
        let still = c["reduce_motion"].as_bool().unwrap_or(false);
        if self.display.applied != Some((light, scale, still)) {
            self.display.applied = Some((light, scale, still));
            crate::theme::set_light(ctx, light);
            ctx.set_zoom_factor(scale as f32 / 100.0);
            ctx.all_styles_mut(|s| s.animation_time = if still { 0.0 } else { 1.0 / 12.0 });
        }

        // Keep the screen awake while a job runs.
        let want = c["keep_awake"].as_bool().unwrap_or(true) && job_active(m);
        if want != self.display.awake_on {
            self.display.awake_on = want;
            if self.be.is_offline() {
                self.be.shared.lock().unwrap().slots.insert("awake".into(), json!(want));
            } else if want {
                self.display.awake = keep_awake_process();
            } else if let Some(mut p) = self.display.awake.take() {
                let _ = p.kill();
                let _ = p.wait();
            }
        }

        // Ask before the window closes.
        if ctx.input(|i| i.viewport().close_requested()) && !self.display.close_ok {
            if c["ask_on_exit"].as_bool().unwrap_or(true) || job_active(m) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.display.close_ask = true;
            }
        }
        if self.display.close_ask {
            egui::Modal::new(egui::Id::unique("close_ask")).show(ctx, |ui| {
                ui.label(RichText::new("Close xsender?").heading());
                if job_active(m) {
                    ui.label("A job is running. The daemon keeps running it after the window closes; open xsender again to watch it.");
                }
                ui.horizontal(|ui| {
                    if btn(ui, "Yes, close", true) {
                        self.display.close_ask = false;
                        self.display.close_ok = true;
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if btn(ui, "Keep open", true) {
                        self.display.close_ask = false;
                    }
                });
            });
        }

        // Screen reader: a polite live region with state and progress.
        if let Some(m) = m.as_ref() {
            let text = announcement(m, c["announce_step"].as_u64().unwrap_or(10) as u32);
            egui::Area::new(egui::Id::unique("announce")).fixed_pos(egui::pos2(-100.0, -100.0)).show(ctx, |ui| {
                let r = ui.allocate_response(egui::Vec2::ZERO, egui::Sense::hover());
                let t = text.clone();
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, t.clone()));
                ctx.accesskit_node_builder(r.id, |n| n.set_live(egui::accesskit::Live::Polite));
            });
        }
    }

    pub(super) fn display_settings(&mut self, ui: &mut egui::Ui, c: &Value) {
        section(ui, "Display");
        ui.horizontal(|ui| {
            ui.label("Look");
            let light = c["ui_light"].as_bool().unwrap_or(false);
            for (v, t) in [(false, "Dark"), (true, "Light")] {
                if ui.selectable_label(light == v, t).on_hover_text("Colours of the whole window. Default: Dark").clicked() {
                    self.cfg_set(json!({ "ui_light": v }));
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Size");
            let scale = c["ui_scale"].as_f64().unwrap_or(1.0);
            for v in [0.85, 1.0, 1.15, 1.3, 1.5] {
                let r = ui.selectable_label((scale - v).abs() < 0.01, format!("{:.0}%", v * 100.0)).on_hover_text("Makes text and controls bigger or smaller. Default: 100%");
                if r.clicked() {
                    self.cfg_set(json!({ "ui_scale": v }));
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Layout");
            let l = c["ui_layout"].as_str().unwrap_or("auto").to_string();
            for (v, t) in [("auto", "Auto"), ("wide", "Side by side"), ("narrow", "Stacked (tablet, portrait)")] {
                if ui.selectable_label(l == v, t).on_hover_text("Auto stacks the panels when the window is narrow. Default: Auto").clicked() {
                    self.cfg_set(json!({ "ui_layout": v }));
                }
            }
        });
        for (key, text, tip, def) in [
            ("ask_on_exit", "Ask before closing the window", "A running job always asks. Default: on", true),
            ("keep_awake", "Keep the screen awake while a job runs", "Stops the computer from sleeping during a job. Default: on", true),
            ("reduce_motion", "Reduce motion", "No animations. Default: off", false),
        ] {
            let mut on = c[key].as_bool().unwrap_or(def);
            if ui.checkbox(&mut on, text).on_hover_text(tip).changed() {
                self.cfg_set(json!({ key: on }));
            }
        }
        ui.horizontal(|ui| {
            ui.label("Screen reader: announce progress every");
            let step = c["announce_step"].as_u64().unwrap_or(10);
            for (v, t) in [(0u64, "Off"), (5, "5%"), (10, "10%"), (25, "25%")] {
                if ui.selectable_label(step == v, t).on_hover_text("Default: 10%").clicked() {
                    self.cfg_set(json!({ "announce_step": v }));
                }
            }
        });
    }

    pub(super) fn tips_panel(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let (status, _) = self.snapshot();
        let off = self.view.mode() == crate::viewport::VisMode::Off;
        section(ui, "Tips");
        for t in tips(m, &status, off) {
            ui.label(RichText::new(format!("• {t}")).small().color(T.text));
        }
    }
}

/// Starts a helper that keeps the screen awake until it is stopped.
fn keep_awake_process() -> Option<std::process::Child> {
    #[cfg(target_os = "macos")]
    let c = std::process::Command::new("caffeinate").args(["-di", "-w", &std::process::id().to_string()]).spawn();
    #[cfg(target_os = "linux")]
    let c = std::process::Command::new("systemd-inhibit").args(["--what=idle:sleep", "--who=xsender", "--why=CNC job running", "sleep", "infinity"]).spawn();
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let c: std::io::Result<std::process::Child> = Err(std::io::Error::other("not supported"));
    c.ok()
}
