//! Settings pages for xsender itself (display, connection, jogging) and the
//! keyboard shortcut table.

use super::App;
use crate::keymap::{self, ACTIONS};
use crate::theme::{section, T};
use egui::{vec2, Align, Layout, RichText};
use serde_json::{json, Value};

impl App {
    pub(super) fn settings_app(&mut self, ui: &mut egui::Ui) {
        let c = self.cfg();
        if !c.is_object() {
            ui.label(RichText::new("Loading settings…").small().color(T.dim));
            return;
        }
        section(ui, "Display");
        ui.horizontal(|ui| {
            ui.label("Units");
            for (v, l) in [("mm", "mm"), ("inch", "inch")] {
                if ui.selectable_label(c["units"] == json!(v), l).clicked() {
                    self.cfg_set(json!({ "units": v }));
                }
            }
            ui.separator();
            ui.label("Decimals");
            let mut d = c["dro_decimals"].as_u64().unwrap_or(3);
            if ui.add(egui::DragValue::new(&mut d).range(1..=4)).on_hover_text("Decimal places in the position read-out").changed() {
                self.cfg_set(json!({ "dro_decimals": d }));
            }
        });
        let mut confirm = c["confirm_zero"].as_bool().unwrap_or(false);
        if ui.checkbox(&mut confirm, "Ask before setting work zero").changed() {
            self.cfg_set(json!({ "confirm_zero": confirm }));
        }
        let mut revert = c["revert_wcs_at_end"].as_bool().unwrap_or(false);
        if ui.checkbox(&mut revert, "Let M2/M30 switch back to G54 at job end").on_hover_text("Off: xsender puts back the work offset the job started in").changed() {
            self.cfg_set(json!({ "revert_wcs_at_end": revert }));
        }
        ui.horizontal(|ui| {
            ui.label("Safe height");
            let mut h = c["safe_height"].as_f64().unwrap_or(5.0);
            if ui.add(egui::DragValue::new(&mut h).range(0.0..=200.0).speed(0.5).suffix(" mm below Z top")).changed() {
                self.cfg_set(json!({ "safe_height": h }));
            }
        });

        section(ui, "Connection");
        let mut auto = c["auto_reconnect"].as_bool().unwrap_or(false);
        if ui.checkbox(&mut auto, "Reconnect to the last machine on start").changed() {
            self.cfg_set(json!({ "auto_reconnect": auto }));
        }
        ui.horizontal(|ui| {
            ui.label("If the board does not say, assume");
            for (v, l) in [("grbl", "Grbl"), ("grbl_hal", "grblHAL")] {
                if ui.selectable_label(c["fallback_firmware"] == json!(v), l).clicked() {
                    self.cfg_set(json!({ "fallback_firmware": v }));
                }
            }
        });
        let mut trace = c["trace_log"].as_bool().unwrap_or(false);
        if ui.checkbox(&mut trace, "Write controller traffic to a log file").on_hover_text("For troubleshooting: ~/.xsender/logs/").changed() {
            self.cfg_set(json!({ "trace_log": trace }));
        }

        section(ui, "Spindle, laser and coolant");
        let mut rot_tab = c["rotary"]["show_tab"].as_bool().unwrap_or(false);
        if ui.checkbox(&mut rot_tab, "Show the Rotary page in Tools").on_hover_text("Rotary mode, rotary settings and the rotary Z probe. Default: off").changed() {
            self.cfg_set(json!({ "rotary": { "show_tab": rot_tab } }));
            // Hiding the page leaves rotary mode, like gSender.
            if !rot_tab && c["rotary"]["enabled"].as_bool().unwrap_or(false) {
                self.be.call_toast("rotary_mode", json!({ "on": false }), "Rotary mode off");
            }
        }
        for (k, label) in [("show_spindle", "Show the spindle or laser panel"), ("show_coolant", "Show the coolant panel"), ("spindle_slider", "Set spindle speed with a slider")] {
            let mut v = c[k].as_bool().unwrap_or(k != "spindle_slider");
            if ui.checkbox(&mut v, label).changed() {
                self.cfg_set(json!({ k: v }));
            }
        }
        ui.horizontal(|ui| {
            let mut d = c["spindle_dwell"].as_bool().unwrap_or(false);
            if ui.checkbox(&mut d, "Wait after spindle start").on_hover_text("Adds a pause (G4) after M3/M4 so the spindle reaches speed").changed() {
                self.cfg_set(json!({ "spindle_dwell": d }));
            }
            let mut s = c["spindle_delay_s"].as_f64().unwrap_or(3.0);
            let r = ui.add(egui::DragValue::new(&mut s).range(0.0..=60.0).speed(0.1).suffix(" s"));
            r.widget_info(|| egui::WidgetInfo::slider(true, s, "Spindle wait seconds"));
            if r.changed() {
                self.cfg_set(json!({ "spindle_delay_s": s }));
            }
        });
        ui.horizontal(|ui| {
            ui.label("Laser offset from the spindle");
            for (i, ax) in ["X", "Y"].iter().enumerate() {
                let off = c["laser_offset"].as_array().cloned().unwrap_or_default();
                let mut v = off.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0);
                let r = ui.add(egui::DragValue::new(&mut v).range(-500.0..=500.0).speed(0.1).suffix(" mm"));
                r.widget_info(|| egui::WidgetInfo::slider(true, v, format!("Laser offset {ax}")));
                if r.changed() {
                    let mut o = [off.first().and_then(|v| v.as_f64()).unwrap_or(0.0), off.get(1).and_then(|v| v.as_f64()).unwrap_or(0.0)];
                    o[i] = v;
                    self.cfg_set(json!({ "laser_offset": o }));
                }
            }
        });

