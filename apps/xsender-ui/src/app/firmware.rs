//! Firmware settings page: the backup schedule, sections, search, a grid of
//! typed inputs (key │ name │ value with its unit), changes held until
//! "Apply", snapshot compare and reset, import/export, firmware reset (both
//! after an automatic snapshot), and per-section tools (spindle, laser and
//! output tests, axis jog test, calibration, limit switch lights).

use crate::ui_kit;
use crate::ui_kit::badge;
use super::control::gated_btn;
use super::{btn, gate, App, Tab};
use crate::backend::Shared;
use crate::theme::{section, space, Tone, T};
use egui::{vec2, Align, Layout, RichText};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use xsender_core::state::{ConnState, MachineState};
use xsender_core::Target;

/// Firmware settings grid: the `$key` column and the value column (a field
/// with the unit inside it); the name takes the width between them.
const SETTING_KEY_W: f32 = 40.0;
const SETTING_VALUE_W: f32 = 120.0;
/// Narrowest number part of a value field.
const SETTING_NUMBER_MIN_W: f32 = 36.0;

/// How long a guarded write waits for its snapshot. Reading every setting
/// takes a second or two; much longer means the answer is lost.
const GUARD_TIME_LIMIT: Duration = Duration::from_secs(10);

/// The settings page a guarded write belongs to.
const FIRMWARE_PAGE: &str = "Firmware";

/// A firmware write that changes many settings at once (restore defaults,
/// import). It is sent only after a new settings snapshot is saved, so each
/// setting it changes shows "changed" with a Reset back to the old value.
#[derive(Clone, Debug)]
pub(super) struct GuardedWrite {
    pub op: &'static str,
    pub args: Value,
    /// Said, with the reason, when it is not sent ("Firmware defaults not
    /// restored").
    pub not_done: &'static str,
    /// When the person asked for it.
    started: Instant,
    /// The machine link it was asked for.
    target: Option<Target>,
    /// The answer to this write's own snapshot call.
    answer: Arc<Mutex<SnapshotAnswer>>,
}

/// Where the snapshot a [`GuardedWrite`] waits for is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum SnapshotAnswer {
    Waiting,
    Saved,
    Failed,
}

impl GuardedWrite {
    pub(super) fn new(op: &'static str, args: Value, not_done: &'static str, target: Option<Target>) -> GuardedWrite {
        GuardedWrite { op, args, not_done, started: Instant::now(), target, answer: Arc::new(Mutex::new(SnapshotAnswer::Waiting)) }
    }

    /// What to do now. `page_open`: the Firmware page is still the one
    /// shown; `target`: the link now; `write`: may the firmware be written.
    fn step(&self, page_open: bool, target: Option<&Target>, now: Instant, write: &gate::Gate) -> GuardStep {
        if let Some(why) = self.abandoned(page_open, target, now) {
            return GuardStep::Drop(format!("{}: {why}", self.not_done));
        }
        let answer = *self.answer.lock().unwrap();
        guard_step(self.not_done, answer == SnapshotAnswer::Saved, answer == SnapshotAnswer::Waiting, write)
    }

    /// Why the write no longer belongs to what the person sees: it was asked
    /// for on the Firmware page, for this link, a moment ago.
    fn abandoned(&self, page_open: bool, target: Option<&Target>, now: Instant) -> Option<&'static str> {
        if !page_open {
            Some("the Firmware page was closed before it was sent.")
        } else if target != self.target.as_ref() {
            Some("the machine link changed.")
        } else if now.saturating_duration_since(self.started) > GUARD_TIME_LIMIT {
            Some("the snapshot of the settings took too long.")
        } else {
            None
        }
    }
}

/// Hands the snapshot's answer to its [`GuardedWrite`]. The backend runs the
/// answer closure only on success and drops it, unrun, when the call fails;
/// so a drop while still waiting means the snapshot failed.
struct AnswerOnDrop(Arc<Mutex<SnapshotAnswer>>);

impl AnswerOnDrop {
    fn saved(self) {
        *self.0.lock().unwrap() = SnapshotAnswer::Saved;
    }
}

