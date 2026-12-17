//! Macros tab: run, add, edit (with rename), delete with a confirm, move up or
//! down, keyboard shortcuts, import and export, and a helper that inserts
//! macro variables. Also the quick macro bar shown above the console.

use crate::ui_kit::{self, icons::Icon};
use super::gate::{self, Gate};
use super::{btn, section, App};
use crate::backend::Shared;
use crate::theme::{layout, space, ty, Tone, T};
use egui::{vec2, Align, Layout, RichText};

/// Width of a macro's Run button.
const RUN_W: f32 = 64.0;
/// Width of a macro's ⋯ menu.
const MENU_W: f32 = 160.0;
/// Rough width of one character in the shortcut chip, to keep room for it.
const CHIP_CHAR_W: f32 = 7.0;
/// The mark on the macro whose text is in the edit form below.
const EDITING: &str = "Editing";
/// Help under the G-code field: what `[ ]` and a `%` line do, in the
/// person's words (UI plan F8).
const PERCENT_HELP: &str = "Use [ ] for math, for example G0 X[xmax + 5]. A line that starts with % is run by xsender and never sent to the machine: %wait waits until the machine stops, %name = value saves a value.";
use serde_json::{json, Value};
use xsender_core::state::MachineState;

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
];

/// Room a badge showing `text` takes in a macro row (a rough measure: the
/// name is cut to fit before the badges are laid out).
fn badge_room(text: &str) -> f32 {
    text.chars().count() as f32 * CHIP_CHAR_W + space::L
}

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
        let free = gate::machine_free(m);
        let list = self.macros_list();
        let cfg = self.cfg();
        ui.horizontal(|ui| {
            section(ui, "Macros");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui_kit::btn_sm(ui, "Export…", true).clicked()
                    && let Some(p) = rfd::FileDialog::new().set_file_name("xsender-macros.json").save_file()
                {
                    self.be.call_toast("macro_export", json!({ "path": p.to_string_lossy() }), "Macros saved");
                }
                if ui_kit::btn_sm(ui, "Import…", true).clicked()
                    && let Some(p) = rfd::FileDialog::new().add_filter("Macros", &["json"]).pick_file()
                {
                    self.be.call_then("macro_import", json!({ "path": p.to_string_lossy() }), None, Some(refresh));
                }
            });
        });
        let n = list.len();
        // Run is off while the machine is busy: say why, for touch screens
        // where the tooltip never shows (UX-L1).
        if !list.is_empty() && !free.allowed() {
            ui_kit::off_line(ui, "Run is off", free.reason());
        }
        for (i, mac) in list.iter().enumerate() {
            self.macro_row(ui, mac, i, n, &free, &cfg);
        }
        if list.is_empty() {
            ui.label(RichText::new("No macros yet.").small().color(T.dim));
        }
        ui.separator();
        section(ui, if self.macro_old.is_some() { "Edit macro" } else { "New macro" });
        // The same label column as the other forms, fields to the card's
        // right edge (VD-19).
        let name = ui_kit::form_row_with(ui, "Name", |ui, l| ui.add(egui::TextEdit::singleline(&mut self.macro_name).desired_width(ui.available_width()).hint_text("e.g. Probe corner")).labelled_by(l));
        // Edit fills this form at the foot of the tab: bring it into view
        // and put the cursor in the name, so the click visibly did something.
        if std::mem::take(&mut self.macro_focus) {
            name.request_focus();
            name.scroll_to_me(Some(egui::Align::Center));
        }
        ui_kit::form_row_with(ui, "Description", |ui, l| {
            ui.add(egui::TextEdit::singleline(&mut self.macro_desc).desired_width(ui.available_width()).hint_text("What it does (optional)")).labelled_by(l);
        });
        ui_kit::form_row(ui, "G-code", |ui| {
            ui.menu_button("Insert…", |ui| {
                for (label, text) in SNIPPETS {
                    if ui_kit::menu_item(ui, *label, true).clicked() {
                        if !self.macro_code.is_empty() && !self.macro_code.ends_with('\n') && text.starts_with('%') {
                            self.macro_code.push('\n');
                        }
                        self.macro_code.push_str(text);
                    }
                }
            });
        });
        let l = ui.label(RichText::new(PERCENT_HELP).small().color(T.dim));
        ui.add(egui::TextEdit::multiline(&mut self.macro_code).code_editor().desired_width(ui.available_width()).desired_rows(6).hint_text("G0 Z10")).labelled_by(l.id);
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
            if (self.macro_old.is_some() || !self.macro_code.is_empty()) && btn(ui, "Cancel", true) {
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

    /// One macro: name and description on two lines, the shortcut as a chip,
    /// Run on the right and the other actions in a ⋯ menu.
    fn macro_row(&mut self, ui: &mut egui::Ui, mac: &Value, i: usize, n: usize, free: &Gate, cfg: &Value) {
        let name = mac["name"].as_str().unwrap_or("").to_string();
        let desc = mac["description"].as_str().unwrap_or("").to_string();
        let gcode = mac["gcode"].as_str().unwrap_or("").to_string();
        let action = format!("macro:{name}");
        let key = cfg["shortcuts"][&action].as_str().unwrap_or("").to_string();
        let capturing = self.key_capture.as_deref() == Some(action.as_str());
        // One fixed row height, with or without a description, and every
        // part centred on it: the text block, Run and ⋯ share a centre line.
        // (A `horizontal` row is at least `interact_size.y` tall.)
        let name_h = ui.spacing().interact_size.y.max(ui.text_style_height(&egui::TextStyle::Body));
        let desc_h = ui.spacing().item_spacing.y + ui.text_style_height(&egui::TextStyle::Small);
        let row_h = (name_h + desc_h).max(layout::current().control_h);
        let text_h = if desc.is_empty() { name_h } else { name_h + desc_h };
        let row_w = ui.available_width();
        ui.allocate_ui_with_layout(vec2(row_w, row_h), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_size(vec2(row_w, row_h));
            // Run and ⋯ take the right end; the text gets what is left.
            let right = RUN_W + layout::current().small_h + 2.0 * ui.spacing().item_spacing.x;
            let text_w = (ui.available_width() - right).max(80.0);
            ui.allocate_ui_with_layout(vec2(text_w, text_h), Layout::top_down(Align::Min), |ui| {
                ui.set_width(text_w);
                ui.horizontal(|ui| {
                    let chip = if capturing { Some("Press a key…".to_string()) } else { (!key.is_empty()).then(|| key.clone()) };
                    // The row whose macro is in the edit form says so (F8).
                    let editing = self.macro_old.as_deref() == Some(name.as_str());
                    let marks_w = chip.as_deref().map(badge_room).unwrap_or(0.0) + if editing { badge_room(EDITING) } else { 0.0 };
                    ui.scope(|ui| {
                        ui.set_max_width((ui.available_width() - marks_w).max(40.0));
                        let r = ui.add(egui::Label::new(RichText::new(&name).strong()).truncate());
                        let _ = r.on_hover_text(&name);
                    });
                    if editing {
                        ui_kit::badge(ui, EDITING, T.accent);
                    }
                    if let Some(c) = chip {
                        let r = ui_kit::badge(ui, &c, if capturing { T.warn } else { T.dim });
                        let label = if capturing { format!("Shortcut for {name}: press a key") } else { format!("Shortcut for {name}: {key}") };
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &label));
                    }
                });
                if !desc.is_empty() {
                    let r = ui.add(egui::Label::new(RichText::new(&desc).text_style(egui::TextStyle::Small).color(T.dim)).truncate());
                    let _ = r.on_hover_text(&desc);
                }
            });
            // The program Run's tone: Run starts the machine, wherever it is (E6).
            let r = ui_kit::tone_btn_sized(ui, "Run", Tone::Ok, free.allowed(), vec2(RUN_W, layout::current().control_h));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, free.allowed(), format!("Run {name}")));
            let r = if free.allowed() { ui_kit::tip(r, RichText::new(&gcode).monospace()) } else { free.explain(r) };
            if r.clicked() {
                self.be.call("macro_run", json!({ "name": name }));
            }
            let more = ui_kit::icon_btn(ui, Icon::More, &format!("More actions for {name}"), true);
            egui::Popup::menu(&more).show(|ui| {
                ui.set_min_width(MENU_W);
                if ui_kit::menu_item(ui, "Edit", true).clicked() {
                    self.macro_name = name.clone();
                    self.macro_old = Some(name.clone());
                    self.macro_desc = desc.clone();
                    self.macro_code = gcode.clone();
                    self.macro_focus = true;
                }
                let set = if key.is_empty() { "Set key" } else { "Change key" };
                if ui_kit::menu_item(ui, set, true).clicked() {
                    self.key_capture = Some(action.clone());
                }
                if ui_kit::menu_item(ui, "Move up", i > 0).clicked() {
                    self.be.call_then("macro_move", json!({ "name": name, "index": i - 1 }), None, Some(refresh));
                }
                if ui_kit::menu_item(ui, "Move down", i + 1 < n).clicked() {
                    self.be.call_then("macro_move", json!({ "name": name, "index": i + 1 }), None, Some(refresh));
                }
                ui.separator();
                // A danger outline: red text on a neutral fill is below
                // 4.5:1 at rest and on hover (VD-02). As wide as the menu,
                // after the separator, so it reads as the menu's last item
                // rather than a stray button (VD L-4).
                let size = vec2(ui.available_width(), layout::current().small_h);
                if ui_kit::tone_btn_styled(ui, "Delete…", Tone::DangerOutline, true, size, egui::TextStyle::Button).clicked() {
                    self.confirm_macro_delete = Some(name.clone());
                }
            });
        });
        if self.confirm_macro_delete.as_deref() == Some(name.as_str()) {
            ui_kit::inset(ui, Tone::Danger, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("Delete {name}?")).color(T.warn));
                    if btn(ui, "Keep", true) {
                        self.confirm_macro_delete = None;
                    }
                    ui.add_space(space::M);
                    if ui_kit::tone_btn(ui, "Yes, delete", Tone::Danger, true).clicked() {
                        self.confirm_macro_delete = None;
                        self.be.call_then("macro_delete", json!({ "name": name }), None, Some(refresh));
                    }
                });
            });
        }
        ui.add_space(space::XS);
    }

    /// Up to eight macro buttons for quick use; they run only while the
    /// machine is free, like the Run buttons on the Macros tab.
    pub(super) fn macro_bar(&mut self, ui: &mut egui::Ui, free: &Gate) {
        let list = self.macros_list();
        for mac in list.iter().take(8) {
            let name = mac["name"].as_str().unwrap_or("").to_string();
            let r = ui_kit::btn_sm(ui, RichText::new(&name).size(ty::SMALL), free.allowed());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, free.allowed(), format!("Quick macro {name}")));
            if free.explain(r).clicked() {
                self.be.call("macro_run", json!({ "name": name }));
            }
        }
    }
}
