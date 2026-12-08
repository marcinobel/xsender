//! Macros tab: run, add, edit (with rename), delete with a confirm, move up or
//! down, keyboard shortcuts, import and export, and a helper that inserts
//! macro variables. Also the quick macro bar shown above the console.

use super::{btn, section, App};
use crate::backend::Shared;
use crate::theme::T;
use egui::{Align, Layout, RichText};
use serde_json::{json, Value};
use xsender_core::state::{ConnState, MachineState};

/// Text the "Insert" menu adds to the macro, with a plain label.
const SNIPPETS: &[(&str, &str)] = &[
    ("Work position X", "[posx]"),
    ("Work position Y", "[posy]"),
    ("Work position Z", "[posz]"),
    ("Machine position Z", "[mposz]"),
    ("Program X min", "[xmin]"),
    ("Program X max", "[xmax]"),
    ("Program Y min", "[ymin]"),
    ("Program Y max", "[ymax]"),
    ("Current tool", "[tool]"),
    ("Wait until the machine stops", "%wait"),
    ("Save a value", "%safe_z = 10"),
    ("Only in mm", "%if modal.units == \"G21\"\n\n%endif"),
];

fn refresh(s: &mut Shared, _: &Value) {
    s.slots.remove("macros");
}

impl App {
    fn macros_list(&mut self) -> Vec<Value> {
        if !self.be.shared.lock().unwrap().slots.contains_key("macros") && !self.be.busy("macro_list") && self.be.connected() {
            self.be.fetch("macros", "macro_list", json!({}));
        }
        let got = self.be.shared.lock().unwrap().slots.get("macros").cloned();
        got.and_then(|v| v.as_array().cloned()).unwrap_or_default()
    }

