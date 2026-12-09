//! Program card: open, recent, reload, edit, file facts, the fit check, run
//! controls, pause and error panels, the job summary and the G-code list.

use super::control::right_aligned;
use super::gate::{self, Gate};
use super::toolchange::GoOn;
use super::{btn, fmt_time, App, Tab};
use crate::backend::Shared;
use crate::theme::{card_frame, layout as metrics, radius, section, space, ty, Tone, T};
use crate::ui_kit::{self, icons::Icon, tone_btn, Choice, Confirm};
use egui::{vec2, Align, Layout, Rect, RichText};
use serde_json::{json, Value};
use xsender_core::state::{ConnState, JobState, MachineState, PauseReason};

/// Stacked layout: height of the G-code list inside the scrolling card.
const NARROW_GCODE_H: f32 = 240.0;
/// Wide layout: share of the card below the run row that the details take
/// (the G-code list gets the rest), and their least height.
const DETAILS_SHARE: f32 = 0.45;
const DETAILS_MIN_H: f32 = 160.0;
/// Width of the ⋯ menu.
const MENU_W: f32 = 200.0;
/// Watched-folder files listed in the ⋯ menu.
const WATCHED_MAX: usize = 30;
/// Recent files offered on the empty card.
const EMPTY_RECENT: usize = 3;
/// Width of the facts' name column.
const FACT_KEY_W: f32 = 64.0;
/// Progress bar height.
const PROGRESS_H: f32 = 10.0;
/// G-code list row height and the current line's bar.
const GCODE_ROW_H: f32 = 16.0;
const CURRENT_BAR_W: f32 = 3.0;
/// Outline style picker width.
const OUTLINE_STYLE_W: f32 = 84.0;
/// Fit-check rows shown before "See all".
const DRY_ROWS: usize = 4;
/// Why loading, closing or reloading a program is refused.
pub(super) const LOAD_BUSY: &str = "Stop the job before loading another program";

/// Whether a program may be loaded, closed or reloaded: not while a job is
/// being sent (running, paused or stopping).
pub(super) fn load_gate(m: Option<&MachineState>) -> Gate {
    if m.is_some_and(gate::job_active) { Gate::closed(LOAD_BUSY) } else { Gate::open() }
}

/// "1 problem blocks the run", "3 problems block the run".
pub(super) fn blocking_text(n: usize) -> String {
    if n == 1 { "1 problem blocks the run".into() } else { format!("{n} problems block the run") }
}

/// What the program set before `line` (1-based): units, work offset,
/// spindle and tool, as far as the G-code says. Comments are skipped.
fn state_before(lines: &[String], line: usize) -> String {
    let (mut units, mut wcs, mut spindle, mut rpm, mut tool) = (None, None, None, None, None);
    for l in lines.iter().take(line.saturating_sub(1)) {
        let code = l.split(';').next().unwrap_or("");
        let mut clean = String::new();
        let mut depth = 0;
        for c in code.chars() {
            match c {
                '(' => depth += 1,
                ')' => depth = (depth - 1).max(0),
                c if depth == 0 => clean.push(c.to_ascii_uppercase()),
                _ => {}
            }
        }
        for w in clean.split_whitespace() {
            match w {
                "G20" => units = Some("inch (G20)"),
                "G21" => units = Some("mm (G21)"),
                "G54" | "G55" | "G56" | "G57" | "G58" | "G59" => wcs = Some(w.to_string()),
                "M3" | "M03" => spindle = Some("on, clockwise"),
                "M4" | "M04" => spindle = Some("on, counter-clockwise"),
                "M5" | "M05" => spindle = Some("off"),
                _ if w.starts_with('S') => rpm = w[1..].parse::<f64>().ok().or(rpm),
                _ if w.starts_with('T') => tool = Some(w.to_string()),
                _ => {}
            }
        }
    }
    let spindle = match (spindle, rpm) {
        (Some(s @ ("on, clockwise" | "on, counter-clockwise")), Some(r)) => format!("{s} at {r:.0} rpm"),
        (Some(s), _) => s.to_string(),
        (None, _) => "not set".into(),
    };
    format!(
        "units {} · work offset {} · spindle {} · tool {}",
        units.unwrap_or("not set"),
        wcs.as_deref().unwrap_or("not set"),
        spindle,
        tool.as_deref().unwrap_or("not set"),
    )
}

/// Editor window state.
pub struct Editor {
    pub text: String,
    pub find: String,
    pub hit: usize,
}