impl Drop for AnswerOnDrop {
    fn drop(&mut self) {
        let mut a = self.0.lock().unwrap();
        if *a == SnapshotAnswer::Waiting {
            *a = SnapshotAnswer::Failed;
        }
    }
}

/// What to do with a [`GuardedWrite`] this frame.
#[derive(Clone, Debug, PartialEq)]
pub enum GuardStep {
    /// The snapshot is still on its way.
    Wait,
    Send,
    /// Not sent, with the reason for the person.
    Drop(String),
}

/// Next step for a guarded write: `saved` – the snapshot answered; `waiting`
/// – its call is still running; `write` – may the firmware be written now
/// (checked again: the machine may have started something meanwhile).
pub fn guard_step(not_done: &str, saved: bool, waiting: bool, write: &gate::Gate) -> GuardStep {
    match (saved, waiting) {
        (true, _) if write.allowed() => GuardStep::Send,
        (true, _) => GuardStep::Drop(format!("{not_done}: {}", write.reason())),
        (false, true) => GuardStep::Wait,
        (false, false) => GuardStep::Drop(format!("{not_done}: the snapshot of the settings failed.")),
    }
}

/// A text field with the unit drawn inside it, after the number, so the
/// unit never wraps away from its value. Returns the text edit's response.
fn unit_field(ui: &mut egui::Ui, text: &mut String, unit: &str, password: bool) -> egui::Response {
    let v = ui.visuals().widgets.inactive;
    egui::Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .stroke(v.bg_stroke)
        .corner_radius(v.corner_radius)
        .inner_margin(egui::Margin::symmetric(space::XS as i8, space::XXS as i8))
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = space::XS;
                let unit_w = if unit.is_empty() { 0.0 } else { egui::WidgetText::from(RichText::new(unit).small()).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Small).size().x + space::XS };
                let w = (SETTING_VALUE_W - 2.0 * (space::XS + v.bg_stroke.width) - unit_w).max(SETTING_NUMBER_MIN_W);
                let r = ui.add(egui::TextEdit::singleline(text).frame(egui::Frame::NONE).margin(egui::Margin::ZERO).desired_width(w).align(egui::Align2::LEFT_CENTER).font(egui::TextStyle::Monospace).password(password));
                if !unit.is_empty() {
                    ui.label(RichText::new(unit).small().color(T.dim));
                }
                r
            })
            .inner
        })
        .inner
}

/// Value after a change to one bit of a bitfield.
pub fn set_bit(value: u64, bit: usize, on: bool) -> u64 {
    if on { value | (1 << bit) } else { value & !(1 << bit) }
}

impl App {
    /// Starts a guarded write of `op`: asks for a snapshot first;
    /// [`Self::guarded_write_tick`] sends it once that is saved.
    pub(super) fn start_guarded_write(&mut self, op: &'static str, args: Value, not_done: &'static str) {
        let target = self.frame_machine.as_ref().and_then(|m| m.connection.target.clone());
        let w = GuardedWrite::new(op, args, not_done, target);
        let answer = AnswerOnDrop(w.answer.clone());
        self.fw_guarded = Some(w);
        self.be.call_then("settings_snapshot", json!({}), None, Some(move |_: &mut Shared, _: &Value| answer.saved()));
    }

    /// Sends, keeps or drops the guarded write that waits for its snapshot.
    /// Runs every frame, whatever page is shown, so a write is never sent
    /// long after the person asked for it.
    pub(super) fn guarded_write_tick(&mut self, m: Option<&MachineState>) {
        let Some(w) = &self.fw_guarded else { return };
        let page_open = self.tab == Tab::Settings && self.settings_page == FIRMWARE_PAGE;
        let write = m.map(gate::machine_quiet).unwrap_or_else(|| gate::Gate::closed("Connect a machine first"));
        let step = w.step(page_open, m.and_then(|m| m.connection.target.as_ref()), Instant::now(), &write);
        if step == GuardStep::Wait {
            return;
        }
        let Some(w) = self.fw_guarded.take() else { return };
        match step {
            GuardStep::Send => self.be.call_then(w.op, w.args, None, Some(|s: &mut Shared, _: &Value| {
                s.slots.remove("settings");
            })),
            GuardStep::Drop(why) => self.be.shared.lock().unwrap().toast(why, true),
            GuardStep::Wait => {}
        }
    }

