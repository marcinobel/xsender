//! Info pages next to the machine page: statistics, history, maintenance and
//! about (with the diagnostics file).

use crate::ui_kit;
use super::{btn, App};
use crate::backend::Shared;
use crate::theme::{radius, section, space, T};

/// The finished-versus-stopped bar: widest, and its height.
const SPLIT_BAR_W: f32 = 320.0;
const SPLIT_BAR_H: f32 = 12.0;
/// Key–value grids: column gap and row gap.
const GRID_GAP: egui::Vec2 = vec2(space::M, space::XS);
use egui::{vec2, RichText, Sense, Stroke};
use serde_json::{json, Value};

/// "2 h 05 min", "4 min 10 s", "12 s".
pub fn fmt_dur(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    match s {
        0..=59 => format!("{s} s"),
        60..=3599 => format!("{} min {:02} s", s / 60, s % 60),
        _ => format!("{} h {:02} min", s / 3600, (s % 3600) / 60),
    }
}

fn row(ui: &mut egui::Ui, k: &str, v: String) {
    ui.label(RichText::new(k).small().color(T.dim));
    ui.label(RichText::new(v).strong());
    ui.end_row();
}

impl App {
    fn slot(&mut self, slot: &str, op: &str, args: Value) -> Option<Value> {
        let have = self.be.shared.lock().unwrap().slots.get(slot).cloned();
        if have.is_none() && !self.be.busy(op) && self.be.connected() {
            self.be.fetch(slot, op, args);
        }
        have
    }

    fn drop_slots(&mut self, slots: &[&str]) {
        let mut s = self.be.shared.lock().unwrap();
        for k in slots {
            s.slots.remove(*k);
        }
    }

    pub(super) fn info_pages(&mut self, ui: &mut egui::Ui) -> bool {
        ui.horizontal_wrapped(|ui| {
            for p in ["Machine", "Statistics", "History", "Maintenance", "About"] {
                if ui_kit::choice(ui, self.info_page == p, p).clicked() && self.info_page != p {
                    self.info_page = p;
                    self.drop_slots(&["stats", "history", "maint", "msummary"]);
                }
            }
        });
        ui.separator();
        match self.info_page {
            "Statistics" => self.page_stats(ui),
            "History" => self.page_history(ui),
            "Maintenance" => self.page_maintenance(ui),
            "About" => self.page_about(ui),
            _ => return false,
        }
        true
    }