impl App {
    pub(super) fn program_card(&mut self, ctx: &egui::Context, _full: Rect, status: &Option<Value>, m: &Option<MachineState>) {
        let rect = self.rects.program;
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
        super::layout::card(ctx, "program_card", "Program panel", rect, card_frame(), |ui| {
            self.program_header(ui, &file, m.as_ref());
            if file.is_null() {
                self.empty_program(ui, m.as_ref());
                return;
            }
            // The run row and the job's state stay put; the rest scrolls.
            if let Some(m) = m.as_ref() {
                self.run_row(ui, m);
                self.job_status(ui, m);
            }
            self.job_summary_inset(ui);
            ui.separator();
            if self.narrow {
                super::layout::card_body(ui, "program_scroll", |ui| {
                    self.program_details(ui, &file, m.as_ref());
                    if let Some(m) = m.as_ref() {
                        ui.separator();
                        let w = ui.available_width();
                        ui.allocate_ui(vec2(w, NARROW_GCODE_H), |ui| self.gcode_list(ui, m));
                    }
                });
                return;
            }
            // Wide: the details scroll in the upper part, the G-code list
            // takes the rest of the card.
            let details_h = (ui.available_height() * DETAILS_SHARE).max(DETAILS_MIN_H);
            let out = egui::ScrollArea::vertical().id_salt("program_details").max_height(details_h).auto_shrink([false, true]).show(ui, |ui| {
                self.program_details(ui, &file, m.as_ref());
            });
            // A row cut by the bottom edge reads as "more below", not broken.
            super::layout::scroll_fade(ui, out.inner_rect, out.state.clamped_offset().y, out.content_size.y);
            if let Some(m) = m.as_ref() {
                ui.separator();
                self.gcode_list(ui, m);
            }
        });
        if let Some(m) = m.as_ref() {
            self.toolchange_card(ctx, m);
        }
        let busy = m.as_ref().is_some_and(gate::job_active);
        self.editor_window(ctx, busy);
        self.run_from_modal(ctx, m);
    }

    /// Facts, the fit check, the rotary prompt, start line, checks and
    /// outline.
    fn program_details(&mut self, ui: &mut egui::Ui, file: &Value, m: Option<&MachineState>) {
        self.program_facts(ui, file);
        self.rotary_prompt(ui, file, m);
        if let Some(m) = m {
            ui.separator();
            self.run_details(ui, m, file);
        }
    }

    /// Whether a run may start now: the machine is free, the fit check does
    /// not block, and the rotary setup fits the file.
    pub(super) fn run_gate(&self, m: &MachineState) -> Gate {
        let (dry, file) = {
            let s = self.be.shared.lock().unwrap();
            (s.slots.get("dry_run").cloned(), s.status.as_ref().map(|v| v["file"].clone()).unwrap_or(Value::Null))
        };
        if file.is_null() {
            return Gate::closed("Open a program first");
        }
        let g = gate::run_blocked(m, dry.as_ref());
        if !g.allowed() {
            return g;
        }
        self.rotary_run_gate(&file, Some(m))
    }

    /// Starts the run from the first line, or asks first when it starts
    /// further in.
    pub(super) fn start_run(&mut self) {
        if self.start_line > 1 {
            self.run_from_confirm = true;
        } else {
            self.be.call("job_run", json!({ "start_line": Value::Null }));
        }
    }

    /// "Run from line N?" – lists what the program set before that line, so
    /// the person can check the machine matches.
    fn run_from_modal(&mut self, ctx: &egui::Context, m: &Option<MachineState>) {
        if !self.run_from_confirm {
            return;
        }
        let Some(m) = m.as_ref().filter(|m| self.run_gate(m).allowed()) else {
            self.run_from_confirm = false;
            return;
        };
        let n = self.start_line;
        let before = self.program.lock().unwrap().as_ref().map(|p| state_before(&p.lines, n)).unwrap_or_else(|| "not read yet".into());
        let title = format!("Run from line {n}?");
        let body = format!(
            "The job skips lines 1 to {}. Before line {n} the program set: {before}.\n\nThe machine moves from where it is now – check the tool is clear of the stock.",
            n - 1
        );
        let risky = format!("Start at line {n}");
        let c = Confirm { id: "run_from", title: &title, body: &body, safe: "Cancel", risky: &risky, risky_tone: Tone::Ok };
        match ui_kit::confirm_modal(ctx, &c) {
            Choice::Open => {}
            Choice::Safe => self.run_from_confirm = false,
            Choice::Risky => {
                self.run_from_confirm = false;
                if self.run_gate(m).allowed() {
                    self.be.call("job_run", json!({ "start_line": n }));
                }
            }
        }
    }

