//! Program card: open, recent, reload, edit, file facts, the fit check, run
//! controls, pause and error panels, the job summary and the G-code list.

use super::control::right_aligned;
use super::gate::{self, Gate};
use super::toolchange::GoOn;
use super::trust::Move;
use super::{btn, fmt_time, App, Tab};
use crate::backend::Shared;
use crate::theme::{card_frame, layout as metrics, radius, section, space, ty, Tone, T};
use crate::ui_kit::{self, icons::Icon, tone_btn_lg, Choice, Confirm};
use egui::{vec2, Align, Layout, Rect, RichText};
use serde_json::{json, Value};
use xsender_core::state::{ConnState, JobState, MachineState, PauseReason};

/// Stacked layout: height of the G-code list inside the scrolling card.
const NARROW_GCODE_H: f32 = 240.0;
/// Wide layout: the details are as tall as their content, but always leave
/// the G-code list at least this much; with less room they scroll.
const GCODE_MIN_H: f32 = 200.0;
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
/// What to do after the fit check's "Move work zero".
const MOVE_ZERO_HINT: &str = "Jog to the new start, then Set 0";
/// Fit-check rows shown before "See all".
const DRY_ROWS: usize = 4;
/// Default size of the G-code editor window.
const EDITOR_SIZE: egui::Vec2 = egui::vec2(640.0, 520.0);
/// The restart offer after a stop starts this many lines earlier.
const RESTART_BACK: usize = 10;
/// Why loading, closing or reloading a program is refused.
pub(super) const LOAD_BUSY: &str = "Stop the job before loading another program";

/// Whether a program may be loaded, closed or reloaded: not while a job is
/// being sent (running, paused or stopping).
pub(super) fn load_gate(m: Option<&MachineState>) -> Gate {
    if m.is_some_and(gate::job_active) { Gate::closed(LOAD_BUSY) } else { Gate::open() }
}

/// The warning count after the fit check's all-clear ("· 1 warning"), or
/// `None` without warnings. Drawn in the warn colour, apart from the green
/// "Fits the machine" (VD-01).
pub(super) fn warnings_text(warnings: usize) -> Option<String> {
    match warnings {
        0 => None,
        1 => Some("· 1 warning".into()),
        w => Some(format!("· {w} warnings")),
    }
}

/// The progress word and bar colour for a job state. Stopped is dim: a
/// plain end, not amber like a pause next to a green Idle.
pub(super) fn progress_look(js: JobState) -> (&'static str, egui::Color32) {
    match js {
        JobState::Running => ("Running", T.accent),
        JobState::Paused => ("Paused", T.warn),
        JobState::Stopping => ("Stopping", T.warn),
        JobState::Completed => ("Finished", T.ok),
        JobState::Stopped => ("Stopped", T.dim),
        _ => ("Failed", T.err),
    }
}

/// A job is being sent (or stops): its state word follows the pill.
fn live_job(js: JobState) -> bool {
    matches!(js, JobState::Running | JobState::Paused | JobState::Stopping)
}

/// The fit line while the position may be wrong (an alarm, or the window's
/// "position not trusted" mark).
const FIT_UNSURE: &str = "Fit not checked – home first";

/// "Running · line 63/118" and the times: on one row with the times at the
/// right when both fit, else the times on a line of their own – never past
/// the card's padding.
fn progress_row(ui: &mut egui::Ui, state: &str, times: &str) {
    let small = egui::TextStyle::Small.resolve(ui.style());
    let w = |t: &str| ui.painter().layout_no_wrap(t.to_string(), small.clone(), egui::Color32::PLACEHOLDER).size().x;
    let fits = w(state) + ui.spacing().item_spacing.x * 2.0 + w(times) <= ui.available_width();
    let times_label = |ui: &mut egui::Ui| {
        ui.label(RichText::new(times).text_style(egui::TextStyle::Small).color(T.dim));
    };
    if fits {
        ui.horizontal(|ui| {
            ui.label(RichText::new(state).text_style(egui::TextStyle::Small));
            ui.with_layout(Layout::right_to_left(Align::Center), times_label);
        });
    } else {
        ui.label(RichText::new(state).text_style(egui::TextStyle::Small));
        times_label(ui);
    }
}

/// "1 problem blocks the run", "3 problems block the run".
pub(super) fn blocking_text(n: usize) -> String {
    if n == 1 { "1 problem blocks the run".into() } else { format!("{n} problems block the run") }
}

/// Feed for the plunge when the program set none (the daemon's default).
const RESTART_FEED: f64 = 200.0;