    /// "Back up firmware settings": an xsender setting, so it shows also
    /// while no machine is connected.
    fn backup_schedule(&mut self, ui: &mut egui::Ui) {
        let c = self.cfg();
        if !c.is_object() {
            return;
        }
        let opts = [("off", "Never"), ("every_connect", "Every connect"), ("daily", "Daily"), ("weekly", "Weekly"), ("monthly", "Monthly")];
        if let Some(v) = super::prefs::choices(ui, "Back up firmware settings", &c["settings_backup"], &opts, "Copies go to ~/.xsender/backups when you connect") {
            self.cfg_set(json!({ "settings_backup": v }));
        }
        ui_kit::help(ui, "Copies go to ~/.xsender/backups when you connect.");
        ui.separator();
    }

    pub(super) fn settings_firmware(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        self.backup_schedule(ui);
        let connected = m.connection.state == ConnState::Connected;
        if !connected {
            ui_kit::inset(ui, Tone::Warn, |ui| {
                ui.label(RichText::new("Not connected").family(crate::theme::ty::semibold()).color(T.warn));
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
                self.start_guarded_write("settings_import", json!({ "path": p.to_string_lossy() }), "Firmware settings not imported");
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
            self.restore_defaults_confirm(ui, &write);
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
        // One width for every row, so the columns line up; taken outside the
        // scroll area, whose content may run under its scroll bar.
        let row_w = ui.available_width();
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
                self.setting_row(ui, row, row_w, &write);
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

    /// "Restore every firmware setting to its default?" with Export first…
    /// inside; the restore goes after an automatic snapshot.
    fn restore_defaults_confirm(&mut self, ui: &mut egui::Ui, write: &gate::Gate) {
        ui_kit::inset(ui, Tone::Danger, |ui| {
            ui.add(egui::Label::new(RichText::new("Restore every firmware setting to its default?").family(crate::theme::ty::semibold()).color(T.err)).wrap());
            ui.add(egui::Label::new(RichText::new("xsender takes a snapshot first: afterwards each changed setting has a Reset button that puts its old value back.").small()).wrap());
            // The safe choices first; the risky one apart, on its own line
            // (the card has no room for all three in one), and in danger.
            ui.horizontal_wrapped(|ui| {
                if ui_kit::tone_btn(ui, "Keep my settings", Tone::Neutral, true).clicked() {
                    self.confirm_fw_reset = false;
                }
                if btn(ui, "Export first…", true)
                    && let Some(p) = rfd::FileDialog::new().set_file_name("firmware-settings.txt").save_file()
                {
                    self.be.call_toast("settings_export", json!({ "path": p.to_string_lossy() }), "Settings saved to a file");
                }
            });
            ui.add_space(space::S);
            if write.explain(ui_kit::tone_btn(ui, "Restore defaults", Tone::Danger, write.allowed())).clicked() {
                self.confirm_fw_reset = false;
                self.start_guarded_write("settings_restore_defaults", json!({}), "Firmware defaults not restored");
            }
        });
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

    /// One firmware setting as a grid row: `$key` │ name (with an "About"
    /// button when the board explains it) │ value, the unit inside the
    /// field. Input errors, "changed" with its Reset, and the unfolded
    /// explanation go on lines under the row, so the columns stay put.
    fn setting_row(&mut self, ui: &mut egui::Ui, row: &Value, row_w: f32, write: &gate::Gate) {
        let key = row["key"].as_u64().unwrap_or(0) as u32;
        let cur = row["value"].as_str().unwrap_or("").to_string();
        let shown = self.settings_pending.get(&key).cloned().unwrap_or_else(|| cur.clone());
        let name = row["name"].as_str().unwrap_or("").to_string();
        let help = row["help"].as_str().unwrap_or("").trim().to_string();
        let pending = self.settings_pending.contains_key(&key);
        let mut new: Option<String> = None;
        let mut bad: Option<String> = None;
        let gap = space::XS;
        let line_h = crate::theme::layout::current().small_h;
        let name_x = SETTING_KEY_W + gap;
        let value_x = (row_w - SETTING_VALUE_W).max(name_x + SETTING_NUMBER_MIN_W);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.add_sized(vec2(SETTING_KEY_W, line_h), egui::Label::new(RichText::new(format!("${key}")).text_style(crate::theme::ty::mono_small()).color(if pending { T.warn } else { T.dim })));
            let name_w = value_x - name_x - gap;
            ui.allocate_ui_with_layout(vec2(name_w, line_h), Layout::left_to_right(Align::Center), |ui| {
                ui.set_width(name_w);
                let about = !help.is_empty();
                let icon_w = if about { line_h + gap } else { 0.0 };
                ui.allocate_ui_with_layout(vec2(name_w - icon_w, line_h), Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(&name).small()).truncate()).on_hover_text(&name);
                });
                if about {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let open = self.fw_help_open.contains(&key);
                        let label = format!("About ${key}");
                        let r = ui_kit::icon_btn(ui, ui_kit::icons::Icon::Info, &label, true);
                        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, &label));
                        if r.clicked() && !self.fw_help_open.remove(&key) {
                            self.fw_help_open.insert(key);
                        }
                    });
                }
            });
            ui.allocate_ui_with_layout(vec2(SETTING_VALUE_W, line_h), Layout::left_to_right(Align::Center), |ui| {
                (new, bad) = self.setting_value(ui, row, &shown, &cur);
            });
        });
        let indent = |ui: &mut egui::Ui, x: f32, add: &mut dyn FnMut(&mut egui::Ui)| {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(x);
                add(ui);
            });
        };
        if let Some(b) = &bad {
            indent(ui, value_x, &mut |ui| {
                ui.label(RichText::new(b).small().color(T.err));
            });
        }
        if row["changed"] == json!(true) {
            indent(ui, value_x, &mut |ui| {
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
            });
        }
        if self.fw_help_open.contains(&key) && !help.is_empty() {
            indent(ui, name_x, &mut |ui| {
                ui.add(egui::Label::new(RichText::new(&help).small().color(T.dim)).wrap());
            });
        }
        if let Some(v) = new {
            if v == cur {
                self.settings_pending.remove(&key);
            } else {
                self.settings_pending.insert(key, v);
            }
        }
    }

    /// The value cell of a setting row: an input for its kind. Returns the
    /// new value when it changed, and why the typed text is refused.
    fn setting_value(&mut self, ui: &mut egui::Ui, row: &Value, shown: &str, cur: &str) -> (Option<String>, Option<String>) {
        let key = row["key"].as_u64().unwrap_or(0) as u32;
        let name = row["name"].as_str().unwrap_or("");
        let unit = row["unit"].as_str().unwrap_or("");
        let kind = row["kind"].as_str().unwrap_or("decimal");
        let opts: Vec<String> = row["options"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
        let as_num = shown.trim().parse::<f64>().unwrap_or(0.0) as u64;
        let mut new = None;
        let mut bad = None;
        match kind {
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
                let r = egui::ComboBox::from_id_salt(("fw_radio", key)).width(SETTING_VALUE_W - 2.0 * space::XS).selected_text(opts.get(i).cloned().unwrap_or_else(|| shown.to_string())).show_ui(ui, |ui| {
                    for (j, o) in opts.iter().enumerate() {
                        if ui_kit::menu_option(ui, i == j, o.as_str()).clicked() {
                            new = Some(j.to_string());
                        }
                    }
                });
                r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, name));
            }
            _ => {
                let e = self.settings_edit.entry(key as u64).or_insert_with(|| shown.to_string());
                let r = unit_field(ui, e, unit, kind == "password");
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, name));
                // Check numbers against the firmware's limits.
                bad = match kind {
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
                if bad.is_none() && r.changed() {
                    if *e != cur {
                        new = Some(e.clone());
                    } else {
                        self.settings_pending.remove(&key);
                    }
                }
            }
        }
        (new, bad)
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

