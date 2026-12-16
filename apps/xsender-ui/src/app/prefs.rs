//! Settings pages for xsender itself (General, Jogging, Spindle and coolant,
//! Jobs and files, Notifications) and the keyboard shortcut table.

use crate::ui_kit;
use super::App;
use crate::keymap::{self, ACTIONS};
use crate::theme::{space, Tone, T};
use egui::{vec2, Align, Layout, RichText};
use serde_json::{json, Value};

/// A key on the keyboard map.
const KEY_CAP: egui::Vec2 = vec2(22.0, 20.0);

/// Width of the key button in the shortcut list.
const CHORD_W: f32 = 110.0;

/// Said after "Reset preferences": where the copy of the old ones went
/// (`config_reset` names the file after the time).
const RESET_DONE: &str = "Preferences reset. The old ones are saved in the xsender folder (config-before-reset-…).";

/// Said in the Reset preferences confirm: the reset also turns on the
/// shortcuts that were off, among them the jog and Go to keys.
const SHORTCUTS_BACK_ON: &str = "Keyboard shortcuts come back on, including the keys that move the machine.";

/// Hold delay the Touch preset sets (ms).
const TOUCH_HOLD_MS: u64 = 600;

/// A labelled settings row: the label in the form column when it fits,
/// otherwise on its own line above the control (never truncated, so the
/// whole label stays readable and searchable). Unnamed inputs the row adds
/// are labelled by the label.
pub(super) fn field<R>(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    field_id(ui, label, |ui, id| ui.label_inputs_by(id, add))
}

/// `field` that hands the label's id to `add`, for inputs that carry a text
/// of their own (a `DragValue`) and so need an explicit `labelled_by`.
pub(super) fn field_id<R>(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui, egui::Id) -> R) -> R {
    let w = egui::WidgetText::from(RichText::new(label)).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body).size().x;
    if w <= ui_kit::FORM_LABEL_W - space::XS {
        return ui
            .horizontal(|ui| {
                let h = crate::theme::layout::current().control_h;
                let id = ui
                    .allocate_ui_with_layout(vec2(ui_kit::FORM_LABEL_W, h), Layout::left_to_right(Align::Center), |ui| {
                        ui.set_min_width(ui_kit::FORM_LABEL_W);
                        ui.label(RichText::new(label).color(T.dim)).id
                    })
                    .inner;
                add(ui, id)
            })
            .inner;
    }
    let l = ui.add(egui::Label::new(RichText::new(label).color(T.dim)).wrap());
    ui.horizontal_wrapped(|ui| add(ui, l.id)).inner
}

/// A row of choices (chips) after a label, kept whole; returns the picked
/// value.
pub(super) fn choices<'a>(ui: &mut egui::Ui, label: &str, current: &Value, opts: &[(&'a str, &str)], tip: &str) -> Option<&'a str> {
    let mut pick = None;
    choice_row(ui, label, |ui| {
        for (v, t) in opts {
            let r = ui_kit::choice(ui, *current == json!(v), t);
            let r = if tip.is_empty() { r } else { r.on_hover_text(tip) };
            if r.clicked() {
                pick = Some(*v);
            }
        }
    });
    pick
}