    /// "PROGRAM" with Open… and the ⋯ menu (Edit, Reload, Close, recent and
    /// watched files), then the file name as the card title.
    fn program_header(&mut self, ui: &mut egui::Ui, file: &Value, m: Option<&MachineState>) {
        // No other program while a job is being sent.
        let load = load_gate(m);
        ui.horizontal(|ui| {
            let t = ui.label(RichText::new("PROGRAM").text_style(ty::caption()).color(T.dim).extra_letter_spacing(0.6));
            ui_kit::a11y::heading_named(&t, 2, "Program");
            right_aligned(ui, "program_header", |ui| {
                let r = ui_kit::tone_btn_sized(ui, "Open…", Tone::Primary, load.allowed(), vec2(0.0, metrics::current().control_h));
                if load.explain(r).clicked() {
                    self.open_file_dialog();
                }
                let more = ui_kit::icon_btn(ui, Icon::More, "More program actions", true);
                if more.clicked() {
                    // Fresh lists each time the menu opens.
                    self.be.fetch("recent", "recent_files", json!({}));
                    if self.watching() {
                        self.be.fetch("watched", "watch_files", json!({}));
                    }
                }
                egui::Popup::menu(&more).show(|ui| self.program_menu(ui, file, &load));
            });
        });
        if let Some(name) = file["name"].as_str() {
            let r = ui.add(egui::Label::new(RichText::new(name).text_style(ty::title()).color(T.text)).truncate());
            if let Some(p) = file["path"].as_str() {
                let _ = r.on_hover_text(p);
            }
        }
    }

    fn watching(&self) -> bool {
        self.cfg()["watch_dir"].as_str().is_some_and(|d| !d.is_empty())
    }

    /// The ⋯ menu of the program card.
    fn program_menu(&mut self, ui: &mut egui::Ui, file: &Value, load: &Gate) {
        ui.set_min_width(MENU_W);
        if !file.is_null() {
            let hint = if load.allowed() { "Edit the G-code" } else { "View the G-code (read-only while a job runs)" };
            if ui_kit::tip(ui.button("Edit"), hint).clicked()
                && let Some(p) = self.program.lock().unwrap().as_ref()
            {
                self.editor = Some(Editor { text: p.lines.join("\n"), find: String::new(), hit: 0 });
            }
            if !file["path"].is_null() {
                let r = load.explain(ui.add_enabled(load.allowed(), egui::Button::new("Reload")));
                if ui_kit::tip(r, "Read the file again from disk").clicked() {
                    self.be.call_toast("file_reload", json!({}), "Program reloaded");
                }
            }
            let r = load.explain(ui.add_enabled(load.allowed(), egui::Button::new("Close")));
            if ui_kit::tip(r, "Close the program").clicked() {
                self.be.call("file_unload", json!({}));
            }
            ui.separator();
        }
        ui.label(RichText::new("RECENT FILES").text_style(ty::caption()).color(T.dim));
        let recent = self.recent_files();
        let mut picked = self.file_buttons(ui, &recent, load, usize::MAX);
        if self.watching() {
            ui.separator();
            ui.label(RichText::new("WATCHED FOLDER").text_style(ty::caption()).color(T.dim));
            let list = self.be.shared.lock().unwrap().slots.get("watched").cloned().unwrap_or(Value::Null);
            let files: Vec<String> = list["files"].as_array().map(|a| a.iter().filter_map(|f| f["path"].as_str().map(String::from)).collect()).unwrap_or_default();
            if files.is_empty() {
                ui.label(RichText::new("No G-code files in the folder").text_style(egui::TextStyle::Small).color(T.dim));
            }
            picked |= self.file_buttons(ui, &files, load, WATCHED_MAX);
        }
        if picked {
            ui.close();
        }
    }

    /// Recent file paths, newest first, as the daemon last reported them.
    fn recent_files(&self) -> Vec<String> {
        let list = self.be.shared.lock().unwrap().slots.get("recent").cloned().unwrap_or(Value::Null);
        list.as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default()
    }

    /// One button per file (its name; the path as the tooltip) that loads it.
    /// Returns whether one was clicked.
    fn file_buttons(&mut self, ui: &mut egui::Ui, paths: &[String], load: &Gate, max: usize) -> bool {
        let mut picked = false;
        if paths.is_empty() && max == usize::MAX {
            ui.label(RichText::new("No recent files").text_style(egui::TextStyle::Small).color(T.dim));
        }
        for p in paths.iter().take(max) {
            let name = std::path::Path::new(p).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(p.clone());
            let r = load.explain(ui.add_enabled(load.allowed(), egui::Button::new(&name)));
            if ui_kit::tip(r, p.as_str()).clicked() {
                self.be.call_toast("file_load", json!({ "path": p }), "Program loaded");
                picked = true;
            }
        }
        picked
    }