#[cfg(test)]
mod tests {
    use super::{guard_step, GuardStep, GuardedWrite, SnapshotAnswer};
    use crate::app::gate::Gate;
    use crate::app::{App, Tab};
    use crate::backend::Backend;
    use egui_kittest::Harness;
    use serde_json::json;
    use std::time::{Duration, Instant};
    use xsender_core::state::{ConnState, MachineState};
    use xsender_core::Target;

    const NOT_DONE: &str = "Firmware defaults not restored";

    #[test]
    fn guarded_write_waits_for_its_snapshot() {
        assert_eq!(guard_step(NOT_DONE, false, true, &Gate::open()), GuardStep::Wait);
        assert_eq!(guard_step(NOT_DONE, true, false, &Gate::open()), GuardStep::Send);
    }

    #[test]
    fn guarded_write_dropped_when_the_snapshot_failed() {
        assert_eq!(guard_step(NOT_DONE, false, false, &Gate::open()), GuardStep::Drop("Firmware defaults not restored: the snapshot of the settings failed.".into()));
    }

    /// The machine started a job or a move while the snapshot was taken:
    /// the write is not sent, and the person reads why.
    #[test]
    fn guarded_write_dropped_when_the_machine_is_no_longer_quiet() {
        let busy = Gate::closed("A job is running");
        assert_eq!(guard_step(NOT_DONE, true, false, &busy), GuardStep::Drop("Firmware defaults not restored: A job is running".into()));
    }