/// A labelled choice group that never breaks between its options (reviews
/// R8-S3, R7-M2): on the label's line, after the label in the form column,
/// when it fits there; else whole on the next line. Only a group wider than
/// the whole row wraps, from the start of its own line. One alignment per
/// card (the `ui` the rows share): if any group of it goes under its label,
/// all do. The group's width and the card's alignment are the ones drawn
/// last pass, so after a change they settle one pass later. Options the
/// group adds are labelled by the label.
pub(super) fn choice_row<R>(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    // Kept per place: one label can be drawn in two places ("3D background"
    // in Settings and in the view menu), each with its own room. Sibling
    // `Ui`s share a scope id, so the place is the card's own `unique_id`:
    // stable while the page above it keeps its shape, and a change only
    // measures the group once more.
    let key = ui.unique_id().with(("prefs::choice_row", label));
    let group_w: f32 = ui.ctx().data(|d| d.get_temp(key)).unwrap_or(0.0);
    let label_w = egui::WidgetText::from(RichText::new(label)).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body).size().x;
    let fits = label_w <= ui_kit::FORM_LABEL_W - space::XS && ui_kit::FORM_LABEL_W + ui.spacing().item_spacing.x + group_w <= ui.available_width();
    // Every row notes its answer, also one that goes under its label.
    let others_under = other_row_under(ui, label, fits);
    let beside = fits && !others_under;
    let (r, drawn_w) = if beside {
        ui.horizontal(|ui| {
            let h = crate::theme::layout::current().control_h;
            let id = ui
                .allocate_ui_with_layout(vec2(ui_kit::FORM_LABEL_W, h), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_min_width(ui_kit::FORM_LABEL_W);
                    ui.label(RichText::new(label).color(T.dim)).id
                })
                .inner;
            let g = ui.horizontal(|ui| ui.label_inputs_by(id, add));
            (g.inner, g.response.rect.width())
        })
        .inner
    } else {
        let id = ui.add(egui::Label::new(RichText::new(label).color(T.dim)).wrap()).id;
        if group_w > ui.available_width() {
            // Wrapped, the group is as wide as the row: its own width stays
            // the one measured on one line.
            return ui.horizontal_wrapped(|ui| ui.label_inputs_by(id, add)).inner;
        }
        let g = ui.horizontal(|ui| ui.label_inputs_by(id, add));
        (g.inner, g.response.rect.width())
    };
    if (drawn_w - group_w).abs() > 0.5 {
        ui.ctx().data_mut(|d| d.insert_temp(key, drawn_w));
        ui.ctx().request_discard("a choice group changed width");
    }
    r
}

/// Each choice row of one card (`choice_row`), by its label: whether its
/// group fits beside the label, and the pass it was drawn in.
#[derive(Clone, Default)]
struct CardRows(std::collections::HashMap<String, (bool, u64)>);

/// Notes whether the choice row `label` of this card `fits` beside its
/// label, and says whether another row of the card, drawn this pass or the
/// last, does not: then every group of the card goes under its label. A row
/// left out of the last pass (a settings search hides it) does not count.
fn other_row_under(ui: &egui::Ui, label: &str, fits: bool) -> bool {
    let card = ui.unique_id().with("prefs::choice_rows");
    let pass = ui.ctx().cumulative_pass_nr();
    let (changed, under) = ui.ctx().data_mut(|d| {
        let rows = d.get_temp_mut_or_default::<CardRows>(card);
        let changed = rows.0.insert(label.to_owned(), (fits, pass)).map(|(f, _)| f) != Some(fits);
        let under = rows.0.iter().any(|(l, (f, drawn))| l != label && !f && drawn + 1 >= pass);
        (changed, under)
    });
    if changed {
        // The rows drawn before this one in the card took the old answer.
        ui.ctx().request_discard("a choice row changed its alignment");
    }
    under
}

impl App {
    /// Settings › General: display, connection, backups.
    pub(super) fn settings_general(&mut self, ui: &mut egui::Ui) {
        let c = self.cfg();
        self.settings_group(ui, "Position", |me, ui| {
            if me.row_shown(ui, "Decimals") {
                field_id(ui, "Decimals", |ui, l| {
                    let mut d = c["dro_decimals"].as_u64().unwrap_or(3);
                    if ui.add(egui::DragValue::new(&mut d).range(1..=4)).labelled_by(l).on_hover_text("Decimal places in the position read-out").changed() {
                        me.cfg_set(json!({ "dro_decimals": d }));
                    }
                });
            }
        });
        self.display_settings(ui, &c);
        self.settings_group(ui, "Connection", |me, ui| {
            let mut auto = c["auto_reconnect"].as_bool().unwrap_or(false);
            if me.row_shown(ui, "Reconnect to the last machine on start") && ui.checkbox(&mut auto, "Reconnect to the last machine on start").changed() {
                me.cfg_set(json!({ "auto_reconnect": auto }));
            }
            if me.row_shown(ui, "If the board does not say, assume")
                && let Some(v) = choices(ui, "If the board does not say, assume", &c["fallback_firmware"], &[("grbl", "Grbl"), ("grbl_hal", "grblHAL")], "")
            {
                me.cfg_set(json!({ "fallback_firmware": v }));
            }
            let mut trace = c["trace_log"].as_bool().unwrap_or(false);
            if me.row_shown(ui, "Write controller traffic to a log file")
                && ui.checkbox(&mut trace, "Write controller traffic to a log file").on_hover_text("For troubleshooting: ~/.xsender/logs/").changed()
            {
                me.cfg_set(json!({ "trace_log": trace }));
            }
        });
        self.settings_group(ui, "Preferences", |me, ui| {
            if !me.row_shown(ui, "Export, import or reset preferences") {
                return;
            }
            ui.horizontal_wrapped(|ui| {
                if ui_kit::btn_sm(ui, "Export preferences…", true).clicked()
                    && let Some(p) = rfd::FileDialog::new().set_file_name("xsender-preferences.toml").save_file()
                {
                    me.be.call_toast("config_export", json!({ "path": p.to_string_lossy() }), "Preferences saved");
                }
                if ui_kit::btn_sm(ui, "Import preferences…", true).clicked()
                    && let Some(p) = rfd::FileDialog::new().add_filter("Preferences", &["toml"]).pick_file()
                {
                    me.be.call_then("config_import", json!({ "path": p.to_string_lossy() }), None, Some(|s: &mut crate::backend::Shared, _: &Value| {
                        s.slots.remove("config");
                        s.toast("Preferences loaded", false);
                    }));
                }
                if ui_kit::btn_sm(ui, "Reset preferences…", true).clicked() && !me.confirm_prefs_reset {
                    me.confirm_prefs_reset = true;
                    me.prefs_reset_reveal = true;
                }
            });
            if me.confirm_prefs_reset {
                me.prefs_reset_confirm(ui);
            }
        });
    }

