//! Firmware settings page: sections, search, typed inputs, changes held until
//! "Apply", snapshot compare and reset, import/export, firmware reset, and
//! per-section tools (spindle, laser and output tests, axis jog test,
//! calibration, limit switch lights).

use crate::ui_kit;
use crate::ui_kit::badge;
use super::control::gated_btn;
use super::{btn, gate, App, Tab};
use crate::backend::Shared;
use crate::theme::{section, space, Tone, T};
use egui::{vec2, Align, Layout, RichText};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use xsender_core::state::{ConnState, MachineState};

/// Firmware settings list: the `$key` column and the name column.
const SETTING_KEY_W: f32 = 40.0;
const SETTING_NAME_W: f32 = 170.0;

/// Value after a change to one bit of a bitfield.
pub fn set_bit(value: u64, bit: usize, on: bool) -> u64 {
    if on { value | (1 << bit) } else { value & !(1 << bit) }
}

impl App {
    pub(super) fn settings_firmware(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let connected = m.connection.state == ConnState::Connected;
        if !connected {
            ui_kit::inset(ui, Tone::Warn, |ui| {
                ui.label(RichText::new("Not connected").strong().color(T.warn));
                ui.label(RichText::new("Connect to a machine to see and change its firmware settings.").small());
            });
            return;
        }
        if !self.be.shared.lock().unwrap().slots.contains_key("settings") && !self.be.busy("settings_list") {
            self.be.fetch("settings", "settings_list", json!({}));
        }
        let list = self.be.shared.lock().unwrap().slots.get("settings").cloned().unwrap_or(json!([]));
        let rows: Vec<Value> = list.as_array().cloned().unwrap_or_default();
        // Writing firmware settings waits for a quiet machine: no job, no
        // move (alarm is fine – settings are often how it gets fixed).
        let write = gate::machine_quiet(m);

        // Tools row.
        ui.horizontal_wrapped(|ui| {
            if btn(ui, "Reload", true) {
                self.be.fetch("settings", "settings_list", json!({}));
            }
            if btn(ui, "Export…", true)
                && let Some(p) = rfd::FileDialog::new().set_file_name("firmware-settings.txt").save_file()
            {
                self.be.call_toast("settings_export", json!({ "path": p.to_string_lossy() }), "Settings saved to a file");
            }
            if gated_btn(ui, "Import…", &write).clicked()
                && let Some(p) = rfd::FileDialog::new().add_filter("Settings", &["txt"]).pick_file()
            {
                self.be.call_then("settings_import", json!({ "path": p.to_string_lossy() }), None, Some(|s: &mut Shared, _: &Value| {
                    s.slots.remove("settings");
                }));
            }
            if btn(ui, "New snapshot", true) {
                self.be.call_then("settings_snapshot", json!({}), None, Some(|s: &mut Shared, _: &Value| {
                    s.slots.remove("settings");
                    s.toast("Snapshot saved: changes now count from here", false);
                }));
            }
            if gated_btn(ui, "Restore firmware defaults…", &write).clicked() {
                self.confirm_fw_reset = true;
            }
        });
        if self.confirm_fw_reset {
            ui_kit::inset(ui, Tone::Danger, |ui| {
                ui.label(RichText::new("Restore every firmware setting to its default?").strong().color(T.err));
                ui.label(RichText::new("This cannot be undone. Export your settings first if you may need them.").small());
                ui.horizontal(|ui| {
                    // The safe choice first, the risky one apart and in danger.
                    if ui_kit::tone_btn(ui, "Keep my settings", Tone::Neutral, true).clicked() {
                        self.confirm_fw_reset = false;
                    }
                    ui.add_space(space::M);
                    if write.explain(ui_kit::tone_btn(ui, "Restore defaults", Tone::Danger, write.allowed())).clicked() {
                        self.confirm_fw_reset = false;
                        self.be.call_then("settings_restore_defaults", json!({}), None, Some(|s: &mut Shared, _: &Value| {
                            s.slots.remove("settings");
                        }));
                    }
                });
            });
        }

        // Find and section filter.
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut self.settings_filter).hint_text("Find a setting, e.g. travel or 130").desired_width(220.0));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Find a setting"));
            ui.checkbox(&mut self.settings_changed_only, "Only changed");
        });
        let mut groups: Vec<String> = Vec::new();
        for r in &rows {
            let g = r["group"].as_str().unwrap_or("Other").to_string();
            if !groups.contains(&g) {
                groups.push(g);
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = space::XS;
            for g in std::iter::once("All".to_string()).chain(groups.iter().cloned()) {
                if ui_kit::choice_btn(ui, self.settings_group == g, RichText::new(&g).small(), true, vec2(0.0, crate::theme::layout::current().small_h)).clicked() {
                    self.settings_group = g;
                }
            }
        });
        ui.separator();
        self.section_tools(ui, m);

        // Rows.
        let f = self.settings_filter.to_lowercase();
        egui::ScrollArea::vertical().id_salt("fw_rows").max_height(ui.available_height() - 40.0).show(ui, |ui| {
            for row in &rows {
                let group = row["group"].as_str().unwrap_or("Other");
                if self.settings_group != "All" && group != self.settings_group {
                    continue;
                }
                if !f.is_empty() && !row.to_string().to_lowercase().contains(&f) && !format!("${}", row["key"]).contains(&f) {
                    continue;
                }
                if self.settings_changed_only && row["changed"] != json!(true) {
                    continue;
                }
                self.setting_row(ui, row, &write);
            }
        });

        // Changes wait here until applied.
        if !self.settings_pending.is_empty() {
            let n = self.settings_pending.len();
            ui_kit::inset(ui, Tone::Warn, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("{n} changes not applied")).color(T.warn));
                    if write.explain(ui_kit::tone_btn(ui, "Apply all", Tone::Primary, write.allowed())).clicked() {
                        self.apply_pending();
                    }
                    if btn(ui, "Discard", true) {
                        self.settings_pending.clear();
                    }
                });
            });
        }
    }

    pub(super) fn apply_pending(&mut self) {
        let values: BTreeMap<String, String> = self.settings_pending.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        self.settings_pending.clear();
        self.be.call_then("settings_set_many", json!({ "values": values }), None, Some(|s: &mut Shared, r: &Value| {
            s.slots.remove("settings");
            let errs = r["errors"].as_array().map(|a| a.len()).unwrap_or(0);
            if errs > 0 {
                s.toast(format!("{errs} settings were refused: {}", r["errors"]), true);
            } else {
                s.toast("Settings applied", false);
            }
        }));
    }

    /// Leaving the firmware page with changes not applied asks first.
    pub(super) fn leave_settings_guard(&mut self, ctx: &egui::Context) {
        let Some(next) = self.leave_to else { return };
        let n = self.settings_pending.len();
        let write = self.frame_machine.as_ref().map(gate::machine_quiet).unwrap_or_else(|| gate::Gate::closed("Connect a machine first"));
        // On a scrim, with Stay first and focused (Escape or a click outside
        // stays too), so Enter never throws the changes away (UX-M12).
        let id = egui::Id::unique("unsaved_settings");
        let resp = egui::Modal::new(id).backdrop_color(crate::theme::elevation::scrim()).show(ctx, |ui| {
            let (head, them) = if n == 1 { ("1 setting change is not applied".to_string(), "it") } else { (format!("{n} setting changes are not applied"), "them") };
            ui.label(RichText::new(head).strong());
            ui.label(format!("Apply {them} to the machine, or throw {them} away?"));
            ui.horizontal(|ui| {
                let stay = ui_kit::btn_sm(ui, "Stay", true);
                if ui_kit::newly_open(ui.ctx(), id) {
                    stay.request_focus();
                }
                if stay.clicked() {
                    self.leave_to = None;
                }
                ui.add_space(space::L);
                if gated_btn(ui, "Apply and leave", &write).clicked() {
                    self.apply_pending();
                    self.go(next);
                }
                if btn(ui, "Discard and leave", true) {
                    self.settings_pending.clear();
                    self.go(next);
                }
            });
        });
        if resp.should_close() && self.leave_to.is_some() {
            self.leave_to = None;
        }
    }

    fn go(&mut self, to: (Tab, Option<&'static str>)) {
        self.leave_to = None;
        self.tab = to.0;
        if let Some(p) = to.1 {
            self.settings_page = p;
        }
    }

    fn setting_row(&mut self, ui: &mut egui::Ui, row: &Value, write: &gate::Gate) {
        let key = row["key"].as_u64().unwrap_or(0) as u32;
        let cur = row["value"].as_str().unwrap_or("").to_string();
        let shown = self.settings_pending.get(&key).cloned().unwrap_or_else(|| cur.clone());
        let name = row["name"].as_str().unwrap_or("").to_string();
        let unit = row["unit"].as_str().unwrap_or("").to_string();
        let kind = row["kind"].as_str().unwrap_or("decimal").to_string();
        let opts: Vec<String> = row["options"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
        let pending = self.settings_pending.contains_key(&key);
        let mut new: Option<String> = None;
        ui.horizontal_wrapped(|ui| {
            let row_h = ui.text_style_height(&egui::TextStyle::Body);
            ui.add_sized(vec2(SETTING_KEY_W, row_h), egui::Label::new(RichText::new(format!("${key}")).text_style(crate::theme::ty::mono_small()).color(if pending { T.warn } else { T.accent })));
            ui.allocate_ui_with_layout(vec2(SETTING_NAME_W, row_h), Layout::left_to_right(Align::Center), |ui| {
                ui.set_width(SETTING_NAME_W);
                ui.add(egui::Label::new(RichText::new(&name).small()).truncate()).on_hover_text(row["help"].as_str().unwrap_or(&name));
            });
            let as_num = shown.trim().parse::<f64>().unwrap_or(0.0) as u64;
            match kind.as_str() {
                "bool" => {
                    let mut on = shown.trim() == "1";
                    let label = format!("{name} on or off");
                    let r = ui.checkbox(&mut on, "");
                    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, &label));
                    if r.changed() {
                        new = Some(if on { "1" } else { "0" }.into());
                    }
                }
                "bitfield" | "exclusive_bitfield" | "axis_mask" => {
                    let names: Vec<String> = if kind == "axis_mask" { ["X", "Y", "Z", "A", "B", "C"].iter().take(if opts.is_empty() { 3 } else { opts.len() }).map(|s| s.to_string()).collect() } else { opts.clone() };
                    let names = if names.is_empty() { (0..8).map(|b| format!("bit {b}")).collect() } else { names };
                    let mut v = as_num;
                    ui.horizontal_wrapped(|ui| {
                        for (b, n) in names.iter().enumerate() {
                            if n.is_empty() || n == "N/A" {
                                continue;
                            }
                            let mut on = v & (1 << b) != 0;
                            let label = format!("${key} {n}");
                            let r = ui.checkbox(&mut on, RichText::new(n).small());
                            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, &label));
                            if r.changed() {
                                v = set_bit(v, b, on);
                                new = Some(v.to_string());
                            }
                        }
                    });
                }
                "radio_buttons" if !opts.is_empty() => {
                    let i = as_num as usize;
                    let r = egui::ComboBox::from_id_salt(("fw_radio", key)).selected_text(opts.get(i).cloned().unwrap_or_else(|| shown.clone())).show_ui(ui, |ui| {
                        for (j, o) in opts.iter().enumerate() {
                            if ui_kit::menu_option(ui, i == j, o.as_str()).clicked() {
                                new = Some(j.to_string());
                            }
                        }
                    });
                    r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &name));
                }
                _ => {
                    let e = self.settings_edit.entry(key as u64).or_insert_with(|| shown.clone());
                    let mut te = egui::TextEdit::singleline(e).desired_width(90.0).font(egui::TextStyle::Monospace);
                    if kind == "password" {
                        te = te.password(true);
                    }
                    let r = ui.add(te);
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, &name));
                    // Check numbers against the firmware's limits.
                    let bad = match kind.as_str() {
                        "integer" | "decimal" => {
                            let v = e.trim().parse::<f64>();
                            let lo = row["min"].as_str().and_then(|s| s.parse::<f64>().ok());
                            let hi = row["max"].as_str().and_then(|s| s.parse::<f64>().ok());
                            match v {
                                Err(_) => Some("not a number".to_string()),
                                Ok(v) if lo.is_some_and(|l| v < l) || hi.is_some_and(|h| v > h) => Some(format!("must be {} to {}", lo.map(|l| l.to_string()).unwrap_or_default(), hi.map(|h| h.to_string()).unwrap_or_default())),
                                _ => None,
                            }
                        }
                        "ipv4" => (e.split('.').count() != 4 || e.split('.').any(|p| p.parse::<u8>().is_err())).then(|| "not an IP address".to_string()),
                        _ => None,
                    };
                    if let Some(b) = &bad {
                        ui.label(RichText::new(b).small().color(T.err));
                    } else if r.changed() && *e != cur {
                        new = Some(e.clone());
                    } else if r.changed() && *e == cur {
                        self.settings_pending.remove(&key);
                    }
                }
            }
            ui.label(RichText::new(&unit).small().color(T.dim));
            if row["changed"] == json!(true) {
                badge(ui, "changed", T.warn);
                let label = format!("Reset ${key} to the snapshot value {}", row["snapshot"].as_str().unwrap_or(""));
                let r = ui_kit::btn_sm(ui, "Reset", write.allowed());
                let r = if write.allowed() { r.on_hover_text(&label) } else { write.explain(r) };
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, write.allowed(), &label));
                if r.clicked() {
                    self.settings_pending.remove(&key);
                    self.settings_edit.remove(&(key as u64));
                    self.be.call_then("settings_reset", json!({ "key": key }), None, Some(|s: &mut Shared, _: &Value| {
                        s.slots.remove("settings");
                    }));
                }
            }
        });
        if let Some(v) = new {
            if v == cur {
                self.settings_pending.remove(&key);
            } else {
                self.settings_pending.insert(key, v);
            }
        }
    }

    /// Tools that belong to the open section.
    fn section_tools(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let g = self.settings_group.clone();
        // Test moves and outputs go through the same gates as the Control
        // tab: a paused job reports Idle, but nothing may run then.
        let free = gate::machine_free(m);
        let jog = gate::can_jog(m);
        match g.as_str() {
            "Spindle" => {
                ui.horizontal_wrapped(|ui| {
                    section(ui, "Test the spindle");
                    let l = ui.label(RichText::new("at").small().color(T.dim));
                    ui.add(egui::DragValue::new(&mut self.rpm).range(0.0..=60000.0).speed(100).suffix(" rpm")).labelled_by(l.id);
                    for (t, s) in [("Test CW", "cw"), ("Test CCW", "ccw")] {
                        if gated_btn(ui, t, &free).clicked() {
                            self.be.call("spindle", json!({ "state": s, "rpm": self.rpm }));
                        }
                    }
                    if btn(ui, "Test stop", true) {
                        self.be.call("spindle", json!({ "state": "off" }));
                    }
                    if m.settings.get(&32).is_some_and(|v| v.trim() == "1") && gated_btn(ui, "Test laser", &free).clicked() {
                        self.be.call_toast("laser_test", json!({ "power": self.laser_power, "seconds": self.laser_secs }), "Test fire done");
                    }
                });
            }
            "Coolant" => {
                ui.horizontal_wrapped(|ui| {
                    section(ui, "Test the outputs");
                    if btn(ui, "Test mist", true) {
                        self.be.call("coolant", json!({ "mist": true }));
                    }
                    if btn(ui, "Test flood", true) {
                        self.be.call("coolant", json!({ "flood": true }));
                    }
                    if btn(ui, "Outputs off", true) {
                        self.be.call("coolant", json!({ "flood": false, "mist": false }));
                    }
                });
            }
            "Limits" | "Homing" => {
                ui.horizontal_wrapped(|ui| {
                    section(ui, "Limit switches now");
                    for (n, c) in [("X", 'X'), ("Y", 'Y'), ("Z", 'Z'), ("A", 'A')] {
                        let on = m.status.pins.contains(c);
                        badge(ui, &format!("{n} {}", if on { "pressed" } else { "free" }), if on { T.warn } else { T.dim });
                    }
                });
            }
            a if a.ends_with("-axis") => {
                let axis = a.chars().next().unwrap_or('X');
                ui.horizontal_wrapped(|ui| {
                    section(ui, &format!("Test {axis}"));
                    let unit = if axis == 'A' { "°" } else { " mm" };
                    let l = ui.label(RichText::new("move").small().color(T.dim));
                    ui.add(egui::DragValue::new(&mut self.axis_test_step).range(0.1..=100.0).speed(0.0).max_decimals(2).suffix(unit)).labelled_by(l.id);
                    for (t, s) in [(format!("{axis}−"), -1.0), (format!("{axis}+"), 1.0)] {
                        let label = format!("Test jog {t}");
                        let r = ui_kit::btn_sm(ui, t, jog.allowed());
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, jog.allowed(), &label));
                        if jog.explain(r).clicked() {
                            let d = self.axis_test_step * s;
                            let mut a = json!({ "feed": 500.0 });
                            a[axis.to_ascii_lowercase().to_string()] = json!(d);
                            self.be.call("jog", a);
                        }
                    }
                    if axis != 'A' && gated_btn(ui, "Movement tuning…", &free).clicked() {
                        self.open_calibration(Some(axis));
                    }
                    if (axis == 'X' || axis == 'Y') && gated_btn(ui, "XY squaring…", &free).clicked() {
                        self.open_squaring();
                    }
                });
            }
            _ => {}
        }
    }
}