    // ------------------------------------------------------------------
    // Review R1-S2 / R4-m4 (plan F3, X4): a restore or import that waits
    // for its snapshot is decided every frame, wherever the window is, and
    // it never waits for long or for another machine.

    const LINK: &str = "127.0.0.1:23";

    fn machine_on(address: &str) -> MachineState {
        let mut m = MachineState::default();
        m.connection.state = ConnState::Connected;
        m.connection.target = Some(Target::Tcp { address: address.into() });
        m.status.state = "Idle".into();
        m
    }

    fn status_of(m: &MachineState) -> serde_json::Value {
        json!({ "machine": m, "file": null, "zeroed_since_home": [false, false, false], "approvals": [], "policy": {} })
    }

    /// The window on Settings › Firmware, linked to `LINK`.
    fn firmware_page() -> Harness<'static, App> {
        let mut h = Harness::builder().with_size(egui::vec2(1600.0, 1000.0)).build_eframe(|cc| {
            let be = Backend::offline(cc.egui_ctx.clone());
            {
                let mut s = be.shared.lock().unwrap();
                s.status = Some(status_of(&machine_on(LINK)));
                let cfg = serde_json::to_value(xsender_core::config::Config::default()).unwrap();
                s.slots.insert("config".into(), cfg.clone());
                s.slots.insert("canned:config_get".into(), cfg);
                s.slots.insert("settings".into(), json!([]));
            }
            let mut app = App::with_backend(&cc.egui_ctx, be, Tab::Settings, None);
            app.settings_page = "Firmware";
            app
        });
        h.run_steps(3);
        h
    }

    /// A restore defaults that waits for its snapshot, as after the click.
    fn waiting_restore(h: &mut Harness<'static, App>) -> std::sync::Arc<std::sync::Mutex<SnapshotAnswer>> {
        let w = GuardedWrite::new("settings_restore_defaults", json!({}), NOT_DONE, Some(Target::Tcp { address: LINK.into() }));
        let answer = w.answer.clone();
        h.state_mut().fw_guarded = Some(w);
        answer
    }

    fn sent(h: &Harness<'static, App>) -> usize {
        h.state().be.shared.lock().unwrap().recorded.iter().filter(|(o, _)| o == "settings_restore_defaults").count()
    }

    fn toasts(h: &Harness<'static, App>) -> Vec<String> {
        h.state().be.shared.lock().unwrap().toasts.iter().map(|t| t.text.clone()).collect()
    }

    #[test]
    fn guarded_write_waits_while_its_snapshot_is_on_its_way() {
        let mut h = firmware_page();
        waiting_restore(&mut h);
        h.run_steps(4);
        assert!(h.state().fw_guarded.is_some(), "still waiting; toasts: {:?}", toasts(&h));
        assert_eq!(sent(&h), 0);
        assert!(toasts(&h).is_empty(), "{:?}", toasts(&h));
    }

    #[test]
    fn guarded_write_sent_once_when_its_snapshot_is_saved() {
        let mut h = firmware_page();
        let answer = waiting_restore(&mut h);
        h.run_steps(2);
        *answer.lock().unwrap() = SnapshotAnswer::Saved;
        h.run_steps(4);
        assert_eq!(sent(&h), 1, "toasts: {:?}", toasts(&h));
        assert!(h.state().fw_guarded.is_none());
    }

    /// The person left the Firmware page while the snapshot was taken: the
    /// write is dropped at once, with a message, and a late answer sends
    /// nothing – not hours later on the next visit (R1-S2).
    #[test]
    fn guarded_write_dropped_when_the_firmware_page_is_left() {
        let mut h = firmware_page();
        let answer = waiting_restore(&mut h);
        h.state_mut().tab = Tab::Control;
        h.run_steps(2);
        assert!(toasts(&h).contains(&format!("{NOT_DONE}: the Firmware page was closed before it was sent.")), "{:?}", toasts(&h));
        assert!(h.state().fw_guarded.is_none(), "dropped");
        *answer.lock().unwrap() = SnapshotAnswer::Saved;
        h.state_mut().tab = Tab::Settings;
        h.run_steps(4);
        assert_eq!(sent(&h), 0, "a late answer sends nothing");
    }

    #[test]
    fn guarded_write_dropped_when_the_snapshot_takes_too_long() {
        let mut h = firmware_page();
        waiting_restore(&mut h);
        let long_ago = Instant::now().checked_sub(super::GUARD_TIME_LIMIT + Duration::from_secs(1)).expect("the clock runs longer than the limit");
        h.state_mut().fw_guarded.as_mut().unwrap().started = long_ago;
        h.run_steps(2);
        assert!(toasts(&h).contains(&format!("{NOT_DONE}: the snapshot of the settings took too long.")), "{:?}", toasts(&h));
        assert!(h.state().fw_guarded.is_none());
        assert_eq!(sent(&h), 0);
    }

    /// The window was linked to another machine meanwhile: its settings
    /// were never snapshotted, so nothing is written to it.
    #[test]
    fn guarded_write_dropped_when_the_link_target_changes() {
        let mut h = firmware_page();
        let answer = waiting_restore(&mut h);
        h.run_steps(2);
        h.state().be.shared.lock().unwrap().status = Some(status_of(&machine_on("10.0.0.9:23")));
        *answer.lock().unwrap() = SnapshotAnswer::Saved;
        h.run_steps(3);
        assert!(toasts(&h).contains(&format!("{NOT_DONE}: the machine link changed.")), "{:?}", toasts(&h));
        assert_eq!(sent(&h), 0);
    }

    /// Each write waits for its own snapshot: the late answer of an earlier,
    /// dropped one does not send the next (R1-S2: own slot).
    #[test]
    fn answer_of_an_earlier_write_does_not_send_the_next() {
        let mut h = firmware_page();
        let first = waiting_restore(&mut h);
        h.state_mut().tab = Tab::Control;
        h.run_steps(2);
        h.state_mut().tab = Tab::Settings;
        h.run_steps(2);
        waiting_restore(&mut h);
        *first.lock().unwrap() = SnapshotAnswer::Saved;
        h.run_steps(4);
        assert_eq!(sent(&h), 0, "toasts: {:?}", toasts(&h));
        assert!(h.state().fw_guarded.is_some(), "the second still waits for its own snapshot");
    }
}
