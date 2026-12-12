//! Settings > Machine: machine profiles (generic and TwoTrees models), the
//! motor hold, safe height and whether the Rotary page shows.

use super::prefs::field_id;
use super::{gate, App};
use crate::theme::{space, Tone, T};
use crate::ui_kit;
use egui::{vec2, RichText};
use serde_json::json;
use xsender_core::state::MachineState;

impl App {
    pub(super) fn settings_machine(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let cfg = self.cfg();
        let current = cfg["machine_profile"].as_str().unwrap_or("generic").to_string();
        let profiles = xsender_core::profiles::all();
        // Firmware writes need a quiet machine: not during a paused job
        // either, where the controller reads Idle but the rest of the job
        // would run with the new steps and rates.
        let write = gate::machine_quiet(m);
        let rotary_on = cfg["rotary"]["enabled"].as_bool().unwrap_or(false);
        let suggested = xsender_core::profiles::suggest_for(m);

        self.settings_group(ui, "Machine profile", |me, ui| {
            if !me.row_shown(ui, "Machine profile") {
                return;
            }
            if let Some((s, by)) = suggested.filter(|s| s.0 != current) {
                let name = profiles.iter().find(|p| p.id == s).map(|p| p.name).unwrap_or(s);
                let why = match by {
                    xsender_core::profiles::SuggestedBy::Name => format!("The board says it is a {name}."),
                    xsender_core::profiles::SuggestedBy::Travel => format!("The machine's travel matches the {name}."),
                };
                ui.label(RichText::new(why).small().color(T.warn));
                if super::btn(ui, &format!("Use {name}"), !rotary_on) {
                    me.be.call_toast("machine_profile_set", json!({ "id": s }), "Machine profile set");
                }
            }
            for p in &profiles {
                let sel = p.id == current;
                let r = ui_kit::choice_btn(ui, sel, p.name, !rotary_on, egui::vec2(0.0, crate::theme::layout::current().small_h));
                if r.clicked() && !sel {
                    me.be.call_toast("machine_profile_set", json!({ "id": p.id }), "Machine profile set");
                    me.profile_confirm = false;
                }
            }
            if rotary_on {
                ui_kit::help(ui, "Turn rotary mode off to change the profile.");
            }
        });
        if !self.searching()
            && let Some(p) = profiles.iter().find(|p| p.id == current)
        {
            self.profile_details(ui, p, &write);
        }

        self.settings_group(ui, "Motors and moves", |me, ui| {
            if me.row_shown(ui, "Keep motors powered when idle") {
                let locked = m.settings.get(&1).map(|v| v == "255").unwrap_or(false);
                let mut lock = locked;
                // Changing $1 mid-job or mid-move would change how the motors hold.
                let free = gate::machine_free(m);
                let r = ui.add_enabled(free.allowed(), egui::Checkbox::new(&mut lock, "Keep motors powered when idle"));
                if free.explain(r).on_hover_text("Sets $1=255 so the motors hold position; untick to restore the idle delay").changed() {
                    me.be.call("steppers_lock", json!({ "enabled": lock }));
                }
            }
            if me.row_shown(ui, "Safe height") && cfg.is_object() {
                field_id(ui, "Safe height", |ui, l| {
                    let mut h = cfg["safe_height"].as_f64().unwrap_or(5.0);
                    let r = ui.add(egui::DragValue::new(&mut h).range(0.0..=200.0).speed(0.5).suffix(" mm")).labelled_by(l);
                    if ui_kit::tip(r, "How far below the top of Z travel moves like Park and Go to travel. 0 = the very top").changed() {
                        me.cfg_set(json!({ "safe_height": h }));
                    }
                    ui.label(RichText::new("below Z top").small().color(T.dim));
                });
            }
        });
        self.settings_group(ui, "Rotary", |me, ui| {
            if !me.row_shown(ui, "Show the Rotary page in Tools") || !cfg.is_object() {
                return;
            }
            let mut rot_tab = cfg["rotary"]["show_tab"].as_bool().unwrap_or(false);
            if ui.checkbox(&mut rot_tab, "Show the Rotary page in Tools").on_hover_text("Rotary mode, rotary settings and the rotary Z probe. The page also shows when the profile has a rotary or the loaded program turns A. Default: off").changed() {
                me.set_rotary_shown(rot_tab);
            }
        });
    }