/// What "Run from line N" does, read with the daemon's own G-code reader
/// (`xsender_gcode::state_before_line`, which also reads compact words such
/// as `M3S12000`) and in the order the daemon's `job_run` sends it: what
/// the program set before `line` (1-based), then the moves before the line
/// runs. `top` is the program's highest Z (mm), `safe` the safe height and
/// `delay` the spindle delay (s), from the settings; `start_code` says
/// whether a start code is set (the daemon sends it before everything else).
pub(super) fn run_from_summary(lines: &[String], line: usize, top: Option<f64>, safe: f64, delay: f64, start_code: bool) -> String {
    use xsender_gcode::{fmt_num, SpindleDir};
    let (m, pos) = xsender_gcode::state_before_line(lines, line);
    let tool = if m.tool > 0 { format!("T{}", m.tool) } else { "not set".into() };
    let dir = match m.spindle {
        SpindleDir::Cw => Some("clockwise"),
        SpindleDir::Ccw => Some("counter-clockwise"),
        SpindleDir::Off => None,
    };
    let spindle = dir.map_or_else(|| "off".to_string(), |d| format!("on, {d} at {:.0} rpm", m.speed));
    let mut steps: Vec<String> = start_code.then(|| "run your start code".to_string()).into_iter().collect();
    steps.push(format!("lift to Z{}", fmt_num(top.unwrap_or(5.0).max(safe))));
    steps.push(format!("go to X{} Y{}", fmt_num(pos[0]), fmt_num(pos[1])));
    if let Some(d) = dir {
        steps.push(format!("start the spindle {d} at {:.0} rpm", m.speed));
    }
    match (m.flood, m.mist) {
        (true, true) => steps.push("turn on flood and mist coolant".into()),
        (true, false) => steps.push("turn on flood coolant".into()),
        (false, true) => steps.push("turn on mist coolant".into()),
        _ => {}
    }
    if dir.is_some() && delay > 0.0 {
        steps.push(format!("wait {} s", fmt_num(delay)));
    }
    let feed = if m.feed > 0.0 { m.feed } else { RESTART_FEED };
    steps.push(format!("feed down to Z{} at {} mm/min", fmt_num(pos[2]), fmt_num(feed)));
    format!(
        "Before line {line} the program set: units mm (G21) · work offset G{} · spindle {spindle} · tool {tool}.\n\nThen the machine will {} (work coordinates, mm), and the job goes on from line {line}. Check the tool is clear of the stock and clamps.",
        53 + u32::from(m.wcs),
        steps.join(", ")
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
            // The run row, the job's state and anything that blocks the run
            // stay put; the rest scrolls.
            if let Some(m) = m.as_ref() {
                // While the tool-change card shows its steps it has the
                // job's actions; the card here keeps the one-line reason.
                if !self.tc_steps_shown(m) {
                    self.run_row(ui, m);
                }
                self.job_status(ui, m);
            }
            self.job_summary_inset(ui, m.as_ref());
            if self.narrow {
                ui.separator();
                super::layout::card_body(ui, "program_scroll", |ui| {
                    self.run_blockers(ui, &file, m.as_ref());
                    self.program_details(ui, &file, m.as_ref());
                    if let Some(m) = m.as_ref() {
                        ui.separator();
                        let w = ui.available_width();
                        ui.allocate_ui(vec2(w, NARROW_GCODE_H), |ui| self.gcode_list(ui, m));
                    }
                });
                return;
            }
            self.run_blockers(ui, &file, m.as_ref());
            ui.separator();
            // Wide: the details are as tall as their content (so no row is
            // cut in half at the usual window size) and the G-code list takes
            // the rest; with too little room the details scroll.
            let room = (ui.available_height() - GCODE_MIN_H).max(0.0);
            let out = egui::ScrollArea::vertical().id_salt("program_details").max_height(room).auto_shrink([false, true]).show(ui, |ui| {
                self.program_details(ui, &file, m.as_ref());
            });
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

    /// What stops the next run, kept in view: the rotary prompt (with its
    /// fix buttons) and the fit check's summary and blocking problems.
    fn run_blockers(&mut self, ui: &mut egui::Ui, file: &Value, m: Option<&MachineState>) {
        self.rotary_prompt(ui, file, m);
        if let Some(d) = self.fit_slot() {
            self.fit_summary(ui, &d);
        }
    }

    /// The fit check result for the next run, while no job is being sent.
    fn fit_slot(&self) -> Option<Value> {
        let d_slot = self.be.shared.lock().unwrap().slots.get("dry_run").cloned();
        let busy = self.frame_machine.as_ref().is_some_and(|m| matches!(m.job.state, JobState::Running | JobState::Paused));
        d_slot.filter(|d| d.is_object() && !busy)
    }

    /// The "Run from line N?" summary (see `run_from_summary`), read once
    /// per line and program instead of every frame the dialog is open.
    fn run_from_text(&mut self, n: usize) -> String {
        let prog = self.program.clone();
        let prog = prog.lock().unwrap();
        let Some(p) = prog.as_ref() else { return "The program is still being read.".into() };
        if let Some((line, rev, text)) = &self.run_from_text
            && (*line, *rev) == (n, p.revision)
        {
            return text.clone();
        }
        let cfg = self.cfg();
        let top = self.be.shared.lock().unwrap().status.as_ref().and_then(|s| s["file"]["info"]["bounds"]["max"][2].as_f64());
        let start_code = !cfg["automations"]["on_start"].as_str().unwrap_or("").trim().is_empty();
        let text = run_from_summary(&p.lines, n, top, cfg["safe_height"].as_f64().unwrap_or(5.0), cfg["spindle_delay_s"].as_f64().unwrap_or(3.0), start_code);
        self.run_from_text = Some((n, p.revision, text.clone()));
        text
    }

    /// Whether the tool-change card shows its steps (a tool-change pause,
    /// not folded with Hide steps).
    pub(super) fn tc_steps_shown(&self, m: &MachineState) -> bool {
        gate::tool_change_pause(m) && !self.tc_small
    }

    /// Facts, the fit-check warnings, start line, checks and outline.
    fn program_details(&mut self, ui: &mut egui::Ui, file: &Value, m: Option<&MachineState>) {
        self.program_facts(ui, file);
        if let Some(d) = self.fit_slot() {
            self.fit_warnings(ui, &d);
        }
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
        // Not homed since an alarm that may lose position (owner decision Q1).
        let trust = self.move_gate(m, Move::Run);
        if !trust.allowed() {
            return trust;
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
            self.run_from_text = None;
            self.restore_start_line();
            return;
        };
        let n = self.start_line;
        let before = self.run_from_text(n);
        let title = format!("Run from line {n}?");
        let body = format!("The job skips lines 1 to {}. {before}", n - 1);
        let risky = format!("Start at line {n}");
        let c = Confirm { id: "run_from", title: &title, body: &body, safe: "Cancel", risky: &risky, risky_tone: Tone::Ok };
        match ui_kit::confirm_modal(ctx, &c) {
            Choice::Open => {}
            Choice::Safe => {
                self.run_from_confirm = false;
                self.restore_start_line();
            }
            Choice::Risky => {
                self.run_from_confirm = false;
                self.start_line_before_restart = None;
                if self.run_gate(m).allowed() {
                    self.be.call("job_run", json!({ "start_line": n }));
                }
            }
        }
    }

    /// Puts back the start line the job summary's restart replaced, when
    /// its question ends without a run.
    fn restore_start_line(&mut self) {
        if let Some(n) = self.start_line_before_restart.take() {
            self.start_line = n;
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
                // Neutral: the card's main button is Run, or "Open G-code
                // file…" on the empty card (UI plan E6a).
                let r = ui_kit::tone_btn_styled(ui, "Open…", Tone::Neutral, load.allowed(), vec2(0.0, metrics::current().control_h), egui::TextStyle::Button);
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
            if ui_kit::tip(ui_kit::menu_item(ui, "Edit", true), hint).clicked()
                && let Some(p) = self.program.lock().unwrap().as_ref()
            {
                self.editor = Some(Editor { text: p.lines.join("\n"), find: String::new(), hit: 0 });
            }
            if !file["path"].is_null() {
                let r = load.explain(ui_kit::menu_item(ui, "Reload", load.allowed()));
                if ui_kit::tip(r, "Read the file again from disk").clicked() {
                    self.be.call_toast("file_reload", json!({}), "Program reloaded");
                }
            }
            let r = load.explain(ui_kit::menu_item(ui, "Close", load.allowed()));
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
            let r = load.explain(ui_kit::menu_item(ui, &name, load.allowed()));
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
        // One text line per row: no control-height floor between the rows.
        egui::Grid::new("file_stats").num_columns(2).spacing(vec2(gap, space::XS)).min_row_height(row_h).min_col_width(FACT_KEY_W).show(ui, |ui| {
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
        self.tool_change_line(ui, info);
        let warn_n = info["invalid_lines"].as_array().map(|a| a.len()).unwrap_or(0) + info["unsupported"].as_array().map(|a| a.len()).unwrap_or(0);
        if warn_n > 0 {
            ui.label(RichText::new(format!("{warn_n} lines need a look (see Info)")).text_style(egui::TextStyle::Small).color(T.warn));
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

    /// "Tool changes: Pause · change…" for a program with M6: what xsender
    /// does at each change, and a link to Settings › Tool change (UI plan
    /// D1a).
    fn tool_change_line(&mut self, ui: &mut egui::Ui, info: &Value) {
        if info["tool_changes"].as_array().is_none_or(|a| a.is_empty()) {
            return;
        }
        let strategy = self.cfg()["toolchange"]["strategy"].as_str().unwrap_or("pause").to_string();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = space::XS;
            ui.label(RichText::new(format!("Tool changes: {}", super::toolchange_name(&strategy))).small());
            ui.label(RichText::new("·").small().color(T.dim));
            let r = ui.link(RichText::new("change…").small());
            if ui_kit::tip(r, "Open Settings › Tool change").clicked() {
                self.panel_hidden = false;
                self.switch_tab(Tab::Settings);
                if self.tab == Tab::Settings {
                    self.settings_search.clear();
                    self.go_settings_page("Tool change");
                }
            }
        });
    }

    /// The fit check's summary line and every blocking problem (each with
    /// a fix where there is one). The all-clear is green only while the run
    /// can start: when something else blocks it (the rotary setup), it is
    /// dim and the Run reason line above says what.
    fn fit_summary(&mut self, ui: &mut egui::Ui, d: &Value) {
        let ok = d["ok"].as_bool().unwrap_or(false);
        let blocking: Vec<Value> = d["blocking"].as_array().cloned().unwrap_or_default();
        let warnings = d["warnings"].as_array().map(|a| a.len()).unwrap_or(0);
        let held = self.frame_machine.as_ref().is_some_and(|m| !self.run_gate(m).allowed());
        // The check used the position from before an alarm that may have
        // lost it: no all-clear until a homing (or "I checked").
        let unsure = self.trust.alarm().is_some() || self.frame_machine.as_ref().is_some_and(|m| m.status.state == "Alarm");
        if ok && unsure {
            ui.label(RichText::new(FIT_UNSURE).small().color(T.warn));
        } else if ok {
            // "Fits the machine" green (dim while something else blocks the
            // run), the warning count after it in the warn colour: a
            // warning never reads as all-clear.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = space::XS;
                ui.label(RichText::new("Fits the machine").small().color(if held { T.dim } else { T.ok }));
                if let Some(w) = warnings_text(warnings) {
                    ui.label(RichText::new(w).small().color(T.warn));
                }
            });
        } else {
            ui.label(RichText::new(blocking_text(blocking.len())).small().color(T.err));
        }
        let past_travel = blocking.iter().any(|i| i["id"].as_str().is_some_and(|id| id.starts_with("out_of_bounds")));
        if !past_travel {
            self.move_zero_hint = false;
        }
        for i in &blocking {
            let id = i["id"].as_str().unwrap_or("");
            let msg = i["message"].as_str().unwrap_or("");
            // A pointer to the banner is part of the sentence (one label,
            // so it never breaks between two pieces, VD M-2); in alarm the
            // banner has the one right next step, so the daemon's generic
            // "Home or unlock first" is not repeated (UX N-L4).
            match (id, self.fit_hint(id)) {
                ("alarm", Some(hint)) => {
                    ui.label(RichText::new(format!("· The machine is in alarm – {hint}")).small().color(T.err));
                }
                (_, Some(hint)) => {
                    ui.label(RichText::new(format!("· {msg} – {hint}")).small().color(T.err));
                }
                (_, None) => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(format!("· {msg}")).small().color(T.err));
                        self.fit_fix(ui, id);
                    });
                }
            }
        }
        if past_travel {
            self.past_travel_fixes(ui);
        }
    }

    /// The fixes for a program that passes the travel, once for the whole
    /// list (UI plan C3b): "Go to start" is Control's Go to XY0, with its
    /// gate, so the person sees where the program starts; "Move work zero"
    /// only shows the way to Set 0 (owner decision 2026-12-16: no new kind
    /// of motion). Last, quiet, the setting that turns the travel check off
    /// for every job.
    fn past_travel_fixes(&mut self, ui: &mut egui::Ui) {
        let go = match self.frame_machine.as_ref() {
            Some(m) => self.move_gate(m, Move::GotoXY),
            None => Gate::closed("Connect a machine first"),
        };
        ui.horizontal_wrapped(|ui| {
            let r = go.explain(ui_kit::btn_sm(ui, "Go to start", go.allowed()));
            let r = if go.allowed() { ui_kit::tip(r, "Rapid to work X0 Y0 at safe height: where the program starts") } else { r };
            if r.clicked() {
                self.be.call("goto_zero", json!({ "axes": "XY" }));
            }
            if ui_kit::tip(ui_kit::btn_sm(ui, "Move work zero", true), "Show Set 0 on the Control tab").clicked() {
                self.show_set_zero();
            }
        });
        if self.move_zero_hint {
            ui_kit::help(ui, MOVE_ZERO_HINT);
        }
        // On one line: wrapped, its click box would span two lines and
        // miss the click.
        let link = ui.scope(|ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            ui.link(RichText::new("Open Safety settings").small())
        });
        if link.inner.clicked() {
            self.panel_hidden = false;
            self.switch_tab(Tab::Settings);
            if self.tab == Tab::Settings {
                self.settings_page = "Safety";
            }
        }
    }

    /// "Move work zero": the Control tab, scrolled up to Set 0, with the
    /// hint of what to do there.
    fn show_set_zero(&mut self) {
        self.panel_hidden = false;
        self.switch_tab(Tab::Control);
        if self.tab == Tab::Control {
            self.reveal_set_zero = true;
            self.move_zero_hint = true;
        }
    }

    /// The fit check's warnings, the first few or all.
    fn fit_warnings(&mut self, ui: &mut egui::Ui, d: &Value) {
        let warnings: Vec<Value> = d["warnings"].as_array().cloned().unwrap_or_default();
        let total = warnings.len();
        let shown = if self.dry_all { total } else { DRY_ROWS };
        for i in warnings.iter().take(shown) {
            ui_kit::field_warning(ui, i["message"].as_str().unwrap_or(""));
        }
        if total > DRY_ROWS {
            let text = if self.dry_all { "Show fewer".to_string() } else { format!("See all ({total})") };
            if ui_kit::btn_sm(ui, text, true).clicked() {
                self.dry_all = !self.dry_all;
            }
        }
    }

    /// A pointer instead of a fix button: in an alarm Home does not clear,
    /// the alarm banner has the next step (unlock and jog away).
    fn fit_hint(&self, id: &str) -> Option<&'static str> {
        let m = self.frame_machine.as_ref();
        let in_alarm = m.is_some_and(|m| m.status.state == "Alarm");
        let home = m.map(gate::can_home).unwrap_or_else(|| Gate::closed("Connect a machine first"));
        (matches!(id, "not_homed" | "alarm") && in_alarm && !home.allowed()).then_some("see the alarm banner")
    }

    /// The direct fix for a blocking fit-check problem, if there is one.
    /// A program past the travel gets its fixes once, after the whole list
    /// (`past_travel_fixes`).
    fn fit_fix(&mut self, ui: &mut egui::Ui, id: &str) {
        let m = self.frame_machine.clone();
        if matches!(id, "not_homed" | "alarm") {
            // Homing clears some alarms, so it is offered there too – but
            // only where the alarm banner offers it as well (`can_home`):
            // after a limit (1, 2) the banner's next step is to unlock and
            // jog away, and two different next steps would contradict each
            // other (`fit_hint` says so instead).
            let g = m.as_ref().map(gate::can_home).unwrap_or_else(|| Gate::closed("Connect a machine first"));
            if g.explain(ui_kit::btn_sm(ui, "Home now", g.allowed())).clicked() {
                self.be.call("home", json!({}));
            }
        } else if id.starts_with("rotary") && ui_kit::btn_sm(ui, "Open Rotary", true).clicked() {
            self.panel_hidden = false;
            self.switch_tab(Tab::Tools);
            if self.tab == Tab::Tools {
                self.tool_page = "Rotary";
            }
        }
    }

    /// The go-on action of each state: Run; Resume (or Continue job at a
    /// tool change); for a rejected line a two-step "Skip this line and
    /// continue". Hold and Stop job live only in the safety cluster, which
    /// keeps them in every state and layout (UI plan B3b).
    fn run_row(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let js = m.job.state;
        let rejected = match (&js, &m.job.pause_reason) {
            (JobState::Paused, Some(PauseReason::Error { line, .. })) => Some(*line),
            _ => None,
        };
        // The question belongs to its line: another rejected line (after a
        // resume from elsewhere) starts over at the first step.
        if self.skip_ask.is_some() && self.skip_ask != rejected {
            self.skip_ask = None;
        }
        ui.horizontal_wrapped(|ui| {
            match (js, rejected) {
                (JobState::Paused, Some(line)) => {
                    // The go-on action, where Resume sits in the other
                    // pauses (UX N-L2).
                    let g = gate::can_resume(m);
                    let r = ui_kit::motion_btn(ui, "Skip this line and continue…", g.allowed());
                    let r = if g.allowed() { ui_kit::tip(r, format!("Leave line {line} out and go on")) } else { g.explain(r) };
                    if self.skip_ask.is_none() && r.clicked() {
                        self.skip_ask = Some(line);
                    }
                }
                (JobState::Paused, None) => {
                    match self.go_on_shown(m) {
                        // Something moves (a jog at a tool change or an M0
                        // pause): nothing goes on yet, and the safety
                        // cluster's Hold stops it (UX N-L1).
                        GoOn::Nothing => {}
                        GoOn::ToolChange(g) => {
                            if g.explain(tone_btn_lg(ui, "Continue job", Tone::Ok, g.allowed())).on_hover_text("Leave the tool change and go on with the job").clicked() {
                                self.resume(m);
                            }
                        }
                        go => {
                            let g = go.gate().cloned().unwrap_or_else(Gate::open);
                            if g.explain(tone_btn_lg(ui, "Resume", Tone::Ok, g.allowed())).clicked() {
                                self.resume(m);
                            }
                        }
                    }
                }
                (JobState::Running, _) => {
                    // After a feed hold the job still runs: Resume (cycle
                    // start), the same as the top bar.
                    if let GoOn::Cycle(g) = self.go_on(m)
                        && g.explain(tone_btn_lg(ui, "Resume", Tone::Ok, g.allowed())).on_hover_text("Resume from the hold (cycle start)").clicked()
                    {
                        self.resume(m);
                    }
                    // With a pause routine set, the soft pause has its own
                    // name: it lets the sent lines finish first.
                    let pause_code = !self.cfg()["automations"]["on_pause"].as_str().unwrap_or("").trim().is_empty();
                    if pause_code && ui_kit::btn_sm(ui, "Pause after this move", true).on_hover_text("Stop sending, let the sent lines finish, then run the pause routine").clicked() {
                        self.be.call("job_pause", json!({}));
                    }
                }
                (JobState::Stopping, _) => {
                    ui.spinner();
                    ui.label(RichText::new("Stopping the job…").color(T.warn));
                }
                _ => {
                    let g = self.run_gate(m);
                    let label = if self.start_line > 1 { format!("Run from line {}", self.start_line) } else { "Run".to_string() };
                    if g.explain(tone_btn_lg(ui, &label, Tone::Ok, g.allowed())).clicked() {
                        self.start_run();
                    }
                }
            }
        });
        // Why Run is off, readable without hover (touch, gloves) – unless
        // the fit check's list just below says it (UI plan C3: once).
        if !gate::job_active(m) && !self.fit_says_why(m) {
            let g = self.run_gate(m);
            if !g.allowed() {
                // One line when Outline is off for the same reason (UX-L7).
                let what = if self.outline_shares_run_reason(m) { "Run and Outline are off" } else { "Run is off" };
                ui_kit::off_line(ui, what, g.reason());
            }
        }
        if let Some(line) = rejected.filter(|l| self.skip_ask == Some(*l)) {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("Skip line {line}? The next moves run without it.")).color(T.warn));
                if tone_btn_lg(ui, "Yes, skip it", Tone::Warn, true).clicked() {
                    self.skip_line(m);
                }
                if ui_kit::btn_sm(ui, "Cancel", true).clicked() {
                    self.skip_ask = None;
                }
            });
        }
    }

    /// The progress row's state word for a job being sent: the pill's word
    /// (C1), so it never says "Running" with the link down or the door
    /// open. A pause keeps the `plain` word ("Paused"): its banner above says
    /// why.
    fn progress_word(&self, m: &MachineState, plain: &str) -> String {
        let (word, _) = self.with_trust(gate::state_word(m));
        if word.starts_with("Paused") { plain.to_string() } else { word }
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
        let (word, color) = progress_look(js);
        let word = if live_job(js) { self.progress_word(m, word) } else { word.to_string() };
        ui.add_space(space::XS);
        ui.add(egui::ProgressBar::new(f).desired_height(PROGRESS_H).fill(color).corner_radius(radius::PILL));
        // The time left and Big progress only mean something while the job
        // goes on; after it ends they would be stale or dead.
        let live = matches!(js, JobState::Running | JobState::Paused);
        let state = format!("{word} · line {}/{}", m.job.current_line, total);
        let times = if live {
            let rem = m.job.remaining_seconds.map(fmt_time).unwrap_or_else(|| "–".into());
            format!("{} · left {}", fmt_time(m.job.elapsed_seconds), rem)
        } else {
            fmt_time(m.job.elapsed_seconds)
        };
        progress_row(ui, &state, &times);
        if self.narrow && live {
            self.current_line_row(ui, m);
        }
        if !live {
            return;
        }
        let mut big = self.big_progress;
        let r = ui.checkbox(&mut big, RichText::new("Big progress").text_style(egui::TextStyle::Small)).on_hover_text("Distance mode: percent, time left, Hold and Stop job, large in the middle of the view");
        if r.changed() {
            self.big_progress = big;
            self.cfg_set(json!({ "big_progress": big }));
        }
    }

    /// Stacked layout: the line being cut, under the progress bar (the
    /// G-code list is further down the card there).
    fn current_line_row(&self, ui: &mut egui::Ui, m: &MachineState) {
        let n = m.job.current_line;
        let line = self.program.lock().unwrap().as_ref().and_then(|p| p.lines.get(n.saturating_sub(1)).cloned());
        if let Some(l) = line.filter(|_| n > 0) {
            ui.add(egui::Label::new(RichText::new(format!("line {n}: {}", l.trim())).monospace().color(T.text)).truncate());
        }
    }

    /// The pause reason as a warn inset. A rejected line shows the line
    /// itself; a tool change points to its card.
    fn pause_banner(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let reason = m.job.pause_reason.clone();
        ui_kit::inset(ui, Tone::Warn, |ui| {
            let title = |ui: &mut egui::Ui, t: String| {
                let r = ui.label(RichText::new(t).family(ty::semibold()).color(T.warn));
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
                    // Title and help on their own lines, like the other
                    // pause reasons.
                    title(ui, format!("Tool change · T{tool} · line {line}"));
                    if self.tc_small {
                        if ui_kit::btn_sm(ui, "Show steps", true).clicked() {
                            self.tc_small = false;
                        }
                        // Continue here and in the top bar says why only on
                        // hover; folded, the card cannot (UX L-3).
                        let g = match self.go_on(m) {
                            GoOn::ToolChange(g) => g,
                            _ => Gate::closed("No tool change is waiting"),
                        };
                        if !g.allowed() {
                            ui_kit::off_line(ui, "Continue is off", g.reason());
                        }
                    } else {
                        ui.label(RichText::new("Follow the steps in the tool-change card.").text_style(egui::TextStyle::Small).color(T.dim));
                    }
                }
                Some(PauseReason::User) | None => {
                    title(ui, "Paused by you".into());
                    ui.label(RichText::new("Resume or stop the job.").text_style(egui::TextStyle::Small));
                }
            }
        });
    }

    /// Whether the fit check is what keeps Run off: its list in this card
    /// says why, so the Run line does not repeat it.
    fn fit_says_why(&self, m: &MachineState) -> bool {
        gate::machine_free(m).allowed() && self.fit_slot().is_some_and(|d| d["ok"].as_bool() == Some(false))
    }

    /// Run and Outline are both off for one reason (an alarm, no
    /// connection): the Run line names both, and Outline has no line of its
    /// own.
    fn outline_shares_run_reason(&self, m: &MachineState) -> bool {
        let (run, outline) = (self.run_gate(m), self.move_gate(m, Move::Outline));
        !gate::job_active(m) && !run.allowed() && !outline.allowed() && run.reason() == outline.reason()
    }

    /// Outline, then the "Run options" fold: start line, outline shape and
    /// speed, Check and Test run – set-up, not the moment's action (UI plan
    /// B5). The run button names a start line chosen in the fold.
    fn run_details(&mut self, ui: &mut egui::Ui, m: &MachineState, file: &Value) {
        let active = gate::job_active(m);
        // The outline moves the machine sideways: a free machine and a
        // trusted position, like every sideways move.
        let outline_gate = self.move_gate(m, Move::Outline);
        if !outline_gate.allowed() && !active && !self.outline_shares_run_reason(m) {
            ui_kit::off_line(ui, "Outline is off", outline_gate.reason());
        }
        let r = outline_gate.explain(ui_kit::motion_btn(ui, "Outline", outline_gate.allowed()));
        if r.on_hover_text("Trace the program's outline at safe height").clicked() {
            let feed = self.outline_feed;
            self.be.call("job_outline", json!({ "style": self.outline_style, "feed": feed }));
        }
        egui::CollapsingHeader::new("Run options").id_salt("run_options").default_open(false).show(ui, |ui| {
            self.run_options(ui, m, file);
        });
    }

    /// The inside of the "Run options" fold.
    fn run_options(&mut self, ui: &mut egui::Ui, m: &MachineState, file: &Value) {
        let connected = m.connection.state == ConnState::Connected;
        let active = gate::job_active(m);
        let total = file["info"]["total_lines"].as_u64().unwrap_or(1) as usize;
        let idle_gate = if !connected { Gate::closed("Connect a machine first") } else if active { Gate::closed("Wait until the job ends") } else { Gate::open() };
        ui.horizontal_wrapped(|ui| {
            let l = ui.label(RichText::new("Start at line").text_style(egui::TextStyle::Small).color(T.dim));
            // Typed, not dragged: a drag would change the start by accident.
            ui.add(egui::DragValue::new(&mut self.start_line).range(1..=total.max(1)).speed(0.0)).labelled_by(l.id);
        });
        ui.horizontal_wrapped(|ui| {
            let shown = if self.outline_style == "detailed" { "Detailed" } else { "Square" };
            let r = egui::ComboBox::from_id_salt("outline_style").width(OUTLINE_STYLE_W).selected_text(shown).show_ui(ui, |ui| {
                for (v, t) in [("square", "Square"), ("detailed", "Detailed")] {
                    if ui_kit::menu_option(ui, self.outline_style == v, t).clicked() {
                        self.outline_style = v.to_string();
                    }
                }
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
        ui.horizontal_wrapped(|ui| {
            if idle_gate.explain(ui_kit::btn_sm(ui, "Check", idle_gate.allowed())).on_hover_text("Check the program fits the machine").clicked() {
                self.be.fetch("dry_run", "job_dry_run", json!({}));
            }
            if idle_gate.explain(ui_kit::btn_sm(ui, "Test run", idle_gate.allowed())).on_hover_text("Send the program in check mode: nothing moves").clicked() {
                self.be.fetch("check_run", "job_dry_run", json!({ "check": true }));
            }
        });
    }

    /// The summary of the last job, under the run row so it is seen
    /// without scrolling. After a stop or a failure it offers the restart a
    /// little before the stop line, through the "Run from line N?" confirm
    /// (UI plan C2).
    fn job_summary_inset(&mut self, ui: &mut egui::Ui, m: Option<&MachineState>) {
        let Some((js, name, secs, lines)) = self.job_summary.clone() else { return };
        // Stopped is a plain end (dim), not a warning like a pause.
        let (title, detail, tone) = match js {
            JobState::Completed => (format!("Job finished · {}", fmt_time(secs)), format!("{name} · {lines} lines"), Tone::Ok),
            JobState::Stopped => ("Job stopped".to_string(), format!("{name} · run time {} · {lines} lines", fmt_time(secs)), Tone::Neutral),
            _ => ("Job failed".to_string(), format!("{name} · run time {} · {lines} lines", fmt_time(secs)), Tone::Danger),
        };
        let restart = m.filter(|m| !gate::job_active(m)).zip(self.restart_line());
        ui_kit::inset(ui, tone, |ui| {
            ui.label(RichText::new(title).family(ty::semibold()).color(ui_kit::tone_color(tone)));
            ui.label(RichText::new(detail).text_style(egui::TextStyle::Small));
            ui.horizontal_wrapped(|ui| {
                if let Some((m, n)) = restart {
                    // Run with a start line: the same gate as Run.
                    let g = self.run_gate(m);
                    let r = ui_kit::btn_sm(ui, format!("Run from line {n}…"), g.allowed());
                    let r = if g.allowed() { ui_kit::tip(r, format!("Start {RESTART_BACK} lines before the stop; asks first")) } else { g.explain(r) };
                    if r.clicked() {
                        self.start_line_before_restart = Some(std::mem::replace(&mut self.start_line, n));
                        self.run_from_confirm = true;
                    }
                }
                if btn(ui, "Dismiss", true) {
                    self.job_summary = None;
                }
            });
        });
    }

    /// Where a restart after a stop begins: `RESTART_BACK` lines before the
    /// stop line, or `None` when that is the first line (Run does that).
    fn restart_line(&self) -> Option<usize> {
        self.last_stop_line.map(|stop| stop.saturating_sub(RESTART_BACK)).filter(|n| *n > 1)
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
                        let row = ui.max_rect().expand2(vec2(space::XS, space::XXS / 2.0));
                        ui.painter().rect_filled(row, radius::SM, T.accent_soft);
                        let bar = Rect::from_min_size(row.min, vec2(CURRENT_BAR_W, row.height()));
                        ui.painter().rect_filled(bar, 0.0, ui_kit::tone_color(Tone::Primary));
                    }
                    // The accent bar marks the current line; its number is
                    // `text` (accent on the soft fill is below 4.5:1).
                    let num_color = if is_cur { T.text } else { T.dim };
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
        let centre = ctx.content_rect().center();
        ui_kit::dialog(ctx, "Edit program", &mut open, |w| w.default_size(EDITOR_SIZE).pivot(egui::Align2::CENTER_CENTER).default_pos(centre), |ui| {
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut ed.find).hint_text("Find").desired_width(180.0));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Find"));
                let hits: Vec<usize> = if ed.find.is_empty() { vec![] } else { ed.text.lines().enumerate().filter(|(_, l)| l.to_lowercase().contains(&ed.find.to_lowercase())).map(|(i, _)| i + 1).collect() };
                if r.changed() {
                    ed.hit = 0;
                }
                let label = if ed.find.is_empty() { String::new() } else if hits.is_empty() { "no match".into() } else { format!("{} matches · line {}", hits.len(), hits[ed.hit % hits.len()]) };
                if ui_kit::btn_sm(ui, "Find next", !hits.is_empty()).clicked() {
                    ed.hit = (ed.hit + 1) % hits.len().max(1);
                }
                ui.label(RichText::new(label).small().color(T.dim));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let r = ui_kit::btn_sm(ui, "Save as…", !busy);
                    if ui_kit::tip(r, if busy { LOAD_BUSY } else { "Save to a new file" }).clicked()
                        && let Some(p) = rfd::FileDialog::new().set_file_name("program.nc").save_file()
                    {
                        save = Some(Some(p.to_string_lossy().to_string()));
                    }
                    let r = ui_kit::btn_sm(ui, "Save", !busy);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        xsender_gcode::split_lines(text)
    }

    #[test]
    fn run_from_summary_reads_compact_gcode_and_lists_the_moves() {
        // No spaces between words: the old space split saw no spindle
        // here (UX-M5, L-6).
        let p = lines("G21G90G54\nT2M6\nM3S12000\nM8\nG0X10Y20Z5\nG1Z-1F600\nG1X30\nG1X40\n");
        let s = run_from_summary(&p, 8, Some(5.0), 10.0, 3.0, false);
        assert!(s.starts_with("Before line 8 the program set: units mm (G21) · work offset G54 · spindle on, clockwise at 12000 rpm · tool T2."), "{s}");
        assert!(
            s.contains("lift to Z10, go to X30 Y20, start the spindle clockwise at 12000 rpm, turn on flood coolant, wait 3 s, feed down to Z-1 at 600 mm/min"),
            "{s}"
        );
        assert!(s.contains("the job goes on from line 8"), "{s}");
    }

    #[test]
    fn run_from_summary_with_the_spindle_off() {
        let p = lines("G21G90\nG0X1Y1\nG1Z-0.1F10\nG1X2\n");
        let s = run_from_summary(&p, 4, None, 0.0, 3.0, false);
        assert!(s.contains("spindle off"), "{s}");
        assert!(!s.contains("start the spindle") && !s.contains("wait"), "no spindle, no wait: {s}");
        assert!(s.contains("go to X1 Y1"), "{s}");
    }

    #[test]
    fn run_from_summary_names_the_start_code_first() {
        // The daemon sends the start code before the moves (UX N-L7).
        let p = lines("G21G90\nG0X1Y1\nG1Z-1F100\nG1X2\n");
        let s = run_from_summary(&p, 4, Some(5.0), 5.0, 3.0, true);
        assert!(s.contains("the machine will run your start code, lift to Z5, go to X1 Y1"), "{s}");
        let s = run_from_summary(&p, 4, Some(5.0), 5.0, 3.0, false);
        assert!(!s.contains("start code"), "{s}");
    }
}