    /// No program: what to do next, with the last few files.
    fn empty_program(&mut self, ui: &mut egui::Ui, m: Option<&MachineState>) {
        if !self.recent_asked && self.be.connected() {
            self.recent_asked = true;
            self.be.fetch("recent", "recent_files", json!({}));
        }
        let load = load_gate(m);
        ui.add_space(space::XL);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("No program loaded").text_style(ty::title()).color(T.dim));
            ui.label(RichText::new("Open a G-code file or drop one on the window. Agents can load one too.").text_style(egui::TextStyle::Small).color(T.dim));
            ui.add_space(space::S);
            let r = ui_kit::tone_btn_sized(ui, "Open G-code file…", Tone::Primary, load.allowed(), vec2(0.0, metrics::current().motion_h));
            if load.explain(r).clicked() {
                self.open_file_dialog();
            }
        });
        let recent = self.recent_files();
        if !recent.is_empty() {
            ui.add_space(space::L);
            section(ui, "Recent");
            let _ = self.file_buttons(ui, &recent, &load, EMPTY_RECENT);
        }
    }

    fn program_facts(&mut self, ui: &mut egui::Ui, file: &Value) {
        let info = &file["info"];
        let b = &info["bounds"];
        // Numbers right-aligned in their column, inside the card's padding.
        // The details scroll, so leave room for a scroll bar too.
        let gap = space::S;
        let val_w = (ui.available_width() - FACT_KEY_W - gap - ui.spacing().scroll.bar_width).max(60.0);
        // Key and value share one row height and centre line, so the small
        // key sits level with its mono value.
        let row_h = ui.text_style_height(&egui::TextStyle::Monospace).max(ui.text_style_height(&egui::TextStyle::Small));
        egui::Grid::new("file_stats").num_columns(2).spacing(vec2(gap, space::XXS)).min_col_width(FACT_KEY_W).show(ui, |ui| {
            let kv = |ui: &mut egui::Ui, k: &str, v: String| {
                ui.allocate_ui_with_layout(vec2(FACT_KEY_W, row_h), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_min_size(vec2(FACT_KEY_W, row_h));
                    ui.label(RichText::new(k).text_style(egui::TextStyle::Small).color(T.dim));
                });
                ui.allocate_ui_with_layout(vec2(val_w, row_h), Layout::right_to_left(Align::Center), |ui| {
                    ui.set_min_size(vec2(val_w, row_h));
                    ui.add(egui::Label::new(RichText::new(v).monospace()).truncate());
                });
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
            ui.label(RichText::new(format!("{warn_n} lines need a look (see Info)")).text_style(egui::TextStyle::Small).color(T.warn));
        }
        let d_slot = self.be.shared.lock().unwrap().slots.get("dry_run").cloned();
        // The fit check is for the next run: hide it while a job runs.
        let busy = self.frame_machine.as_ref().is_some_and(|m| matches!(m.job.state, JobState::Running | JobState::Paused));
        if let Some(d) = d_slot.filter(|d| d.is_object() && !busy) {
            self.fit_check(ui, &d);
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
            ui.label(RichText::new(text).text_style(egui::TextStyle::Small).color(if ok { T.ok } else { T.err }));
        }
    }

    /// The fit check result: a summary line, blocking problems (each with a
    /// fix where there is one) and warnings, the first few or all.
    fn fit_check(&mut self, ui: &mut egui::Ui, d: &Value) {
        let ok = d["ok"].as_bool().unwrap_or(false);
        let blocking: Vec<Value> = d["blocking"].as_array().cloned().unwrap_or_default();
        let warnings: Vec<Value> = d["warnings"].as_array().cloned().unwrap_or_default();
        let c = if ok { T.ok } else { T.err };
        let head = if ok {
            match warnings.len() {
                1 => "Fits the machine · 1 warning".to_string(),
                w => format!("Fits the machine · {w} warnings"),
            }
        } else {
            blocking_text(blocking.len())
        };
        ui.label(RichText::new(head).small().color(c));
        let total = blocking.len() + warnings.len();
        let shown = if self.dry_all { total } else { DRY_ROWS };
        for (k, i) in blocking.iter().chain(warnings.iter()).enumerate().take(shown) {
            let msg = i["message"].as_str().unwrap_or("");
            if k >= blocking.len() {
                ui.label(RichText::new(format!("· {msg}")).small().color(T.dim));
                continue;
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("· {msg}")).small().color(T.err));
                self.fit_fix(ui, i["id"].as_str().unwrap_or(""));
            });
        }
        if total > DRY_ROWS {
            let text = if self.dry_all { "Show fewer".to_string() } else { format!("See all ({total})") };
            if ui_kit::btn_sm(ui, text, true).clicked() {
                self.dry_all = !self.dry_all;
            }
        }
    }

    /// The direct fix for a blocking fit-check problem, if there is one.
    fn fit_fix(&mut self, ui: &mut egui::Ui, id: &str) {
        let m = self.frame_machine.clone();
        if matches!(id, "not_homed" | "alarm") {
            // Homing clears an alarm, so it is offered there too.
            let alarm = m.as_ref().is_some_and(|m| m.status.state == "Alarm" && !gate::job_active(m));
            let g = m.as_ref().map(gate::machine_free).unwrap_or_else(|| Gate::closed("Connect a machine first"));
            let g = if alarm { Gate::open() } else { g };
            if g.explain(ui_kit::btn_sm(ui, "Home now", g.allowed())).clicked() {
                self.be.call("home", json!({}));
            }
        } else if id.starts_with("out_of_bounds") {
            if ui_kit::btn_sm(ui, "Open Safety settings", true).clicked() {
                self.panel_hidden = false;
                self.switch_tab(Tab::Settings);
                if self.tab == Tab::Settings {
                    self.settings_page = "Safety";
                }
            }
        } else if id.starts_with("rotary") && ui_kit::btn_sm(ui, "Open Rotary", true).clicked() {
            self.panel_hidden = false;
            self.switch_tab(Tab::Tools);
            if self.tab == Tab::Tools {
                self.tool_page = "Rotary";
            }
        }
    }

    /// One set of actions per state: Run; Hold and Stop job; Resume (or
    /// Continue job at a tool change) and Stop job; for a rejected line, Stop
    /// job and a two-step "Skip this line and continue".
    fn run_row(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let js = m.job.state;
        let rejected = match (&js, &m.job.pause_reason) {
            (JobState::Paused, Some(PauseReason::Error { line, .. })) => Some(*line),
            _ => None,
        };
        if rejected.is_none() {
            self.skip_ask = false;
        }
        ui.horizontal_wrapped(|ui| {
            let gap = space::M - ui.spacing().item_spacing.x;
            match (js, rejected) {
                (JobState::Paused, Some(line)) => {
                    self.stop_job_btn(ui);
                    ui.add_space(gap);
                    let g = gate::can_resume(m);
                    let r = ui_kit::motion_btn(ui, "Skip this line and continue…", g.allowed());
                    let r = if g.allowed() { ui_kit::tip(r, format!("Leave line {line} out and go on")) } else { g.explain(r) };
                    if !self.skip_ask && r.clicked() {
                        self.skip_ask = true;
                    }
                }
                (JobState::Paused, None) => {
                    match self.go_on(m) {
                        GoOn::ToolChange(g) => {
                            if g.explain(tone_btn(ui, "Continue job", Tone::Ok, g.allowed())).on_hover_text("Leave the tool change and go on with the job").clicked() {
                                self.resume(m);
                            }
                        }
                        go => {
                            let g = go.gate().cloned().unwrap_or_else(Gate::open);
                            if g.explain(tone_btn(ui, "Resume", Tone::Ok, g.allowed())).clicked() {
                                self.resume(m);
                            }
                        }
                    }
                    ui.add_space(gap);
                    self.stop_job_btn(ui);
                }
                (JobState::Running, _) => {
                    // After a feed hold the job still runs: Resume (cycle
                    // start), the same as the top bar.
                    if let GoOn::Cycle(g) = self.go_on(m) {
                        if g.explain(tone_btn(ui, "Resume", Tone::Ok, g.allowed())).on_hover_text("Resume from the hold (cycle start)").clicked() {
                            self.resume(m);
                        }
                    } else if tone_btn(ui, "Hold", Tone::Warn, true).on_hover_text("Feed hold: slow down and pause").clicked() {
                        // The same Hold as the top bar.
                        self.hold();
                    }
                    // With a pause routine set, the soft pause has its own
                    // name: it lets the sent lines finish first.
                    let pause_code = !self.cfg()["automations"]["on_pause"].as_str().unwrap_or("").trim().is_empty();
                    if pause_code && ui_kit::btn_sm(ui, "Pause after this move", true).on_hover_text("Stop sending, let the sent lines finish, then run the pause routine").clicked() {
                        self.be.call("job_pause", json!({}));
                    }
                    ui.add_space(gap);
                    self.stop_job_btn(ui);
                }
                (JobState::Stopping, _) => {
                    ui.spinner();
                    ui.label(RichText::new("Stopping the job…").color(T.warn));
                }
                _ => {
                    let g = self.run_gate(m);
                    let label = if self.start_line > 1 { format!("Run from line {}", self.start_line) } else { "Run".to_string() };
                    if g.explain(tone_btn(ui, &label, Tone::Ok, g.allowed())).clicked() {
                        self.start_run();
                    }
                }
            }
        });
        if let (true, Some(line)) = (self.skip_ask, rejected) {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("Skip line {line}? The next moves run without it.")).color(T.warn));
                if tone_btn(ui, "Yes, skip it", Tone::Warn, true).clicked() {
                    self.skip_line(m);
                }
                if ui_kit::btn_sm(ui, "Cancel", true).clicked() {
                    self.skip_ask = false;
                }
            });
        }
    }

    fn stop_job_btn(&mut self, ui: &mut egui::Ui) {
        if tone_btn(ui, "Stop job", Tone::Danger, true).on_hover_text("Stop sending the program; the machine stops at a safe point").clicked() {
            self.be.call("job_stop", json!({}));
        }
    }

    /// Why the job is paused (a banner without buttons; the run row has
    /// them), and the progress bar.
    fn job_status(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let js = m.job.state;
        if js == JobState::Paused {
            ui.add_space(space::XS);
            self.pause_banner(ui, m);
        }
        if js == JobState::None || js == JobState::Loaded {
            return;
        }
        let total = m.job.total_lines.max(1);
        let f = m.job.current_line.min(total) as f32 / total as f32;
        let (word, color) = match js {
            JobState::Running => ("Running", T.accent),
            JobState::Paused => ("Paused", T.warn),
            JobState::Stopping => ("Stopping", T.warn),
            JobState::Completed => ("Finished", T.ok),
            JobState::Stopped => ("Stopped", T.warn),
            _ => ("Failed", T.err),
        };
        ui.add_space(space::XS);
        ui.add(egui::ProgressBar::new(f).desired_height(PROGRESS_H).fill(color).corner_radius(radius::PILL));
        let rem = m.job.remaining_seconds.map(fmt_time).unwrap_or_else(|| "–".into());
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{word} · line {}/{}", m.job.current_line, total)).text_style(egui::TextStyle::Small));
            right_aligned(ui, "progress_times", |ui| {
                ui.label(RichText::new(format!("{} · left {}", fmt_time(m.job.elapsed_seconds), rem)).monospace().color(T.dim));
            });
        });
        let mut big = self.big_progress;
        let r = ui.checkbox(&mut big, RichText::new("Big progress").text_style(egui::TextStyle::Small)).on_hover_text("Distance mode: percent, time left, Hold and Stop job, large in the middle of the view");
        if r.changed() {
            self.big_progress = big;
            self.cfg_set(json!({ "big_progress": big }));
        }
    }

    /// The pause reason as a warn inset. A rejected line shows the line
    /// itself; a tool change points to its card.
    fn pause_banner(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let reason = m.job.pause_reason.clone();
        ui_kit::inset(ui, Tone::Warn, |ui| {
            let title = |ui: &mut egui::Ui, t: String| {
                let r = ui.label(RichText::new(t).strong().color(T.warn));
                ui_kit::a11y::live(&r, false);
            };
            match reason {
                Some(PauseReason::ProgramPause { line }) => {
                    title(ui, format!("Program paused at line {line}"));
                    ui.label(RichText::new("The program asked to stop here (M0/M1). Resume when ready.").text_style(egui::TextStyle::Small));
                }
                Some(PauseReason::Error { code, line, text }) => {
                    title(ui, format!("Line {line} was rejected"));
                    let code_line = self.program.lock().unwrap().as_ref().and_then(|p| p.lines.get(line.saturating_sub(1)).cloned());
                    if let Some(l) = code_line {
                        let r = ui.add(egui::Label::new(RichText::new(l.trim()).monospace().color(T.text)).truncate());
                        let name = format!("Rejected line: {}", l.trim());
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &name));
                    }
                    ui.label(RichText::new(format!("error {code}: {text}")).text_style(egui::TextStyle::Small));
                    ui.label(RichText::new("The next moves assume this line ran. Stop the job, or skip the line if you are sure.").text_style(egui::TextStyle::Small).color(T.dim));
                }
                Some(PauseReason::ToolChange { tool, line }) => {
                    ui.horizontal_wrapped(|ui| {
                        title(ui, format!("Tool change · T{tool} · line {line}"));
                        if self.tc_small {
                            if ui_kit::btn_sm(ui, "Show steps", true).clicked() {
                                self.tc_small = false;
                            }
                        } else {
                            ui.label(RichText::new("Follow the steps in the tool-change card.").text_style(egui::TextStyle::Small).color(T.dim));
                        }
                    });
                }
                Some(PauseReason::User) | None => {
                    title(ui, "Paused by you".into());
                    ui.label(RichText::new("Resume or stop the job.").text_style(egui::TextStyle::Small));
                }
            }
        });
    }

    /// Start line, Check, Test run and Outline.
    fn run_details(&mut self, ui: &mut egui::Ui, m: &MachineState, file: &Value) {
        let connected = m.connection.state == ConnState::Connected;
        let active = gate::job_active(m);
        let total = file["info"]["total_lines"].as_u64().unwrap_or(1) as usize;
        let idle_gate = if !connected { Gate::closed("Connect a machine first") } else if active { Gate::closed("Wait until the job ends") } else { Gate::open() };
        // The outline moves the machine: the same rule as Tools › Outline.
        let outline_gate = gate::machine_free(m);
        ui.horizontal_wrapped(|ui| {
            let l = ui.label(RichText::new("Start at line").text_style(egui::TextStyle::Small).color(T.dim));
            // Typed, not dragged: a drag would change the start by accident.
            ui.add(egui::DragValue::new(&mut self.start_line).range(1..=total.max(1)).speed(0.0)).labelled_by(l.id);
            // After a stop, suggest a restart a little before the stop line.
            if let Some(stop) = self.last_stop_line.filter(|_| !active) {
                let s = stop.saturating_sub(10).max(1);
                if ui_kit::btn_sm(ui, format!("Line {s}"), true).on_hover_text(format!("The last job stopped at line {stop}; start 10 lines earlier")).clicked() {
                    self.start_line = s;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            if idle_gate.explain(ui_kit::btn_sm(ui, "Check", idle_gate.allowed())).on_hover_text("Check the program fits the machine").clicked() {
                self.be.fetch("dry_run", "job_dry_run", json!({}));
            }
            if idle_gate.explain(ui_kit::btn_sm(ui, "Test run", idle_gate.allowed())).on_hover_text("Send the program in check mode: nothing moves").clicked() {
                self.be.fetch("check_run", "job_dry_run", json!({ "check": true }));
            }
        });
        ui.horizontal_wrapped(|ui| {
            let r = outline_gate.explain(ui_kit::motion_btn(ui, "Outline", outline_gate.allowed()));
            if r.on_hover_text("Trace the program's outline at safe height").clicked() {
                let feed = self.outline_feed;
                self.be.call("job_outline", json!({ "style": self.outline_style, "feed": feed }));
            }
            let shown = if self.outline_style == "detailed" { "Detailed" } else { "Square" };
            let r = egui::ComboBox::from_id_salt("outline_style").width(OUTLINE_STYLE_W).selected_text(shown).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.outline_style, "square".to_string(), "Square");
                ui.selectable_value(&mut self.outline_style, "detailed".to_string(), "Detailed");
            });
            r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("Outline style: {shown}")));
            ui.label(RichText::new("Speed").text_style(egui::TextStyle::Small).color(T.dim));
            let feed = self.outline_feed;
            let r = ui.add(
                egui::DragValue::new(&mut self.outline_feed)
                    .range(0.0..=20000.0)
                    .speed(0.0)
                    .custom_formatter(|v, _| if v <= 0.0 { "Rapid".into() } else { format!("{v:.0} mm/min") })
                    .custom_parser(|t| {
                        let t = t.trim().trim_end_matches("mm/min").trim();
                        if t.eq_ignore_ascii_case("rapid") { Some(0.0) } else { t.parse().ok() }
                    }),
            );
            r.widget_info(|| egui::WidgetInfo::slider(true, feed, "Outline speed"));
            let _ = ui_kit::tip(r, "Outline speed; Rapid moves at the machine's rapid rate");
        });

    }

    /// The summary of the last job, under the run row so it is seen
    /// without scrolling.
    fn job_summary_inset(&mut self, ui: &mut egui::Ui) {
        if let Some(s) = self.job_summary.clone() {
            let (title, tone) = match s.0 {
                JobState::Completed => ("Job finished", Tone::Ok),
                JobState::Stopped => ("Job stopped", Tone::Warn),
                _ => ("Job failed", Tone::Danger),
            };
            ui_kit::inset(ui, tone, |ui| {
                ui.label(RichText::new(title).strong().color(ui_kit::tone_color(tone)));
                ui.label(RichText::new(format!("{} · run time {} · {} lines", s.1, fmt_time(s.2), s.3)).text_style(egui::TextStyle::Small));
                if btn(ui, "Dismiss", true) {
                    self.job_summary = None;
                }
            });
        }
    }

    /// The program, one row per line: a gutter sized to the line numbers and
    /// the current line marked with an accent bar and number.
    fn gcode_list(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let active = gate::job_active(m);
        ui.horizontal(|ui| {
            section(ui, "G-code");
            right_aligned(ui, "gcode_header", |ui| {
                ui.checkbox(&mut self.follow_line, RichText::new("Follow").text_style(egui::TextStyle::Small)).on_hover_text("Keep the current line in view");
            });
        });
        let prog = self.program.lock().unwrap();
        let Some(p) = prog.as_ref() else {
            ui.label(RichText::new("Reading…").text_style(egui::TextStyle::Small).color(T.dim));
            return;
        };
        let font = egui::TextStyle::Monospace.resolve(ui.style());
        let digits = p.lines.len().max(1).to_string().len();
        let char_w = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
        let gutter_w = digits as f32 * char_w + space::S;
        let row_h = GCODE_ROW_H;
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
                        let row = ui.max_rect().expand2(vec2(space::XS, 1.0));
                        ui.painter().rect_filled(row, radius::SM, T.accent_soft);
                        let bar = Rect::from_min_size(row.min, vec2(CURRENT_BAR_W, row.height()));
                        ui.painter().rect_filled(bar, 0.0, ui_kit::tone_color(Tone::Primary));
                    }
                    let num_color = if is_cur { T.accent } else { T.dim };
                    ui.allocate_ui_with_layout(vec2(gutter_w, row_h), Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(format!("{n}")).monospace().color(num_color));
                    });
                    let c = if done { T.dim } else { T.text };
                    ui.add(egui::Label::new(RichText::new(&p.lines[i]).monospace().color(c)).truncate());
                });
            }
        });
    }

    /// Notices the start and end of a job. At the start, zero changes can no
    /// longer be undone; at the end, it shows a summary, remembers the stop
    /// line and checks the fit again for the next run.
    fn track_job_end(&mut self, m: &MachineState) {
        let js = m.job.state;
        let active = |j: JobState| matches!(j, JobState::Running | JobState::Paused | JobState::Stopping);
        let was_active = active(self.prev_job);
        if !was_active && active(js) {
            self.undo.clear();
        }
        if was_active && matches!(js, JobState::Completed | JobState::Stopped | JobState::Failed) {
            self.job_summary = Some((js, m.job.name.clone().unwrap_or_default(), m.job.elapsed_seconds, m.job.current_line));
            self.last_stop_line = (js != JobState::Completed).then_some(m.job.current_line).filter(|l| *l > 0);
            self.dry_rev = None;
        }
        self.prev_job = js;
    }

    /// G-code editor with find and save.
    /// While a job is being sent (`busy`) the program is shown read-only and
    /// cannot be saved.
    fn editor_window(&mut self, ctx: &egui::Context, busy: bool) {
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
                    let r = ui.add_enabled(!busy, egui::Button::new("Save as…"));
                    if ui_kit::tip(r, if busy { LOAD_BUSY } else { "Save to a new file" }).clicked() {
                        if let Some(p) = rfd::FileDialog::new().set_file_name("program.nc").save_file() {
                            save = Some(Some(p.to_string_lossy().to_string()));
                        }
                    }
                    let r = ui.add_enabled(!busy, egui::Button::new("Save"));
                    if ui_kit::tip(r, if busy { LOAD_BUSY } else { "Save to the same file" }).clicked() {
                        save = Some(None);
                    }
                });
            });
            if busy {
                ui.label(RichText::new("Read-only while a job runs.").small().color(T.warn));
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut ed.text).code_editor().interactive(!busy).desired_width(f32::INFINITY).desired_rows(28).id_salt("gcode_editor"));
            });
        });
        if let Some(path) = save.filter(|_| !busy) {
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
