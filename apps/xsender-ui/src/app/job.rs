//! Program card: open, recent, reload, edit, file facts, the fit check, run
//! controls, pause and error panels, the job summary and the G-code list.

use super::{big_btn, btn, fmt_time, App};
use crate::backend::Shared;
use crate::theme::{card_frame, section, T};
use egui::{vec2, Align, Id, Layout, Order, Rect, RichText};
use serde_json::{json, Value};
use xsender_core::state::{ConnState, JobState, MachineState, PauseReason};

/// Editor window state.
pub struct Editor {
    pub text: String,
    pub find: String,
    pub hit: usize,
}

impl App {
    pub(super) fn program_card(&mut self, ctx: &egui::Context, full: Rect, status: &Option<Value>, m: &Option<MachineState>) {
        let top = full.min + vec2(10.0, 56.0);
        let narrow = super::display::narrow(&self.cfg(), full);
        let h = if narrow { (full.height() * 0.42).max(260.0) - 56.0 } else { full.height() - 56.0 - 36.0 };
        let w = if narrow { super::display::narrow_program_width(full) - 20.0 } else { 292.0 };
        let file = status.as_ref().map(|s| s["file"].clone()).unwrap_or(Value::Null);
        let rev = file["revision"].as_u64();
        let connected = m.as_ref().is_some_and(|m| m.connection.state == ConnState::Connected);
        // Check the fit as soon as a new file is in and the machine is there.
        if rev.is_some() && connected && self.dry_rev != rev {
            self.dry_rev = rev;
            self.be.fetch("dry_run", "job_dry_run", json!({}));
        }
        if let Some(m) = m {
            self.track_job_end(m);
        }
        egui::Area::new(Id::unique("program_card")).fixed_pos(top).order(Order::Middle).show(ctx, |ui| {
            card_frame().show(ui, |ui| {
                ui.set_width(w);
                ui.set_height(h - 20.0);
                self.program_header(ui, &file);
                if file.is_null() {
                    ui.add_space(20.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("No program loaded").color(T.dim));
                        ui.label(RichText::new("Open a G-code file, or ask an agent to load one.").small().color(T.dim));
                    });
                    return;
                }
                self.program_facts(ui, &file);
                self.rotary_prompt(ui, &file, m.as_ref());
                ui.separator();
                let Some(m) = m.as_ref() else { return };
                self.run_controls(ui, m, &file);
                ui.separator();
                self.gcode_list(ui, m);
            });
        });
        self.editor_window(ctx);
    }

    fn program_header(&mut self, ui: &mut egui::Ui, file: &Value) {
        // Title on its own row: the buttons do not fit beside it.
        ui.heading("Program");
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if btn(ui, "Open…", true) {
                    self.open_file_dialog();
                }
                let recent = ui.menu_button("Recent", |ui| {
                    let list = self.be.shared.lock().unwrap().slots.get("recent").cloned().unwrap_or(Value::Null);
                    let items: Vec<String> = list.as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
                    if items.is_empty() {
                        ui.label(RichText::new("No recent files").small().color(T.dim));
                    }
                    for p in items {
                        let name = std::path::Path::new(&p).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(p.clone());
                        if ui.button(name).on_hover_text(&p).clicked() {
                            self.be.call_toast("file_load", json!({ "path": p }), "Program loaded");
                            ui.close();
                        }
                    }
                });
                if recent.response.clicked() {
                    self.be.fetch("recent", "recent_files", json!({}));
                }
                if self.cfg()["watch_dir"].as_str().is_some_and(|d| !d.is_empty()) {
                    let watched = ui.menu_button("Watched", |ui| {
                        let list = self.be.shared.lock().unwrap().slots.get("watched").cloned().unwrap_or(Value::Null);
                        let files = list["files"].as_array().cloned().unwrap_or_default();
                        if files.is_empty() {
                            ui.label(RichText::new("No G-code files in the folder").small().color(T.dim));
                        }
                        for f in files.iter().take(30) {
                            let name = f["name"].as_str().unwrap_or("").to_string();
                            let p = f["path"].as_str().unwrap_or("").to_string();
                            if ui.button(&name).on_hover_text(&p).clicked() {
                                self.be.call_toast("file_load", json!({ "path": p }), "Program loaded");
                                ui.close();
                            }
                        }
                    });
                    if watched.response.clicked() {
                        self.be.fetch("watched", "watch_files", json!({}));
                    }
                }
                if !file.is_null() {
                    if ui.small_button("Close").on_hover_text("Close the program").clicked() {
                        self.be.call("file_unload", json!({}));
                    }
                    if !file["path"].is_null() && ui.small_button("Reload").on_hover_text("Read the file again from disk").clicked() {
                        self.be.call_toast("file_reload", json!({}), "Program reloaded");
                    }
                    if ui.small_button("Edit").on_hover_text("Edit the G-code").clicked() {
                        if let Some(p) = self.program.lock().unwrap().as_ref() {
                            self.editor = Some(Editor { text: p.lines.join("\n"), find: String::new(), hit: 0 });
                        }
                    }
                }
            });
        });
    }

    fn program_facts(&mut self, ui: &mut egui::Ui, file: &Value) {
        let info = &file["info"];
        ui.label(RichText::new(file["name"].as_str().unwrap_or("")).strong().size(14.0));
        let b = &info["bounds"];
        egui::Grid::new("file_stats").num_columns(2).spacing(vec2(12.0, 3.0)).show(ui, |ui| {
            let kv = |ui: &mut egui::Ui, k: &str, v: String| {
                ui.label(RichText::new(k).small().color(T.dim));
                ui.label(RichText::new(v).monospace().small());
                ui.end_row();
            };
            kv(ui, "Lines", format!("{}", info["total_lines"].as_u64().unwrap_or(0)));
            kv(ui, "Run time", fmt_time(info["estimated_seconds"].as_f64().unwrap_or(0.0)));
            if !b.is_null() {
                for (k, ax) in ["X", "Y", "Z"].iter().enumerate() {
                    let lo = b["min"][k].as_f64().unwrap_or(0.0);
                    let hi = b["max"][k].as_f64().unwrap_or(0.0);
                    kv(ui, ax, format!("{lo:.2} → {hi:.2}  ({:.2})", hi - lo));
                }
            }
            let tools: Vec<String> = info["tools"].as_array().map(|a| a.iter().map(|t| format!("T{t}")).collect()).unwrap_or_default();
            if !tools.is_empty() {
                kv(ui, "Tools", tools.join(" "));
            }
            if let Some(fr) = info["feed_range"].as_array() {
                kv(ui, "Feeds", format!("{:.0}–{:.0} mm/min", fr[0].as_f64().unwrap_or(0.0), fr[1].as_f64().unwrap_or(0.0)));
            }
            if let Some(sr) = info["spindle_range"].as_array() {
                kv(ui, "Spindle", format!("{:.0}–{:.0} rpm", sr[0].as_f64().unwrap_or(0.0), sr[1].as_f64().unwrap_or(0.0)));
            }
        });
        let warn_n = info["invalid_lines"].as_array().map(|a| a.len()).unwrap_or(0) + info["unsupported"].as_array().map(|a| a.len()).unwrap_or(0);
        if warn_n > 0 {
            ui.label(RichText::new(format!("{warn_n} lines need a look (see Info)")).small().color(T.warn));
        }
        let d_slot = self.be.shared.lock().unwrap().slots.get("dry_run").cloned();
        // The fit check is for the next run: hide it while a job runs.
        let busy = self.snapshot().1.is_some_and(|m| matches!(m.job.state, JobState::Running | JobState::Paused));
        if let Some(d) = d_slot.filter(|d| d.is_object() && !busy) {
            let ok = d["ok"].as_bool().unwrap_or(false);
            let n = d["blocking"].as_array().map(|a| a.len()).unwrap_or(0);
            let w = d["warnings"].as_array().map(|a| a.len()).unwrap_or(0);
            let c = if ok { T.ok } else { T.err };
            ui.label(RichText::new(if ok { format!("Fits the machine · {w} warnings") } else { format!("{n} problems block the run") }).small().color(c));
            for i in d["blocking"].as_array().into_iter().flatten().chain(d["warnings"].as_array().into_iter().flatten()).take(4) {
                ui.label(RichText::new(format!("· {}", i["message"].as_str().unwrap_or(""))).small().color(T.dim));
            }
        }
        let c_slot = self.be.shared.lock().unwrap().slots.get("check_run").cloned();
        if let Some(c) = c_slot.filter(|d| d.is_object()) {
            let cm = &c["check_mode"];
            let errs = cm["errors"].as_array().map(|a| a.len()).unwrap_or(0);
            let ok = cm["state"] == json!("completed") && errs == 0;
            let text = if ok {
                format!("Test run passed · {} lines checked", cm["lines_checked"])
            } else if let Some(e) = cm["errors"].as_array().and_then(|a| a.first()) {
                format!("Test run: line {} rejected – {}", e["line"], e["text"].as_str().unwrap_or(""))
            } else {
                format!("Test run stopped: {}", cm["message"].as_str().unwrap_or(""))
            };
            ui.label(RichText::new(text).small().color(if ok { T.ok } else { T.err }));
        }
    }

    fn run_controls(&mut self, ui: &mut egui::Ui, m: &MachineState, file: &Value) {
        let connected = m.connection.state == ConnState::Connected;
        let js = m.job.state;
        let active = matches!(js, JobState::Running | JobState::Paused | JobState::Stopping);
        ui.horizontal(|ui| {
            if js == JobState::Paused {
                if big_btn(ui, "Resume", T.ok, true) {
                    self.be.call("job_resume", json!({}));
                }
            } else if big_btn(ui, "Run", T.ok, connected && !active && m.status.state == "Idle") {
                self.be.call("job_run", json!({ "start_line": if self.start_line > 1 { Some(self.start_line) } else { None } }));
            }
            if big_btn(ui, "Pause", T.warn, js == JobState::Running) {
                self.be.call("job_pause", json!({}));
            }
            if big_btn(ui, "Stop", T.err, active) {
                self.be.call("job_stop", json!({}));
            }
        });
        let total = file["info"]["total_lines"].as_u64().unwrap_or(1) as usize;
        ui.horizontal(|ui| {
            let l = ui.label(RichText::new("Start at line").small().color(T.dim));
            ui.add(egui::DragValue::new(&mut self.start_line).range(1..=total.max(1))).labelled_by(l.id);
            // After a stop, suggest a restart a little before the stop line.
            if let Some(stop) = self.last_stop_line.filter(|_| !active) {
                let s = stop.saturating_sub(10).max(1);
                if ui.small_button(format!("Line {s}")).on_hover_text(format!("The last job stopped at line {stop}; start 10 lines earlier")).clicked() {
                    self.start_line = s;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            if btn(ui, "Check", connected && !active) {
                self.be.fetch("dry_run", "job_dry_run", json!({}));
            }
            if btn(ui, "Test run", connected && !active) {
                self.be.fetch("check_run", "job_dry_run", json!({ "check": true }));
            }
            if btn(ui, "Outline", connected && !active) {
                let feed = self.outline_feed;
                self.be.call("job_outline", json!({ "style": self.outline_style, "feed": feed }));
            }
            let shown = if self.outline_style == "detailed" { "Detailed" } else { "Square" };
            let r = egui::ComboBox::from_id_salt("outline_style").width(78.0).selected_text(shown).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.outline_style, "square".to_string(), "Square");
                ui.selectable_value(&mut self.outline_style, "detailed".to_string(), "Detailed");
            });
            r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("Outline style: {shown}")));
            let feed = self.outline_feed;
            let r = ui.add(egui::DragValue::new(&mut self.outline_feed).range(0.0..=20000.0).speed(10.0).suffix(" mm/min")).on_hover_text("Outline speed; 0 = rapid");
            r.widget_info(|| egui::WidgetInfo::slider(true, feed, "Outline speed"));
        });

        // Why the job is paused, and what to do.
        if let (JobState::Paused, Some(PauseReason::ToolChange { tool, line })) = (js, &m.job.pause_reason) {
            let (tool, line) = (*tool, *line);
            self.toolchange_panel(ui, tool, line);
        } else if js == JobState::Paused {
            let (title, detail) = match &m.job.pause_reason {
                Some(PauseReason::ProgramPause { line }) => (format!("Program paused at line {line}"), "The program asked to stop here (M0/M1). Continue when ready.".to_string()),
                Some(PauseReason::Error { code, line, text }) => (format!("Line {line} was rejected"), format!("error {code}: {text}. Stop the job, or continue to skip it.")),
                Some(PauseReason::ToolChange { tool, .. }) => (format!("Tool change: T{tool}"), "Change the tool, set Z zero again, then continue.".to_string()),
                _ => ("Paused".to_string(), "Continue or stop the job.".to_string()),
            };
            egui::Frame::new().fill(T.field).corner_radius(6).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                ui.label(RichText::new(title).strong().color(T.warn));
                ui.label(RichText::new(detail).small());
                ui.horizontal(|ui| {
                    if btn(ui, "Continue", true) {
                        self.be.call("job_resume", json!({}));
                    }
                    if btn(ui, "Stop job", true) {
                        self.be.call("job_stop", json!({}));
                    }
                });
            });
        }

        // Progress, plain or big.
        if js != JobState::None && js != JobState::Loaded {
            let total = m.job.total_lines.max(1);
            let f = m.job.current_line as f32 / total as f32;
            let rem = m.job.remaining_seconds.map(fmt_time).unwrap_or_else(|| "–".into());
            if self.big_progress {
                ui.label(RichText::new(format!("{:.0}%", f * 100.0)).size(40.0).strong().color(T.accent));
                ui.label(RichText::new(format!("{} left · {} run", rem, fmt_time(m.job.elapsed_seconds))).size(15.0));
            }
            ui.add(egui::ProgressBar::new(f).desired_height(8.0).fill(T.accent));
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{:?} · line {}/{}", js, m.job.current_line, total)).small());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(format!("{} · left {}", fmt_time(m.job.elapsed_seconds), rem)).monospace().small().color(T.dim));
                });
            });
            ui.checkbox(&mut self.big_progress, RichText::new("Big progress").small());
        }

        // Summary when a job ends.
        if let Some(s) = self.job_summary.clone() {
            egui::Frame::new().fill(T.field).corner_radius(6).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                let (title, c) = match s.0 {
                    JobState::Completed => ("Job finished", T.ok),
                    JobState::Stopped => ("Job stopped", T.warn),
                    _ => ("Job failed", T.err),
                };
                ui.label(RichText::new(title).strong().color(c));
                ui.label(RichText::new(format!("{} · run time {} · {} lines", s.1, fmt_time(s.2), s.3)).small());
                if btn(ui, "Dismiss", true) {
                    self.job_summary = None;
                }
            });
        }
    }

    /// Notices the end of a job: shows a summary and remembers the stop line.
    fn track_job_end(&mut self, m: &MachineState) {
        let js = m.job.state;
        let was_active = matches!(self.prev_job, JobState::Running | JobState::Paused | JobState::Stopping);
        if was_active && matches!(js, JobState::Completed | JobState::Stopped | JobState::Failed) {
            self.job_summary = Some((js, m.job.name.clone().unwrap_or_default(), m.job.elapsed_seconds, m.job.current_line));
            self.last_stop_line = (js != JobState::Completed).then_some(m.job.current_line).filter(|l| *l > 0);
        }
        self.prev_job = js;
    }

    fn gcode_list(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let js = m.job.state;
        let active = matches!(js, JobState::Running | JobState::Paused | JobState::Stopping);
        ui.horizontal(|ui| {
            section(ui, "G-code");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.checkbox(&mut self.follow_line, RichText::new("Follow").small());
            });
        });
        let prog = self.program.lock().unwrap();
        let Some(p) = prog.as_ref() else {
            ui.label(RichText::new("Reading…").small().color(T.dim));
            return;
        };
        let row_h = 16.0;
        let cur = m.job.current_line;
        let mut sa = egui::ScrollArea::vertical().id_salt("gcode").auto_shrink([false, false]);
        if self.follow_line && active {
            sa = sa.vertical_scroll_offset(((cur as f32 - 6.0).max(0.0)) * (row_h + ui.spacing().item_spacing.y));
        }
        sa.show_rows(ui, row_h, p.lines.len(), |ui, range| {
            for i in range {
                let n = i + 1;
                let is_cur = n == cur && active;
                let done = n < cur && active;
                ui.horizontal(|ui| {
                    ui.set_height(row_h);
                    if is_cur {
                        ui.painter().rect_filled(ui.max_rect().expand2(vec2(4.0, 1.0)), 3, T.accent_soft);
                    }
                    ui.add_sized(vec2(44.0, row_h), egui::Label::new(RichText::new(format!("{n}")).monospace().size(11.0).color(T.dim)));
                    let c = if done { T.dim } else { T.text };
                    ui.add(egui::Label::new(RichText::new(&p.lines[i]).monospace().size(11.5).color(c)).truncate());
                });
            }
        });
    }

    /// G-code editor with find and save.
    fn editor_window(&mut self, ctx: &egui::Context) {
        let Some(mut ed) = self.editor.take() else { return };
        let mut open = true;
        let mut save: Option<Option<String>> = None;
        egui::Window::new("Edit program").open(&mut open).default_size(vec2(640.0, 520.0)).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()).show(ctx, |ui| {
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut ed.find).hint_text("Find").desired_width(180.0));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Find"));
                let hits: Vec<usize> = if ed.find.is_empty() { vec![] } else { ed.text.lines().enumerate().filter(|(_, l)| l.to_lowercase().contains(&ed.find.to_lowercase())).map(|(i, _)| i + 1).collect() };
                if r.changed() {
                    ed.hit = 0;
                }
                let label = if ed.find.is_empty() { String::new() } else if hits.is_empty() { "no match".into() } else { format!("{} matches · line {}", hits.len(), hits[ed.hit % hits.len()]) };
                if ui.add_enabled(!hits.is_empty(), egui::Button::new("Find next")).clicked() {
                    ed.hit = (ed.hit + 1) % hits.len().max(1);
                }
                ui.label(RichText::new(label).small().color(T.dim));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Save as…").clicked() {
                        if let Some(p) = rfd::FileDialog::new().set_file_name("program.nc").save_file() {
                            save = Some(Some(p.to_string_lossy().to_string()));
                        }
                    }
                    if ui.button("Save").clicked() {
                        save = Some(None);
                    }
                });
            });
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut ed.text).code_editor().desired_width(f32::INFINITY).desired_rows(28).id_salt("gcode_editor"));
            });
        });
        if let Some(path) = save {
            let mut a = json!({ "gcode": ed.text });
            if let Some(p) = path {
                a["path"] = json!(p);
            }
            self.be.call_then("file_save", a, None, Some(|s: &mut Shared, _: &Value| {
                s.toast("Program saved", false);
            }));
        }
        if open {
            self.editor = Some(ed);
        }
    }
}