    fn page_stats(&mut self, ui: &mut egui::Ui) {
        let Some(s) = self.slot("stats", "stats", json!({})).filter(|s| s.is_object()) else {
            ui.label(RichText::new("Loading…").small().color(T.dim));
            return;
        };
        section(ui, "Jobs");
        ui_kit::inset(ui, crate::theme::Tone::Neutral, |ui| egui::Grid::new("stats").num_columns(2).spacing(GRID_GAP).show(ui, |ui| {
            row(ui, "Jobs run", s["jobs"].to_string());
            row(ui, "Cutting time", fmt_dur(s["cutting_seconds"].as_f64().unwrap_or(0.0)));
            row(ui, "Average job", fmt_dur(s["average_seconds"].as_f64().unwrap_or(0.0)));
            row(ui, "Longest job", fmt_dur(s["longest_seconds"].as_f64().unwrap_or(0.0)));
            row(ui, "Alarms", s["alarms"].to_string());
        }));
        // Finished versus stopped or failed, as one bar.
        let done = s["completed"].as_f64().unwrap_or(0.0);
        let other = s["cancelled_or_failed"].as_f64().unwrap_or(0.0);
        if done + other > 0.0 {
            ui.add_space(space::S);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().min(SPLIT_BAR_W), SPLIT_BAR_H), Sense::hover());
            let split = r.min.x + r.width() * (done / (done + other)) as f32;
            let p = ui.painter();
            p.rect_filled(egui::Rect::from_min_max(r.min, egui::pos2(split, r.max.y)), radius::SM, T.ok);
            p.rect_filled(egui::Rect::from_min_max(egui::pos2(split, r.min.y), r.max), radius::SM, T.warn);
            p.rect_stroke(r, radius::SM, Stroke::new(1.0, T.border), egui::StrokeKind::Inside);
            ui.label(RichText::new(format!("{done} finished · {other} stopped or failed")).small());
        }
        let per = s["per_machine"].as_array().cloned().unwrap_or_default();
        if !per.is_empty() {
            section(ui, "Per machine");
            egui::Grid::new("per_machine").num_columns(3).striped(true).spacing(GRID_GAP).show(ui, |ui| {
                for m in per {
                    ui.label(RichText::new(m["machine"].as_str().unwrap_or("")).small());
                    ui.label(format!("{} jobs", m["jobs"]));
                    ui.label(fmt_dur(m["seconds"].as_f64().unwrap_or(0.0)));
                    ui.end_row();
                }
            });
        }
        if let Some(m) = self.slot("msummary", "machine_summary", json!({})).filter(|m| m.is_object()) {
            section(ui, "Machine setup");
            let yes = |v: &Value| if v == &json!(true) { "on".to_string() } else { "off".to_string() };
            let mm = |v: &Value| v.as_array().map(|a| a.iter().map(|x| x.as_f64().map(|f| format!("{f:.0}")).unwrap_or("?".into())).collect::<Vec<_>>().join(" × ")).unwrap_or_default();
            egui::Grid::new("msum").num_columns(2).spacing(GRID_GAP).show(ui, |ui| {
                row(ui, "Axes", m["axes"].as_str().unwrap_or("").to_string());
                row(ui, "Travel", format!("{} mm", mm(&m["travel_mm"])));
                row(ui, "Soft limits", yes(&m["soft_limits"]));
                row(ui, "Hard limits", yes(&m["hard_limits"]));
                row(ui, "Homing", yes(&m["homing"]));
                row(ui, "Home corner", m["home_corner"].as_str().unwrap_or("").to_string());
                row(ui, "Reports in inches", yes(&m["report_inches"]));
            });
        }
    }

    fn page_history(&mut self, ui: &mut egui::Ui) {
        let h = self.slot("history", "history", json!({ "limit": 200 })).and_then(|h| h.as_array().cloned()).unwrap_or_default();
        for (kind, title, empty) in [("job", "Jobs", "No jobs yet."), ("alarm", "Alarms and errors", "No alarms or errors.")] {
            ui.horizontal_wrapped(|ui| {
                section(ui, title);
                let label = format!("Clear {}", title.to_lowercase());
                if self.confirm_clear.as_deref() == Some(kind) {
                    ui.label(RichText::new("Clear for good?").color(T.warn).small());
                    if ui_kit::btn_sm(ui, "Yes, clear", true).clicked() {
                        self.confirm_clear = None;
                        self.be.call_then("history_clear", json!({ "kind": kind }), None, Some(|s: &mut Shared, _: &Value| {
                            s.slots.remove("history");
                            s.slots.remove("stats");
                        }));
                    }
                    if ui_kit::btn_sm(ui, "Keep", true).clicked() {
                        self.confirm_clear = None;
                    }
                } else if ui_kit::btn_sm(ui, &label, true).clicked() {
                    self.confirm_clear = Some(kind.to_string());
                }
            });
            let rows: Vec<&Value> = h.iter().filter(|e| (e["kind"] == "job") == (kind == "job")).collect();
            if rows.is_empty() {
                ui.label(RichText::new(empty).small().color(T.dim));
                continue;
            }
            egui::ScrollArea::vertical().id_salt(kind).max_height(180.0).show(ui, |ui| {
                egui::Grid::new(format!("hist_{kind}")).num_columns(4).striped(true).spacing(GRID_GAP).show(ui, |ui| {
                    for e in rows {
                        ui.label(RichText::new(xsender_core::config::utc_stamp(e["at"].as_u64().unwrap_or(0))).small().color(T.dim));
                        ui.label(RichText::new(e["name"].as_str().unwrap_or("")).small());
                        if kind == "job" {
                            let st = e["state"].as_str().unwrap_or("");
                            ui.label(RichText::new(st).small().color(if st == "completed" { T.ok } else { T.warn }));
                            ui.label(RichText::new(fmt_dur(e["seconds"].as_f64().unwrap_or(0.0))).small());
                        }
                        ui.end_row();
                    }
                });
            });
        }
    }

    fn page_maintenance(&mut self, ui: &mut egui::Ui) {
        let list = self.slot("maint", "maintenance_list", json!({})).and_then(|l| l.as_array().cloned()).unwrap_or_default();
        let mut tasks: Vec<Value> = list.iter().map(|t| t["task"].clone()).collect();
        let save = |me: &mut App, tasks: &Vec<Value>| {
            me.be.call_then("maintenance_set", json!({ "tasks": tasks }), None, Some(|s: &mut Shared, _: &Value| {
                s.slots.remove("maint");
            }));
        };
        section(ui, "Maintenance");
        ui.label(RichText::new("Cutting hours count up after each job. You get a message when a task is due.").small().color(T.dim));
        let mut changed = false;
        let mut delete = None;
        for (i, t) in list.iter().enumerate() {
            let task = &t["task"];
            let name = task["name"].as_str().unwrap_or("").to_string();
            let used = task["hours_since_reset"].as_f64().unwrap_or(0.0);
            let every = task["interval_hours"].as_f64().unwrap_or(1.0).max(1e-9);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&name).strong());
                if t["due"] == json!(true) {
                    ui.label(RichText::new("Due").color(T.warn).strong());
                }
                ui.add(egui::ProgressBar::new((used / every).min(1.0) as f32).desired_width(120.0).text(format!("{used:.1} of {every:.0} h")));
                let r = ui_kit::btn_sm(ui, "Done", true);
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Done: {name}")));
                if r.clicked() {
                    self.be.call_then("maintenance_reset", json!({ "name": name }), None, Some(|s: &mut Shared, _: &Value| {
                        s.slots.remove("maint");
                    }));
                }
                let r = ui_kit::btn_sm(ui, "Delete", true);
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Delete task {name}")));
                if r.clicked() {
                    delete = Some(i);
                }
            });
            ui.horizontal_wrapped(|ui| {
                let l = ui.label(RichText::new("Every").small());
                let mut h = every;
                let r = ui.add(egui::DragValue::new(&mut h).range(1.0..=10000.0).suffix(" h"));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, format!("Interval for {name}")));
                let _ = l;
                if r.drag_stopped() || r.lost_focus() || (r.changed() && !r.dragged()) {
                    tasks[i]["interval_hours"] = json!(h);
                    changed = true;
                }
                if let Some(d) = task["description"].as_str().filter(|d| !d.is_empty()) {
                    ui.label(RichText::new(d).small().color(T.dim));
                }
            });
        }
        if let Some(i) = delete {
            tasks.remove(i);
            changed = true;
        }
        if list.is_empty() {
            ui.label(RichText::new("No tasks yet.").small().color(T.dim));
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            let l = ui.label("New task");
            ui.add(egui::TextEdit::singleline(&mut self.maint_name).desired_width(140.0).hint_text("Name")).labelled_by(l.id);
            let l = ui.label("every");
            ui.add(egui::DragValue::new(&mut self.maint_hours).range(1.0..=10000.0).suffix(" h")).labelled_by(l.id);
            if btn(ui, "Add task", !self.maint_name.trim().is_empty()) {
                tasks.push(json!({ "name": self.maint_name.trim(), "description": "", "interval_hours": self.maint_hours, "hours_since_reset": 0.0 }));
                self.maint_name.clear();
                changed = true;
            }
        });
        if changed {
            save(self, &tasks);
        }
    }

    fn page_about(&mut self, ui: &mut egui::Ui) {
        section(ui, "About xsender");
        ui_kit::inset(ui, crate::theme::Tone::Neutral, |ui| egui::Grid::new("about").num_columns(2).spacing(GRID_GAP).show(ui, |ui| {
            row(ui, "Version", env!("CARGO_PKG_VERSION").to_string());
            row(ui, "License", env!("CARGO_PKG_LICENSE").to_string());
            row(ui, "Data folder", xsender_core::config::home_dir().display().to_string());
            row(ui, "Agents", "Use `xsender mcp` (MCP) or `xsender <op>` (command line).".into());
        }));
        section(ui, "Diagnostics");
        ui.label(RichText::new("Saves one ZIP file with a plain report, firmware settings, recent alarms, the console and the loaded program. Send it to whoever helps you.").small().color(T.dim));
        if btn(ui, "Save diagnostics…", true) {
            if let Some(p) = rfd::FileDialog::new().set_file_name("xsender-diagnostics.zip").save_file() {
                self.be.call_toast("diagnostics", json!({ "path": p.to_string_lossy() }), "Diagnostics saved");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn durations_read_plainly() {
        assert_eq!(super::fmt_dur(12.4), "12 s");
        assert_eq!(super::fmt_dur(250.0), "4 min 10 s");
        assert_eq!(super::fmt_dur(7500.0), "2 h 05 min");
    }
}