    /// "Reset the window's look, notifications and keyboard?" with what goes
    /// back to the defaults and what stays (the daemon's own lists), scrolled
    /// into view when it opens.
    fn prefs_reset_confirm(&mut self, ui: &mut egui::Ui) {
        let r = ui_kit::inset(ui, Tone::Warn, |ui| {
            ui.add(egui::Label::new(RichText::new("Reset the window's look, notifications and keyboard?").family(crate::theme::ty::semibold()).color(T.text)).wrap());
            for (head, items) in [("Goes back to the defaults:", &xsender_core::config::PREFERENCES_RESET[..]), ("Stays as it is:", &xsender_core::config::PREFERENCES_KEPT[..])] {
                ui.add_space(space::XS);
                ui.label(RichText::new(head).small().color(T.dim));
                for item in items {
                    ui.add(egui::Label::new(RichText::new(format!("• {item}")).small().color(T.text)).wrap());
                }
            }
            ui.add_space(space::XS);
            // Review R3-m2: shortcuts may be off on purpose, so a machine
            // is not moved by a stray key; the reset turns them all on.
            ui.add(egui::Label::new(RichText::new(SHORTCUTS_BACK_ON).small().color(T.text)).wrap());
            ui.add(egui::Label::new(RichText::new("A copy of the preferences is saved in the xsender folder first.").small().color(T.text)).wrap());
            ui.horizontal(|ui| {
                if ui_kit::tone_btn(ui, "Cancel", Tone::Neutral, true).clicked() {
                    self.confirm_prefs_reset = false;
                }
                ui.add_space(space::M);
                // Warn, not Danger: no machine setting changes, and a copy is kept.
                if ui_kit::tone_btn(ui, "Yes, reset preferences", Tone::Warn, true).clicked() {
                    self.confirm_prefs_reset = false;
                    self.be.call_then("config_reset", json!({}), None, Some(|s: &mut crate::backend::Shared, _: &Value| {
                        s.slots.remove("config");
                        s.toast(RESET_DONE, false);
                    }));
                }
            });
        });
        if std::mem::take(&mut self.prefs_reset_reveal) {
            r.response.scroll_to_me(Some(Align::Max));
        }
    }

