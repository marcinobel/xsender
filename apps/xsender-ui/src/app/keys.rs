//! Keyboard shortcuts: maps key chords from xsender's settings to actions.

use super::control::HoldSource;
use super::{App, Tab};
use crate::keymap::{self, jog_dirs};
use crate::viewport::View;
use serde_json::json;
use xsender_core::state::MachineState;

impl App {
    /// Reads key presses for this frame and runs bound actions. Skipped while a
    /// text field has the keyboard or a new binding is being recorded.
    pub(super) fn handle_keys(&mut self, ctx: &egui::Context, m: &Option<MachineState>) {
        let cfg = self.cfg();
        if let Some(action) = self.key_capture.clone() {
            let got = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                    _ => None,
                })
            });
            if let Some((k, mods)) = got {
                if k == egui::Key::Escape && !mods.any() {
                    self.key_capture = None;
                } else {
                    let chord = keymap::format_chord(mods, k);
                    self.cfg_set(json!({ "shortcuts": { action: chord } }));
                    self.key_capture = None;
                }
            }
            return;
        }
        // Keys typed into a text box, or the Escape that leaves one, are not shortcuts.
        if ctx.egui_wants_keyboard_input() || self.typing || !cfg.is_object() {
            return;
        }
        let enabled = cfg["shortcuts_enabled"].as_bool().unwrap_or(true);
        let disabled: Vec<String> = serde_json::from_value(cfg["shortcuts_disabled"].clone()).unwrap_or_default();
        let Some(map) = cfg["shortcuts"].as_object() else { return };
        let pressed: Vec<(egui::Key, egui::Modifiers)> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } => Some((*key, *modifiers)),
                    _ => None,
                })
                .collect()
        });
        for (key, mods) in pressed {
            for (action, chord) in map {
                let Some((want, k)) = keymap::parse_chord(chord.as_str().unwrap_or("")) else { continue };
                if k != key || !keymap::matches(want, mods) {
                    continue;
                }
                // The on/off toggle itself always works.
                if action != "shortcuts_toggle" && (!enabled || disabled.contains(action)) {
                    continue;
                }
                self.run_action(action, m, Some(key));
            }
        }
    }

    /// Runs one bindable action (also used by tests and the shortcut table).
    pub fn run_action(&mut self, action: &str, m: &Option<MachineState>, key: Option<egui::Key>) {
        let connected = m.as_ref().is_some_and(|m| m.connection.state == xsender_core::state::ConnState::Connected);
        if let Some(name) = action.strip_prefix("macro:") {
            let idle = connected && m.as_ref().is_some_and(|m| m.status.state == "Idle");
            if idle {
                self.be.call("macro_run", json!({ "name": name }));
            }
            return;
        }
        if let Some(d) = jog_dirs(action) {
            if connected {
                match key {
                    Some(k) => self.start_hold(d, HoldSource::Key(k)),
                    None => self.jog_step(d),
                }
            }
            return;
        }
        let call = |s: &Self, op: &str, a: serde_json::Value| s.be.call(op, a);
        match action {
            "probe_start" => {
                self.tab = Tab::Probe;
                self.probe_confirm = true;
            }
            "probe_confirm" => {
                let idle = m.as_ref().is_some_and(|m| m.status.state == "Idle");
                if self.probe_confirm && self.tab == Tab::Probe && idle {
                    self.probe_confirm = false;
                    let mut a = json!({ "kind": self.probe_kind });
                    if self.probe_kind != "z" {
                        a["corner"] = json!(self.probe_corner);
                        a["bit_diameter"] = json!(self.probe_bit);
                    }
                    self.be.call_toast("probe", a, "Probing done; work zero set");
                }
            }
            "jog_stop" => {
                self.jog_hold = None;
                call(self, "jog_stop", json!({}));
            }
            "jog_preset_rapid" => self.select_preset("rapid"),
            "jog_preset_normal" => self.select_preset("normal"),
            "jog_preset_precise" => self.select_preset("precise"),
            "jog_preset_next" => {
                let next = match self.preset.as_str() {
                    "rapid" => "normal",
                    "normal" => "precise",
                    _ => "rapid",
                };
                self.select_preset(next);
            }
            "zero_x" => self.zero_request(Some("X")),
            "zero_y" => self.zero_request(Some("Y")),
            "zero_z" => self.zero_request(Some("Z")),
            "zero_a" => self.zero_request(Some("A")),
            "zero_all" => self.zero_request(None),
            "goto_zero_x" => call(self, "goto_zero", json!({ "axes": "X" })),
            "goto_zero_y" => call(self, "goto_zero", json!({ "axes": "Y" })),
            "goto_zero_z" => call(self, "goto_zero", json!({ "axes": "Z" })),
            "goto_zero_a" => call(self, "console_send", json!({ "line": "G90 G0 A0" })),
            "goto_zero_xy" => call(self, "goto_zero", json!({ "axes": "XY" })),
            "home" => call(self, "home", json!({})),
            "unlock" => call(self, "unlock", json!({})),
            "soft_reset" => call(self, "soft_reset", json!({})),
            "status_report" => self.be.fetch("status_full", "status_full", json!({})),
            "feed_hold" => call(self, "feed_hold", json!({})),
            "cycle_start" => call(self, "cycle_start", json!({})),
            "job_run" => call(self, "job_run", json!({ "start_line": self.start_line })),
            "job_pause" => {
                let paused = m.as_ref().is_some_and(|m| m.job.state == xsender_core::state::JobState::Paused);
                call(self, if paused { "job_resume" } else { "job_pause" }, json!({}));
            }
            "job_stop" => call(self, "job_stop", json!({})),
            "spindle_cw" => call(self, "spindle", json!({ "state": "cw", "rpm": self.rpm })),
            "spindle_ccw" => call(self, "spindle", json!({ "state": "ccw", "rpm": self.rpm })),
            "spindle_off" => call(self, "spindle", json!({ "state": "off" })),
            "coolant_mist" => call(self, "coolant", json!({ "mist": true })),
            "coolant_flood" => call(self, "coolant", json!({ "flood": true })),
            "coolant_off" => call(self, "coolant", json!({ "flood": false, "mist": false })),
            "hold_toggle" => {
                // One key for hold and go on, for jobs, jogs and manual moves.
                let st = m.as_ref().map(|m| (m.status.state.clone(), m.job.state));
                let paused = st.as_ref().is_some_and(|(s, j)| s.starts_with("Hold") || *j == xsender_core::state::JobState::Paused);
                call(self, if paused { "cycle_start" } else { "feed_hold" }, json!({}));
                if paused && m.as_ref().is_some_and(|m| m.job.state == xsender_core::state::JobState::Paused) {
                    call(self, "job_resume", json!({}));
                }
            }
            "clear_error" => {
                self.job_summary = None;
                if m.as_ref().is_some_and(|m| m.status.state == "Alarm") {
                    call(self, "unlock", json!({}));
                }
                self.be.shared.lock().unwrap().toasts.retain(|t| !t.error);
            }
            "file_open" => self.open_file_dialog(),
            "file_unload" => call(self, "file_unload", json!({})),
            "feed_plus_10" => call(self, "override", json!({ "target": "feed", "action": "plus10" })),
            "feed_minus_10" => call(self, "override", json!({ "target": "feed", "action": "minus10" })),
            "feed_plus_1" => call(self, "override", json!({ "target": "feed", "action": "plus1" })),
            "feed_minus_1" => call(self, "override", json!({ "target": "feed", "action": "minus1" })),
            "spindle_plus_1" => call(self, "override", json!({ "target": "spindle", "action": "plus1" })),
            "spindle_minus_1" => call(self, "override", json!({ "target": "spindle", "action": "minus1" })),
            "rapid_100" => call(self, "override", json!({ "target": "rapid", "action": "100" })),
            "rapid_50" => call(self, "override", json!({ "target": "rapid", "action": "50" })),
            "rapid_25" => call(self, "override", json!({ "target": "rapid", "action": "25" })),
            "feed_reset" => call(self, "override", json!({ "target": "feed", "action": "reset" })),
            "spindle_plus_10" => call(self, "override", json!({ "target": "spindle", "action": "plus10" })),
            "spindle_minus_10" => call(self, "override", json!({ "target": "spindle", "action": "minus10" })),
            "spindle_reset" => call(self, "override", json!({ "target": "spindle", "action": "reset" })),
            "view_3d" => self.view.set_view(View::Iso),
            "view_top" => self.view.set_view(View::Top),
            "view_front" => self.view.set_view(View::Front),
            "view_right" => self.view.set_view(View::Right),
            "view_left" => self.view.set_view(View::Left),
            "rotary_toggle" => self.toggle_rotary(&m),
            "tool_change_ack" => {
                if m.as_ref().is_some_and(|m| m.status.state == "Tool") {
                    self.be.call("toolchange_ack", json!({}));
                }
            }
            "view_cycle" => self.view.cycle(),
            "view_zoom_in" => self.view.zoom_by(1.25),
            "view_zoom_out" => self.view.zoom_by(1.0 / 1.25),
            "view_fit" => {
                self.view.follow_fit = true;
                let v = self.view.current;
                self.view.set_view(v);
            }
            "view_lightweight" => self.view.lightweight = !self.view.lightweight,
            "tab_control" => self.switch_tab(Tab::Control),
            "tab_probe" => self.switch_tab(Tab::Probe),
            "tab_macros" => self.switch_tab(Tab::Macros),
            "tab_tools" => self.switch_tab(Tab::Tools),
            "tab_settings" => self.switch_tab(Tab::Settings),
            "tab_info" => self.switch_tab(Tab::Info),
            "toggle_console" => self.console_open = !self.console_open,
            "shortcuts_toggle" => {
                let on = self.cfg()["shortcuts_enabled"].as_bool().unwrap_or(true);
                self.cfg_set(json!({ "shortcuts_enabled": !on }));
            }
            _ => {}
        }
    }
}
