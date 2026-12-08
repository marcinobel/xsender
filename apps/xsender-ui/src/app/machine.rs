//! Settings > Machine: machine profiles (generic and TwoTrees models).

use super::{btn, App};
use crate::theme::{section, T};
use egui::RichText;
use serde_json::json;
use xsender_core::state::{ConnState, MachineState};

impl App {
    pub(super) fn settings_machine(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let cfg = self.cfg();
        let current = cfg["machine_profile"].as_str().unwrap_or("generic").to_string();
        let profiles = xsender_core::profiles::all();
        let idle = m.connection.state == ConnState::Connected && m.status.state == "Idle";
        let rotary_on = cfg["rotary"]["enabled"].as_bool().unwrap_or(false);
        let travel = match (m.setting_f64(130), m.setting_f64(131), m.setting_f64(132)) {
            (Some(x), Some(y), Some(z)) => Some([x, y, z]),
            _ => None,
        };
        let suggested = xsender_core::profiles::suggest(travel);

        section(ui, "Machine profile");
        if let Some(s) = suggested.filter(|s| *s != current) {
            let name = profiles.iter().find(|p| p.id == s).map(|p| p.name).unwrap_or(s);
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("The machine's travel matches the {name}.")).small().color(T.warn));
                if btn(ui, &format!("Use {name}"), !rotary_on) {
                    self.be.call_toast("machine_profile_set", json!({ "id": s }), "Machine profile set");
                }
            });
        }
        for p in &profiles {
            let sel = p.id == current;
            let r = ui.add_enabled(!rotary_on, egui::Button::selectable(sel, p.name));
            if r.clicked() && !sel {
                self.be.call_toast("machine_profile_set", json!({ "id": p.id }), "Machine profile set");
                self.profile_confirm = false;
            }
        }
        if rotary_on {
            ui.label(RichText::new("Turn rotary mode off to change the profile.").small().color(T.dim));
        }
        let Some(p) = profiles.iter().find(|p| p.id == current) else { return };
        section(ui, p.name);
        ui.label(RichText::new(p.controller).small());
        if let Some(t) = p.travel {
            ui.label(RichText::new(format!("Work area: X {} × Y {} × Z {} mm", t[0], t[1], t[2])).small());
        }
        ui.label(RichText::new(p.notes).small().color(T.dim));
        if let Some(r) = &p.rotary {
            let port = match r.port {
                xsender_core::config::RotaryPort::AAxis => "A axis",
                xsender_core::config::RotaryPort::YPort => "Y port",
                xsender_core::config::RotaryPort::Auto => "Auto",
            };
            ui.label(RichText::new(format!("Rotary: {port}, {} steps/°{}", r.resolution, if r.resolution_estimated { " (estimate: check with a 360° turn)" } else { "" })).small());
            ui.label(RichText::new(r.note).small().color(T.dim));
        }
        if !p.settings.is_empty() {
            let list = p.settings.iter().map(|(k, v)| format!("${k}={v}")).collect::<Vec<_>>().join("  ");
            ui.label(RichText::new(format!("Firmware values: {list}")).small().monospace());
            if !self.profile_confirm {
                if btn(ui, "Write these firmware values…", idle) {
                    self.profile_confirm = true;
                }
            } else {
                ui.label(RichText::new("This changes the machine's firmware settings. The old values show in the console reply.").small().color(T.warn));
                ui.horizontal(|ui| {
                    if btn(ui, "Write now", idle) {
                        self.be.call_toast("machine_profile_set", json!({ "id": p.id, "apply_settings": true }), "Firmware values written");
                        self.profile_confirm = false;
                    }
                    if btn(ui, "Cancel", true) {
                        self.profile_confirm = false;
                    }
                });
            }
        }
    }
}