    /// Settings › Jogging: hold delay and the three presets.
    pub(super) fn settings_jogging(&mut self, ui: &mut egui::Ui) {
        let c = self.cfg();
        self.settings_group(ui, "Continuous jog", |me, ui| {
            if !me.row_shown(ui, "Hold to jog continuously after") {
                return;
            }
            field_id(ui, "Hold to jog continuously after", |ui, l| {
                let mut ms = c["jog_hold_ms"].as_u64().unwrap_or(250);
                if ui.add(egui::DragValue::new(&mut ms).range(100..=2000).speed(10).suffix(" ms")).labelled_by(l).changed() {
                    me.cfg_set(json!({ "jog_hold_ms": ms }));
                }
                // A touch screen (or gloves) needs a longer press before a tap
                // turns into a continuous jog. Sets your value; the default stays.
                let r = ui_kit::btn_sm(ui, "Touch preset", true);
                if ui_kit::tip(r, format!("Hold {TOUCH_HOLD_MS} ms before a jog key moves continuously (touch screens, gloves)")).clicked() {
                    me.cfg_set(json!({ "jog_hold_ms": TOUCH_HOLD_MS }));
                }
            });
        });
        self.settings_group(ui, "Presets", |me, ui| {
            if !me.row_shown(ui, "Jog presets: rapid, normal, precise") {
                return;
            }
            egui::Grid::new("jog_presets").num_columns(5).spacing(vec2(space::S, space::XS)).show(ui, |ui| {
                for h in ["", "XY mm", "Z mm", "A °", "Feed"] {
                    ui.label(RichText::new(h).small().color(T.dim));
                }
                ui.end_row();
                for p in ["rapid", "normal", "precise"] {
                    let name = format!("{}{}", p[..1].to_uppercase(), &p[1..]);
                    ui.label(&name);
                    for (k, max, col) in [("xy", 1000.0, "XY step"), ("z", 500.0, "Z step"), ("a", 360.0, "A step"), ("feed", 20000.0, "feed")] {
                        let mut v = c["jog"][p][k].as_f64().unwrap_or(0.0);
                        let r = ui.add(egui::DragValue::new(&mut v).range(0.001..=max).speed(0.1).max_decimals(3));
                        r.widget_info(|| egui::WidgetInfo::slider(true, v, format!("{name} {col}")));
                        if r.changed() {
                            me.cfg_set(json!({ "jog": { p: { k: v } } }));
                        }
                    }
                    ui.end_row();
                }
            });
        });
        self.settings_about(ui, "jogging", "Stopping jogs at the machine travel is a safety rule: it is in Settings › Safety.");
    }