        let (_, m) = self.snapshot();
        self.toolchange_settings(ui, &c, m.as_ref());

        section(ui, "Files and jobs");
        ui.horizontal(|ui| {
            let l = ui.label("Watch folder");
            let buf = self.tc_code.entry("watch_dir".into()).or_insert_with(|| c["watch_dir"].as_str().unwrap_or("").to_string());
            let r = ui.add(egui::TextEdit::singleline(buf).hint_text("/path/to/jobs").desired_width(200.0)).labelled_by(l.id)
                .on_hover_text("Files saved here by your CAM program show under Watched in the program card. Default: none");
            if r.lost_focus() {
                let v = buf.clone();
                self.cfg_set(json!({ "watch_dir": v }));
            }
        });
        let mut col = c["check_on_load"].as_bool().unwrap_or(false);
        if ui.checkbox(&mut col, "Test every file in check mode when it loads").on_hover_text("The controller reads each line without moving ($C)").changed() {
            self.cfg_set(json!({ "check_on_load": col }));
        }
        egui::CollapsingHeader::new("Job automations").id_salt("automations").show(ui, |ui| {
            ui.label(RichText::new("G-code sent when a job starts, pauses, resumes or ends. Leave empty to send nothing.").small().color(T.dim));
            for (k, label) in [("on_start", "At job start"), ("on_pause", "At pause"), ("on_resume", "At resume"), ("on_stop", "At job end or stop")] {
                let cur = c["automations"][k].as_str().unwrap_or("").to_string();
                let buf = self.auto_edit.entry(k.to_string()).or_insert_with(|| cur.clone());
                ui.label(RichText::new(label).small());
                let r = ui.add(egui::TextEdit::multiline(buf).code_editor().desired_rows(2).desired_width(f32::INFINITY));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label));
                if r.lost_focus() && *buf != cur {
                    let v = buf.clone();
                    self.cfg_set(json!({ "automations": { k: v } }));
                }
            }
        });

        section(ui, "Backups and preferences");
        ui.horizontal(|ui| {
            ui.label("Back up firmware settings");
            for (v, l) in [("off", "Never"), ("every_connect", "Every connect"), ("daily", "Daily"), ("weekly", "Weekly"), ("monthly", "Monthly")] {
                if ui.selectable_label(c["settings_backup"] == json!(v), l).clicked() {
                    self.cfg_set(json!({ "settings_backup": v }));
                }
            }
        });
        ui.label(RichText::new("Copies go to ~/.xsender/backups when you connect.").small().color(T.dim));
        ui.horizontal(|ui| {
            if ui.button("Export preferences…").clicked() {
                if let Some(p) = rfd::FileDialog::new().set_file_name("xsender-preferences.toml").save_file() {
                    self.be.call_toast("config_export", json!({ "path": p.to_string_lossy() }), "Preferences saved");
                }
            }
            if ui.button("Import preferences…").clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("Preferences", &["toml"]).pick_file() {
                    self.be.call_then("config_import", json!({ "path": p.to_string_lossy() }), None, Some(|s: &mut crate::backend::Shared, _: &Value| {
                        s.slots.remove("config");
                        s.toast("Preferences loaded", false);
                    }));
                }
            }
            if ui.button("Reset preferences…").clicked() {
                self.confirm_prefs_reset = true;
            }
        });
        if self.confirm_prefs_reset {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Reset all xsender preferences? Machine safety rules stay.").color(T.warn));
                if ui.button("Yes, reset preferences").clicked() {
                    self.confirm_prefs_reset = false;
                    self.be.call_then("config_reset", json!({}), None, Some(|s: &mut crate::backend::Shared, _: &Value| {
                        s.slots.remove("config");
                        s.toast("Preferences reset", false);
                    }));
                }
                if ui.button("Cancel").clicked() {
                    self.confirm_prefs_reset = false;
                }
            });
        }

        section(ui, "Jogging");
        let mut clamp = c["jog"]["clamp_to_limits"].as_bool().unwrap_or(true);
        if ui.checkbox(&mut clamp, "Stop jogs at the machine travel").changed() {
            self.cfg_set(json!({ "jog": { "clamp_to_limits": clamp } }));
        }
        ui.horizontal(|ui| {
            ui.label("Hold to jog continuously after");
            let mut ms = c["jog_hold_ms"].as_u64().unwrap_or(250);
            if ui.add(egui::DragValue::new(&mut ms).range(100..=2000).speed(10).suffix(" ms")).changed() {
                self.cfg_set(json!({ "jog_hold_ms": ms }));
            }
        });
        egui::Grid::new("jog_presets").num_columns(5).spacing(vec2(6.0, 3.0)).show(ui, |ui| {
            for h in ["", "XY mm", "Z mm", "A °", "Feed"] {
                ui.label(RichText::new(h).small().color(T.dim));
            }
            ui.end_row();
            for p in ["rapid", "normal", "precise"] {
                ui.label(format!("{}{}", p[..1].to_uppercase(), &p[1..]));
                for (k, max) in [("xy", 1000.0), ("z", 500.0), ("a", 360.0), ("feed", 20000.0)] {
                    let mut v = c["jog"][p][k].as_f64().unwrap_or(0.0);
                    if ui.add(egui::DragValue::new(&mut v).range(0.001..=max).speed(0.1).max_decimals(3)).changed() {
                        self.cfg_set(json!({ "jog": { p: { k: v } } }));
                    }
                }
                ui.end_row();
            }
        });
        self.display_settings(ui, &c);

        section(ui, "Messages and sounds");
        ui.horizontal(|ui| {
            ui.label("Pop-up messages");
            let mode = c["toast_mode"].as_str().unwrap_or("timed").to_string();
            for (v, t) in [("timed", "Hide after a time"), ("until_closed", "Keep until closed"), ("off", "Off")] {
                if ui.selectable_label(mode == v, t).clicked() {
                    self.cfg_set(json!({ "toast_mode": v }));
                }
            }
        });
        let mut secs = c["toast_seconds"].as_f64().unwrap_or(5.0);
        ui.horizontal(|ui| {
            let l = ui.label("Show messages for");
            let r = ui.add(egui::DragValue::new(&mut secs).range(1.0..=60.0).suffix(" s")).labelled_by(l.id);
            if r.drag_stopped() || r.lost_focus() || (r.changed() && !r.dragged()) {
                self.cfg_set(json!({ "toast_seconds": secs }));
            }
        });
        let mut on = c["sounds_on"].as_bool().unwrap_or(true);
        if ui.checkbox(&mut on, "Play sounds").changed() {
            self.cfg_set(json!({ "sounds_on": on }));
        }
        let off: Vec<String> = serde_json::from_value(c["sounds_off"].clone()).unwrap_or_default();
        ui.add_enabled_ui(on, |ui| {
            for (cue, label) in crate::sound::CUES {
                ui.horizontal(|ui| {
                    let mut this = !off.iter().any(|o| o == cue);
                    if ui.checkbox(&mut this, *label).changed() {
                        let mut o = off.clone();
                        o.retain(|x| x != cue);
                        if !this {
                            o.push(cue.to_string());
                        }
                        self.cfg_set(json!({ "sounds_off": o }));
                    }
                    let r = ui.small_button("Test");
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Test sound: {label}")));
                    if r.clicked() {
                        self.sound(cue);
                    }
                });
            }
        });

        section(ui, "Laser outline");
        ui.horizontal(|ui| {
            let l = ui.label("Laser on during outline");
            let mut p = c["laser_outline_power"].as_f64().unwrap_or(0.0);
            let r = ui.add(egui::DragValue::new(&mut p).range(0.0..=100.0).speed(0.5).suffix(" %")).labelled_by(l.id)
                .on_hover_text("Laser mode only. Traces the outline with the laser on at this power, so you can see it on the work. 0 = off. Default: 0");
            if r.drag_stopped() || r.lost_focus() || (r.changed() && !r.dragged()) {
                self.cfg_set(json!({ "laser_outline_power": p }));
            }
        });
    }

    pub(super) fn settings_keys(&mut self, ui: &mut egui::Ui) {
        let c = self.cfg();
        let map = c["shortcuts"].clone();
        let disabled: Vec<String> = serde_json::from_value(c["shortcuts_disabled"].clone()).unwrap_or_default();
        let enabled = c["shortcuts_enabled"].as_bool().unwrap_or(true);
        ui.horizontal(|ui| {
            let mut on = enabled;
            if ui.checkbox(&mut on, "Shortcuts on").changed() {
                self.cfg_set(json!({ "shortcuts_enabled": on }));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("Enable all").clicked() {
                    self.cfg_set(json!({ "shortcuts_disabled": [] }));
                }
                if ui.small_button("Disable all").clicked() {
                    let all: Vec<&str> = ACTIONS.iter().map(|a| a.id).collect();
                    self.cfg_set(json!({ "shortcuts_disabled": all }));
                }
            });
        });
        ui.horizontal(|ui| {
            if ui.small_button("Export…").clicked() {
                if let Some(p) = rfd::FileDialog::new().set_file_name("xsender-shortcuts.json").save_file() {
                    self.be.call_toast("shortcuts_export", json!({ "path": p.to_string_lossy() }), "Shortcuts saved");
                }
            }
            if ui.small_button("Import…").clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file() {
                    self.be.call_then("shortcuts_import", json!({ "path": p.to_string_lossy() }), None, Some(|s: &mut crate::backend::Shared, _: &Value| {
                        s.slots.remove("config");
                    }));
                }
            }
            if ui.small_button("Printable list…").on_hover_text("Save the shortcuts as a page you can print").clicked() {
                if let Some(p) = rfd::FileDialog::new().set_file_name("xsender-shortcuts.html").save_file() {
                    self.be.call_toast("shortcuts_export", json!({ "path": p.to_string_lossy(), "format": "html" }), "Printable list saved");
                }
            }
            if ui.selectable_label(self.key_map_open, "Keyboard map").clicked() {
                self.key_map_open = !self.key_map_open;
            }
        });
        if self.key_map_open {
            self.key_map(ui, &map, &disabled);
        }
        ui.horizontal_wrapped(|ui| {
            for cat in std::iter::once("All").chain(keymap::categories()) {
                if ui.selectable_label(self.shortcut_cat == cat, cat).clicked() {
                    self.shortcut_cat = cat.to_string();
                }
            }
        });
        ui.add(egui::TextEdit::singleline(&mut self.shortcut_filter).hint_text("Find an action"));
        let f = self.shortcut_filter.to_lowercase();
        egui::Grid::new("shortcuts").num_columns(4).striped(true).spacing(vec2(6.0, 2.0)).show(ui, |ui| {
            for a in ACTIONS {
                if self.shortcut_cat != "All" && a.category != self.shortcut_cat {
                    continue;
                }
                if !f.is_empty() && !a.label.to_lowercase().contains(&f) {
                    continue;
                }
                let chord = map[a.id].as_str().unwrap_or("").to_string();
                let mut on = !disabled.iter().any(|d| d == a.id);
                let name = format!("{} on or off", a.label);
                let r = ui.checkbox(&mut on, "").on_hover_text(&name);
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, &name));
                if r.changed() {
                    let mut d = disabled.clone();
                    d.retain(|x| x != a.id);
                    if !on {
                        d.push(a.id.to_string());
                    }
                    self.cfg_set(json!({ "shortcuts_disabled": d }));
                }
                ui.label(RichText::new(a.label).small());
                let capturing = self.key_capture.as_deref() == Some(a.id);
                let shown = if capturing { "Press keys…".to_string() } else if chord.is_empty() { "–".into() } else { chord.clone() };
                if ui.add(egui::Button::new(RichText::new(shown).monospace().small()).selected(capturing)).on_hover_text(format!("Set the key for {}", a.label)).clicked() {
                    self.key_capture = Some(a.id.to_string());
                }
                let name = format!("Remove the key for {}", a.label);
                let r = ui.add_enabled(!chord.is_empty(), egui::Button::new(RichText::new("Clear").small())).on_hover_text(&name);
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !chord.is_empty(), &name));
                if r.clicked() {
                    self.cfg_set(json!({ "shortcuts": { a.id: "" } }));
                }
                ui.end_row();
            }
        });
    }

    /// A small keyboard with bound keys lit.
    fn key_map(&self, ui: &mut egui::Ui, map: &Value, disabled: &[String]) {
        let mut bound: std::collections::BTreeMap<String, Vec<&str>> = Default::default();
        if let Some(o) = map.as_object() {
            for (id, chord) in o {
                if let Some((_, k)) = keymap::parse_chord(chord.as_str().unwrap_or("")) {
                    if !disabled.contains(id) {
                        let label = ACTIONS.iter().find(|a| a.id == id).map(|a| a.label).unwrap_or(id);
                        bound.entry(keymap::format_chord(egui::Modifiers::NONE, k)).or_default().push(label);
                    }
                }
            }
        }
        let rows: [&[&str]; 5] = [
            &["Backtick", "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "Minus", "Plus"],
            &["Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P"],
            &["A", "S", "D", "F", "G", "H", "J", "K", "L", "Enter"],
            &["Z", "X", "C", "V", "B", "N", "M", "Space"],
            &["Escape", "Left", "Up", "Down", "Right", "PageUp", "PageDown"],
        ];
        egui::Frame::new().fill(T.field).corner_radius(6).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
            for row in rows {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    for k in row {
                        let used = bound.get(*k);
                        let short = match *k {
                            "Backtick" => "`",
                            "Minus" => "−",
                            "Plus" => "+",
                            "PageUp" => "PgUp",
                            "PageDown" => "PgDn",
                            "Escape" => "Esc",
                            k => k,
                        };
                        let b = egui::Button::new(RichText::new(short).small().color(if used.is_some() { T.text } else { T.dim }))
                            .fill(if used.is_some() { T.accent_soft } else { T.header })
                            .min_size(vec2(22.0, 20.0));
                        let r = ui.add(b);
                        if let Some(u) = used {
                            r.on_hover_text(u.join("\n"));
                        }
                    }
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn preset_patch_shape() {
        // The jog preset grid sends nested patches that config_set merges.
        let p = "rapid";
        let k = "xy";
        let v = serde_json::json!({ "jog": { p: { k: 25.0 } } });
        assert_eq!(v["jog"]["rapid"]["xy"], 25.0);
    }
}