    /// Shows or hides the Rotary page; hiding it leaves rotary mode (like
    /// gSender).
    /// Hiding it while rotary mode is on needs the mode off first, which is
    /// a machine change: refused with the reason when the machine is not
    /// free, so the page never hides with rotary still on.
    pub(super) fn set_rotary_shown(&mut self, show: bool) {
        let on = self.cfg()["rotary"]["enabled"].as_bool().unwrap_or(false);
        if !show && on {
            let g = self.frame_machine.as_ref().map(super::gate::machine_free).unwrap_or_else(|| super::gate::Gate::closed("Connect a machine first"));
            if !g.allowed() {
                self.be.shared.lock().unwrap().toast(format!("Rotary mode is on and cannot be turned off now: {}", g.reason()), true);
                return;
            }
            self.be.call_toast("rotary_mode", json!({ "on": false }), "Rotary mode off");
        }
        self.cfg_set(json!({ "rotary": { "show_tab": show } }));
    }

    /// The chosen profile: work area, rotary, notes and the firmware values
    /// it can write (after a confirm).
    fn profile_details(&mut self, ui: &mut egui::Ui, p: &xsender_core::profiles::MachineProfile, write: &gate::Gate) {
        crate::theme::section(ui, p.name);
        ui_kit::inset(ui, Tone::Neutral, |ui| {
            ui.label(RichText::new(p.controller).small());
            if let Some(t) = p.travel {
                ui.label(RichText::new(format!("Work area: X {} × Y {} × Z {} mm", t[0], t[1], t[2])).small());
            }
            if let Some(r) = &p.rotary {
                let port = match r.port {
                    xsender_core::config::RotaryPort::AAxis => "A axis",
                    xsender_core::config::RotaryPort::YPort => "Y port",
                    xsender_core::config::RotaryPort::Auto => "Auto",
                };
                ui.label(RichText::new(format!("Rotary: {port}, {} steps/°{}", r.resolution, if r.resolution_estimated { " (estimate: check with a 360° turn)" } else { "" })).small());
            }
            if !p.settings.is_empty() {
                ui.add_space(space::XS);
                ui.label(RichText::new("Firmware values").small().color(T.dim));
                // Two columns of "$100=…" in mono, so the list scans quickly.
                egui::Grid::new("profile_values").num_columns(2).spacing(vec2(space::L, space::XXS)).show(ui, |ui| {
                    for (i, (k, v)) in p.settings.iter().enumerate() {
                        ui.label(RichText::new(format!("${k}={v}")).monospace());
                        if i % 2 == 1 {
                            ui.end_row();
                        }
                    }
                });
                if !self.profile_confirm {
                    if super::control::gated_btn(ui, "Write these firmware values…", write).clicked() {
                        self.profile_confirm = true;
                    }
                    if !write.allowed() {
                        ui_kit::off_line(ui, "Writing firmware values is off", write.reason());
                    }
                } else {
                    ui_kit::inset(ui, Tone::Warn, |ui| {
                        ui.label(RichText::new("This changes the machine's firmware settings. The old values show in the console reply.").small().color(T.text));
                        ui.horizontal(|ui| {
                            if super::btn(ui, "Cancel", true) {
                                self.profile_confirm = false;
                            }
                            ui.add_space(space::M);
                            if super::control::gated_btn(ui, "Write now", write).clicked() {
                                self.be.call_toast("machine_profile_set", json!({ "id": p.id, "apply_settings": true }), "Firmware values written");
                                self.profile_confirm = false;
                            }
                        });
                    });
                }
            }
        });
        if let Some(r) = &p.rotary {
            ui_kit::about(ui, "this rotary", r.note);
        }
        ui_kit::about(ui, "this machine", p.notes);
    }
}