    /// Settings › Spindle and coolant: panels, spindle wait, laser.
    pub(super) fn settings_spindle(&mut self, ui: &mut egui::Ui) {
        let c = self.cfg();
        self.settings_group(ui, "Panels", |me, ui| {
            for (k, label) in [("show_spindle", "Show the spindle or laser panel"), ("show_coolant", "Show the coolant panel"), ("spindle_slider", "Set spindle speed with a slider")] {
                let mut v = c[k].as_bool().unwrap_or(k != "spindle_slider");
                if me.row_shown(ui, label) && ui.checkbox(&mut v, label).changed() {
                    me.cfg_set(json!({ k: v }));
                }
            }
        });
        self.settings_group(ui, "Spindle", |me, ui| {
            if !me.row_shown(ui, "Wait after spindle start") {
                return;
            }
            ui.horizontal(|ui| {
                let mut d = c["spindle_dwell"].as_bool().unwrap_or(false);
                if ui.checkbox(&mut d, "Wait after spindle start").on_hover_text("Adds a pause (G4) after M3/M4 so the spindle reaches speed").changed() {
                    me.cfg_set(json!({ "spindle_dwell": d }));
                }
                let mut s = c["spindle_delay_s"].as_f64().unwrap_or(3.0);
                let r = ui.add(egui::DragValue::new(&mut s).range(0.0..=60.0).speed(0.1).suffix(" s"));
                r.widget_info(|| egui::WidgetInfo::slider(true, s, "Spindle wait seconds"));
                if r.changed() {
                    me.cfg_set(json!({ "spindle_delay_s": s }));
                }
            });
        });
        self.settings_group(ui, "Laser", |me, ui| {
            if me.row_shown(ui, "Laser offset from the spindle") {
                field(ui, "Laser offset from the spindle", |ui| {
                    let off = c["laser_offset"].as_array().cloned().unwrap_or_default();
                    let get = |i: usize| off.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0);
                    for (i, ax) in ["X", "Y"].iter().enumerate() {
                        let mut v = get(i);
                        let r = ui.add(egui::DragValue::new(&mut v).range(-500.0..=500.0).speed(0.1).prefix(format!("{ax} ")).suffix(" mm"));
                        r.widget_info(|| egui::WidgetInfo::slider(true, v, format!("Laser offset {ax}")));
                        if r.changed() {
                            let mut o = [get(0), get(1)];
                            o[i] = v;
                            me.cfg_set(json!({ "laser_offset": o }));
                        }
                    }
                });
            }
            if me.row_shown(ui, "Laser on during outline") {
                field_id(ui, "Laser on during outline", |ui, l| {
                    let mut p = c["laser_outline_power"].as_f64().unwrap_or(0.0);
                    let r = ui.add(egui::DragValue::new(&mut p).range(0.0..=100.0).speed(0.5).suffix(" %")).labelled_by(l)
                        .on_hover_text("Laser mode only. Traces the outline with the laser on at this power, so you can see it on the work. 0 = off. Default: 0");
                    if r.drag_stopped() || r.lost_focus() || (r.changed() && !r.dragged()) {
                        me.cfg_set(json!({ "laser_outline_power": p }));
                    }
                });
            }
        });
    }

    /// Settings › Jobs and files: watch folder, check on load, work offset at
    /// job end, automations.
    pub(super) fn settings_jobs(&mut self, ui: &mut egui::Ui) {
        let c = self.cfg();
        self.settings_group(ui, "Files", |me, ui| {
            if me.row_shown(ui, "Watch folder") {
                field_id(ui, "Watch folder", |ui, l| {
                    let buf = me.tc_code.entry("watch_dir".into()).or_insert_with(|| c["watch_dir"].as_str().unwrap_or("").to_string());
                    let w = ui.available_width().min(220.0);
                    let r = ui.add(egui::TextEdit::singleline(buf).hint_text("/path/to/jobs").desired_width(w)).labelled_by(l)
                        .on_hover_text("Files saved here by your CAM program show under Watched in the program card. Default: none");
                    if r.lost_focus() {
                        let v = buf.clone();
                        me.cfg_set(json!({ "watch_dir": v }));
                    }
                });
            }
            let mut col = c["check_on_load"].as_bool().unwrap_or(false);
            if me.row_shown(ui, "Test every file in check mode when it loads")
                && ui.checkbox(&mut col, "Test every file in check mode when it loads").on_hover_text("The controller reads each line without moving ($C)").changed()
            {
                me.cfg_set(json!({ "check_on_load": col }));
            }
        });
        self.settings_group(ui, "Job end", |me, ui| {
            let mut revert = c["revert_wcs_at_end"].as_bool().unwrap_or(false);
            if me.row_shown(ui, "Let M2/M30 switch back to G54 at job end")
                && ui.checkbox(&mut revert, "Let M2/M30 switch back to G54 at job end").on_hover_text("Off: xsender puts back the work offset the job started in").changed()
            {
                me.cfg_set(json!({ "revert_wcs_at_end": revert }));
            }
        });
        self.settings_group(ui, "Automations", |me, ui| {
            if !me.row_shown(ui, "Job automations") {
                return;
            }
            egui::CollapsingHeader::new("Job automations").id_salt("automations").show(ui, |ui| {
                ui_kit::help(ui, "G-code sent when a job starts, pauses, resumes or ends. Leave empty to send nothing.");
                for (k, label) in [("on_start", "At job start"), ("on_pause", "At pause"), ("on_resume", "At resume"), ("on_stop", "At job end or stop")] {
                    let cur = c["automations"][k].as_str().unwrap_or("").to_string();
                    let buf = me.auto_edit.entry(k.to_string()).or_insert_with(|| cur.clone());
                    ui.label(RichText::new(label).small());
                    let r = ui.add(egui::TextEdit::multiline(buf).code_editor().desired_rows(2).desired_width(f32::INFINITY));
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label));
                    if r.lost_focus() && *buf != cur {
                        let v = buf.clone();
                        me.cfg_set(json!({ "automations": { k: v } }));
                    }
                }
            });
        });
    }

    /// Settings › Notifications: pop-up messages and sounds.
    pub(super) fn settings_notifications(&mut self, ui: &mut egui::Ui) {
        let c = self.cfg();
        self.settings_group(ui, "Pop-up messages", |me, ui| {
            if me.row_shown(ui, "Pop-up messages") {
                let opts = [("timed", "Hide after a time"), ("until_closed", "Keep until closed"), ("off", "Off")];
                let cur = if c["toast_mode"].is_string() { c["toast_mode"].clone() } else { json!("timed") };
                if let Some(v) = choices(ui, "Pop-up messages", &cur, &opts, "Errors always stay in the alert banner or Notifications, even when pop-ups are off") {
                    me.cfg_set(json!({ "toast_mode": v }));
                }
            }
            if me.row_shown(ui, "Show messages for") {
                field_id(ui, "Show messages for", |ui, l| {
                    let mut secs = c["toast_seconds"].as_f64().unwrap_or(5.0);
                    let r = ui.add(egui::DragValue::new(&mut secs).range(1.0..=60.0).suffix(" s")).labelled_by(l);
                    if r.drag_stopped() || r.lost_focus() || (r.changed() && !r.dragged()) {
                        me.cfg_set(json!({ "toast_seconds": secs }));
                    }
                });
            }
        });
        self.settings_group(ui, "Sounds", |me, ui| {
            let mut on = c["sounds_on"].as_bool().unwrap_or(true);
            if me.row_shown(ui, "Play sounds") && ui.checkbox(&mut on, "Play sounds").changed() {
                me.cfg_set(json!({ "sounds_on": on }));
            }
            let off: Vec<String> = serde_json::from_value(c["sounds_off"].clone()).unwrap_or_default();
            for (cue, label) in crate::sound::CUES {
                if !me.row_shown(ui, label) {
                    continue;
                }
                ui.add_enabled_ui(on, |ui| {
                    ui.horizontal(|ui| {
                        let mut this = !off.iter().any(|o| o == cue);
                        if ui.checkbox(&mut this, *label).changed() {
                            let mut o = off.clone();
                            o.retain(|x| x != cue);
                            if !this {
                                o.push(cue.to_string());
                            }
                            me.cfg_set(json!({ "sounds_off": o }));
                        }
                        let r = ui_kit::btn_sm(ui, "Test", true);
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Test sound: {label}")));
                        if r.clicked() {
                            me.sound(cue);
                        }
                    });
                });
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
                if ui_kit::btn_sm(ui, "Enable all", true).clicked() {
                    self.cfg_set(json!({ "shortcuts_disabled": [] }));
                }
                if ui_kit::btn_sm(ui, "Disable all", true).clicked() {
                    let all: Vec<&str> = ACTIONS.iter().map(|a| a.id).collect();
                    self.cfg_set(json!({ "shortcuts_disabled": all }));
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            if ui_kit::btn_sm(ui, "Export…", true).clicked()
                && let Some(p) = rfd::FileDialog::new().set_file_name("xsender-shortcuts.json").save_file()
            {
                self.be.call_toast("shortcuts_export", json!({ "path": p.to_string_lossy() }), "Shortcuts saved");
            }
            if ui_kit::btn_sm(ui, "Import…", true).clicked()
                && let Some(p) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file()
            {
                self.be.call_then("shortcuts_import", json!({ "path": p.to_string_lossy() }), None, Some(|s: &mut crate::backend::Shared, _: &Value| {
                    s.slots.remove("config");
                }));
            }
            if ui_kit::btn_sm(ui, "Printable list…", true).on_hover_text("Save the shortcuts as a page you can print").clicked()
                && let Some(p) = rfd::FileDialog::new().set_file_name("xsender-shortcuts.html").save_file()
            {
                self.be.call_toast("shortcuts_export", json!({ "path": p.to_string_lossy(), "format": "html" }), "Printable list saved");
            }
            if ui_kit::choice(ui, self.key_map_open, "Keyboard map").clicked() {
                self.key_map_open = !self.key_map_open;
            }
        });
        if self.key_map_open {
            self.key_map(ui, &map, &disabled);
        }
        ui.horizontal_wrapped(|ui| {
            for cat in std::iter::once("All").chain(keymap::categories()) {
                if ui_kit::choice(ui, self.shortcut_cat == cat, cat).clicked() {
                    self.shortcut_cat = cat.to_string();
                }
            }
        });
        ui.add(egui::TextEdit::singleline(&mut self.shortcut_filter).hint_text("Find an action"));
        let f = self.shortcut_filter.to_lowercase();
        // The key column fits the widest key name in monospace (and "Press
        // keys…"), so a long chord never pushes its Clear button off the card.
        let chord_w = {
            let font = ui.style().text_styles.get(&crate::theme::ty::mono_small()).cloned().unwrap_or_default();
            let widest = ACTIONS.iter().map(|a| map[a.id].as_str().unwrap_or("")).chain(["Press keys…"]).map(|c| ui.painter().layout_no_wrap(c.to_string(), font.clone(), egui::Color32::PLACEHOLDER).size().x).fold(0.0, f32::max);
            (widest + 2.0 * ui.spacing().button_padding.x).ceil().max(CHORD_W)
        };
        // One row per action: the label takes what the fixed-width card has
        // left and truncates, so the key and its Clear button stay in view.
        for a in ACTIONS {
            if self.shortcut_cat != "All" && a.category != self.shortcut_cat {
                continue;
            }
            if !f.is_empty() && !a.label.to_lowercase().contains(&f) {
                continue;
            }
            let chord = map[a.id].as_str().unwrap_or("").to_string();
            let mut on = !disabled.iter().any(|d| d == a.id);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S;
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
                let side = crate::theme::layout::current().small_h;
                let label_w = (ui.available_width() - chord_w - side - 2.0 * ui.spacing().item_spacing.x).max(40.0);
                ui.add_sized([label_w, side], egui::Label::new(RichText::new(a.label).small()).truncate());
                let capturing = self.key_capture.as_deref() == Some(a.id);
                let shown = if capturing { "Press keys…".to_string() } else if chord.is_empty() { "–".into() } else { chord.clone() };
                // "Press keys…" in the warn colour says the capture is on.
                let text = RichText::new(shown).text_style(crate::theme::ty::mono_small());
                let text = if capturing { text.color(T.warn) } else { text };
                if ui_kit::btn_sized(ui, text, true, vec2(chord_w, side)).on_hover_text(format!("Set the key for {}", a.label)).clicked() {
                    self.key_capture = Some(a.id.to_string());
                }
                let name = format!("Remove the key for {}", a.label);
                if ui_kit::icon_btn(ui, ui_kit::icons::Icon::Close, &name, !chord.is_empty()).clicked() {
                    self.cfg_set(json!({ "shortcuts": { a.id: "" } }));
                }
            });
        }
    }

    /// A small keyboard with bound keys lit.
    fn key_map(&self, ui: &mut egui::Ui, map: &Value, disabled: &[String]) {
        let mut bound: std::collections::BTreeMap<String, Vec<&str>> = Default::default();
        if let Some(o) = map.as_object() {
            for (id, chord) in o {
                if let Some((_, k)) = keymap::parse_chord(chord.as_str().unwrap_or(""))
                    && !disabled.contains(id)
                {
                    let label = ACTIONS.iter().find(|a| a.id == id).map(|a| a.label).unwrap_or(id);
                    bound.entry(keymap::format_chord(egui::Modifiers::NONE, k)).or_default().push(label);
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
        ui_kit::inset(ui, Tone::Neutral, |ui| {
            for row in rows {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::XS;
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
                            .min_size(KEY_CAP);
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

    /// Review "Re-review code" m6: the group width was kept under the label
    /// only, and "3D background" is drawn in Settings and in the view menu.
    /// Two rows of one label in two places each keep their own width: a
    /// narrow group stays beside its label, a wide one goes under its own.
    #[test]
    fn a_choice_row_keeps_its_width_per_place() {
        use egui::{vec2, Rect};
        use egui_kittest::kittest::Queryable;
        const LABEL: &str = "Place";
        const COLUMN_W: f32 = 400.0;
        let mut h = egui_kittest::Harness::builder().with_size(vec2(2.0 * COLUMN_W + 40.0, 300.0)).build_ui(|ui| {
            ui.horizontal_top(|ui| {
                for (name, w) in [("narrow group", 60.0), ("wide group", 330.0)] {
                    ui.allocate_ui(vec2(COLUMN_W, 300.0), |ui| {
                        ui.set_width(COLUMN_W);
                        ui.vertical(|ui| super::choice_row(ui, LABEL, |ui| ui.add_sized(vec2(w, 20.0), egui::Button::new(name))));
                    });
                }
            });
        });
        h.run_steps(6);
        let labels: Vec<Rect> = h.get_all_by_label(LABEL).map(|n| n.rect()).collect();
        assert_eq!(labels.len(), 2, "{labels:?}");
        let (narrow, wide) = (h.get_by_label("narrow group").rect(), h.get_by_label("wide group").rect());
        assert!(narrow.min.x > labels[0].max.x && narrow.min.y < labels[0].max.y, "the narrow group {narrow:?} is not beside its label {:?}", labels[0]);
        assert!(wide.min.y >= labels[1].max.y - 0.5, "the wide group {wide:?} is not under its label {:?}", labels[1]);
    }
}