    pub(super) fn tab_macros(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let idle = m.connection.state == ConnState::Connected && m.status.state == "Idle";
        let list = self.macros_list();
        let cfg = self.cfg();
        ui.horizontal(|ui| {
            section(ui, "Macros");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("Export…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().set_file_name("xsender-macros.json").save_file() {
                        self.be.call_toast("macro_export", json!({ "path": p.to_string_lossy() }), "Macros saved");
                    }
                }
                if ui.small_button("Import…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Macros", &["json"]).pick_file() {
                        self.be.call_then("macro_import", json!({ "path": p.to_string_lossy() }), None, Some(refresh));
                    }
                }
            });
        });
        let n = list.len();
        for (i, mac) in list.iter().enumerate() {
            let name = mac["name"].as_str().unwrap_or("").to_string();
            let desc = mac["description"].as_str().unwrap_or("").to_string();
            ui.horizontal(|ui| {
                let r = ui.add_enabled(idle, egui::Button::new("Run").small());
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, idle, format!("Run {name}")));
                if r.on_hover_text("Run this macro").clicked() {
                    self.be.call("macro_run", json!({ "name": name }));
                }
                ui.vertical(|ui| {
                    ui.label(RichText::new(&name).strong()).on_hover_text(mac["gcode"].as_str().unwrap_or(""));
                    if !desc.is_empty() {
                        ui.label(RichText::new(&desc).small().color(T.dim));
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let small = |ui: &mut egui::Ui, text: &str, label: String, on: bool| {
                        let r = ui.add_enabled(on, egui::Button::new(text).small());
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, &label));
                        r.clicked()
                    };
                    if small(ui, "Delete", format!("Delete {name}"), true) {
                        self.confirm_macro_delete = Some(name.clone());
                    }
                    if small(ui, "Edit", format!("Edit {name}"), true) {
                        self.macro_name = name.clone();
                        self.macro_old = Some(name.clone());
                        self.macro_desc = desc.clone();
                        self.macro_code = mac["gcode"].as_str().unwrap_or("").to_string();
                    }
                    if small(ui, "↓", format!("Move {name} down"), i + 1 < n) {
                        self.be.call_then("macro_move", json!({ "name": name, "index": i + 1 }), None, Some(refresh));
                    }
                    if small(ui, "↑", format!("Move {name} up"), i > 0) {
                        self.be.call_then("macro_move", json!({ "name": name, "index": i - 1 }), None, Some(refresh));
                    }
                    let action = format!("macro:{name}");
                    let key = cfg["shortcuts"][&action].as_str().unwrap_or("").to_string();
                    let text = if self.key_capture.as_deref() == Some(action.as_str()) { "Press a key…".to_string() } else if key.is_empty() { "Set key".into() } else { key.clone() };
                    if small(ui, &text, if key.is_empty() { format!("Shortcut for {name}") } else { format!("Shortcut for {name}: {key}") }, true) {
                        self.key_capture = Some(action);
                    }
                });
            });
            if self.confirm_macro_delete.as_deref() == Some(name.as_str()) {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Delete {name}?")).color(T.warn));
                    if ui.button("Yes, delete").clicked() {
                        self.confirm_macro_delete = None;
                        self.be.call_then("macro_delete", json!({ "name": name }), None, Some(refresh));
                    }
                    if ui.button("Keep").clicked() {
                        self.confirm_macro_delete = None;
                    }
                });
            }
        }
        if list.is_empty() {
            ui.label(RichText::new("No macros yet.").small().color(T.dim));
        }
        ui.separator();
        section(ui, if self.macro_old.is_some() { "Edit macro" } else { "New macro" });
        let l = ui.label("Name");
        ui.add(egui::TextEdit::singleline(&mut self.macro_name).hint_text("Name")).labelled_by(l.id);
        let l = ui.label("Description");
        ui.add(egui::TextEdit::singleline(&mut self.macro_desc).hint_text("What it does (optional)")).labelled_by(l.id);
        ui.horizontal(|ui| {
            let l = ui.label("G-code");
            ui.menu_button("Insert…", |ui| {
                for (label, text) in SNIPPETS {
                    if ui.button(*label).clicked() {
                        if !self.macro_code.is_empty() && !self.macro_code.ends_with('\n') && text.starts_with('%') {
                            self.macro_code.push('\n');
                        }
                        self.macro_code.push_str(text);
                    }
                }
            });
            let _ = l;
        });
        let l = ui.label(RichText::new("Use [ ] for math, for example G0 X[xmax + 5]. Lines starting with % are macro commands.").small().color(T.dim));
        ui.add(egui::TextEdit::multiline(&mut self.macro_code).code_editor().desired_rows(6).hint_text("G-code, e.g. G0 Z10")).labelled_by(l.id);
        ui.horizontal(|ui| {
            if btn(ui, "Save macro", !self.macro_name.trim().is_empty() && !self.macro_code.trim().is_empty()) {
                let mut a = json!({ "name": self.macro_name.trim(), "gcode": self.macro_code, "description": self.macro_desc });
                if let Some(o) = &self.macro_old {
                    a["old_name"] = json!(o);
                }
                self.be.call_then("macro_save", a, None, Some(refresh));
                self.macro_old = None;
                self.macro_name.clear();
                self.macro_desc.clear();
                self.macro_code.clear();
            }
            if (self.macro_old.is_some() || !self.macro_code.is_empty()) && ui.button("Cancel").clicked() {
                self.macro_old = None;
                self.macro_name.clear();
                self.macro_desc.clear();
                self.macro_code.clear();
            }
        });
        ui.separator();
        let mut bar = cfg["macro_bar"].as_bool().unwrap_or(false);
        if ui.checkbox(&mut bar, "Show a quick macro bar above the console").changed() {
            self.cfg_set(json!({ "macro_bar": bar }));
        }
    }

    /// Up to eight macro buttons for quick use.
    pub(super) fn macro_bar(&mut self, ui: &mut egui::Ui, idle: bool) {
        let list = self.macros_list();
        for mac in list.iter().take(8) {
            let name = mac["name"].as_str().unwrap_or("").to_string();
            let r = ui.add_enabled(idle, egui::Button::new(RichText::new(&name).size(12.0)).small());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, idle, format!("Quick macro {name}")));
            if r.clicked() {
                self.be.call("macro_run", json!({ "name": name }));
            }
        }
    }
}
