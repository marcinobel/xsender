//! The xsender window: a full-window toolpath view with floating cards.

use crate::backend::{Backend, Shared};
use crate::theme::{self, card_frame, section, state_color, T};
use crate::viewport::{Scene, View, Viewport};
use egui::{vec2, Align, Align2, Color32, Id, Layout, Order, Pos2, Rect, RichText, Stroke};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use xsender_core::state::{ConnState, JobState, MachineState};
use xsender_gcode::{analyze, AnalyzeOptions, Segment};

#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    Control,
    Probe,
    Macros,
    Tools,
    Settings,
    Info,
}

impl Tab {
    pub fn from_name(s: &str) -> Option<Tab> {
        Some(match s {
            "control" => Tab::Control,
            "probe" => Tab::Probe,
            "macros" => Tab::Macros,
            "tools" => Tab::Tools,
            "settings" => Tab::Settings,
            "info" => Tab::Info,
            _ => return None,
        })
    }
    fn label(self) -> &'static str {
        match self {
            Tab::Control => "Control",
            Tab::Probe => "Probe",
            Tab::Macros => "Macros",
            Tab::Tools => "Tools",
            Tab::Settings => "Settings",
            Tab::Info => "Info",
        }
    }
}

struct Program {
    revision: u64,
    lines: Vec<String>,
    segments: Vec<Segment>,
}

pub struct Screenshot {
    pub path: std::path::PathBuf,
    pub after: f32,
    pub requested: bool,
    pub done: Arc<Mutex<Option<Result<(), String>>>>,
}

pub struct App {
    pub be: Backend,
    started: Instant,
    view: Viewport,
    tab: Tab,
    program: Arc<Mutex<Option<Program>>>,
    loading_rev: Option<u64>,
    // Connection form.
    tcp: String,
    port: String,
    baud: u32,
    use_tcp: bool,
    ports_asked: bool,
    // Jog.
    step: f64,
    jog_feed: f64,
    z_step: f64,
    // Job.
    start_line: usize,
    follow_line: bool,
    // Spindle.
    rpm: f64,
    // Console.
    console_input: String,
    console_open: bool,
    // Probe.
    probe_kind: String,
    probe_corner: String,
    probe_bit: f64,
    // Macros.
    macro_name: String,
    macro_code: String,
    // Surfacing.
    surf: Value,
    // Settings.
    settings_filter: String,
    settings_edit: std::collections::HashMap<u64, String>,
    screenshot: Option<Screenshot>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, tab: Tab, screenshot: Option<Screenshot>) -> App {
        Self::with_backend(&cc.egui_ctx, Backend::start(cc.egui_ctx.clone()), tab, screenshot)
    }

    pub fn with_backend(ctx: &egui::Context, be: Backend, tab: Tab, screenshot: Option<Screenshot>) -> App {
        theme::apply(ctx);
        App {
            be,
            started: Instant::now(),
            view: Viewport::default(),
            tab,
            program: Arc::new(Mutex::new(None)),
            loading_rev: None,
            tcp: "192.168.5.1:23".into(),
            port: String::new(),
            baud: 115200,
            use_tcp: true,
            ports_asked: false,
            step: 1.0,
            jog_feed: 1000.0,
            z_step: 1.0,
            start_line: 1,
            follow_line: true,
            rpm: 12000.0,
            console_input: String::new(),
            console_open: true,
            probe_kind: "z".into(),
            probe_corner: "front_left".into(),
            probe_bit: 6.35,
            macro_name: String::new(),
            macro_code: String::new(),
            surf: json!({ "width": 200.0, "length": 150.0, "depth": 1.0, "stepdown": 1.0, "bit_diameter": 25.4, "stepover": 0.4, "feed": 2000.0, "rpm": 18000.0, "pattern": "zigzag", "safe_z": 5.0 }),
            settings_filter: String::new(),
            settings_edit: Default::default(),
            screenshot,
        }
    }

    fn snapshot(&self) -> (Option<Value>, Option<MachineState>) {
        let s = self.be.shared.lock().unwrap();
        let v = s.status.clone();
        let m = v.as_ref().and_then(|v| serde_json::from_value::<MachineState>(v["machine"].clone()).ok());
        (v, m)
    }

    /// Fetches and analyses the program when the daemon's file changes.
    fn sync_program(&mut self, status: &Option<Value>) {
        let rev = status.as_ref().and_then(|s| s["file"]["revision"].as_u64());
        let have = self.program.lock().unwrap().as_ref().map(|p| p.revision);
        match rev {
            None => {
                if have.is_some() {
                    *self.program.lock().unwrap() = None;
                }
            }
            Some(r) if have != Some(r) && self.loading_rev != Some(r) => {
                self.loading_rev = Some(r);
                let slot = self.program.clone();
                let ctx_shared = self.be.shared.clone();
                let be = self.be.clone();
                self.be.call_then(
                    "file_text",
                    json!({}),
                    None,
                    Some(move |_s: &mut Shared, v: &Value| {
                        let text = v["text"].as_str().unwrap_or("").to_string();
                        let revision = v["revision"].as_u64().unwrap_or(r);
                        be.spawn_blocking(move || {
                            let a = analyze(&text, &AnalyzeOptions { keep_segments: true, ..Default::default() });
                            let lines = text.split('\n').map(|s| s.to_string()).collect();
                            *slot.lock().unwrap() = Some(Program { revision, lines, segments: a.segments });
                            let _ = ctx_shared;
                        });
                    }),
                );
            }
            _ => {}
        }
    }
}

fn btn(ui: &mut egui::Ui, text: &str, enabled: bool) -> bool {
    ui.add_enabled(enabled, egui::Button::new(text).min_size(vec2(0.0, 26.0))).clicked()
}

fn big_btn(ui: &mut egui::Ui, text: &str, fill: Color32, enabled: bool) -> bool {
    let b = egui::Button::new(RichText::new(text).strong().color(if enabled { Color32::WHITE } else { T.dim }))
        .fill(if enabled { fill } else { T.header })
        .min_size(vec2(74.0, 30.0));
    ui.add_enabled(enabled, b).clicked()
}

fn fmt_time(s: f64) -> String {
    let s = s.max(0.0) as u64;
    format!("{:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
}

fn chip(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.18))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.7)))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(color).strong().size(12.0));
        });
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let (status, machine) = self.snapshot();
        self.sync_program(&status);
        let full = ui.max_rect();

        // ---- Viewport (background) ----
        {
            let prog = self.program.lock().unwrap();
            let travel = machine.as_ref().and_then(|m| {
                let b = xsender_core::safety::machine_limits(m)?;
                let w = m.status.wco;
                Some(([b.min[0] - w[0], b.min[1] - w[1], b.min[2] - w[2]], [b.max[0] - w[0], b.max[1] - w[1], b.max[2] - w[2]]))
            });
            let scene = Scene {
                segments: prog.as_ref().map(|p| p.segments.as_slice()).unwrap_or(&[]),
                revision: prog.as_ref().map(|p| p.revision).unwrap_or(0),
                done_line: machine.as_ref().filter(|m| m.job.state != JobState::Loaded && m.job.state != JobState::None).map(|m| m.job.current_line).unwrap_or(0),
                tool: machine.as_ref().filter(|m| m.connection.state == ConnState::Connected).map(|m| m.status.wpos),
                travel,
            };
            let vp = Rect::from_min_max(full.min + vec2(0.0, 46.0), full.max - vec2(0.0, 26.0));
            self.view.show(ui, vp, &scene);
        }

        self.top_bar(&ctx, full, &machine);
        self.status_bar(&ctx, full, &status, &machine);
        self.program_card(&ctx, full, &status, &machine);
        self.machine_card(&ctx, full, &machine);
        self.console_card(&ctx, full);
        self.view_buttons(&ctx, full);
        self.approvals(&ctx, full, &status);
        self.toasts(&ctx, full);
        self.daemon_banner(&ctx, full);
        self.screenshot(&ctx, &status);
    }
}

impl App {
    fn top_bar(&mut self, ctx: &egui::Context, full: Rect, m: &Option<MachineState>) {
        egui::Area::new(Id::unique("top_bar")).fixed_pos(full.min).order(Order::Middle).show(ctx, |ui| {
            egui::Frame::new().fill(T.bar).inner_margin(egui::Margin::symmetric(12, 7)).show(ui, |ui| {
                ui.set_width(full.width() - 24.0);
                ui.set_height(32.0);
                ui.horizontal_centered(|ui| {
                    // Wordmark: our own, plain.
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 4, T.accent);
                    ui.painter().line_segment([r.left_top() + vec2(4.0, 4.0), r.right_bottom() - vec2(4.0, 4.0)], Stroke::new(2.0, T.bar));
                    ui.painter().line_segment([r.right_top() + vec2(-4.0, 4.0), r.left_bottom() + vec2(4.0, -4.0)], Stroke::new(2.0, T.bar));
                    ui.label(RichText::new("xsender").heading().size(15.0));
                    ui.add_space(14.0);
                    ui.separator();

                    let connected = m.as_ref().is_some_and(|m| m.connection.state == ConnState::Connected);
                    if connected {
                        let m = m.as_ref().unwrap();
                        let target = m.connection.target.as_ref().map(|t| t.to_string()).unwrap_or_default();
                        ui.label(RichText::new(target).color(T.dim));
                        let fw = format!("{} {}", m.connection.firmware.map(|f| format!("{f:?}")).unwrap_or_default(), m.connection.version.clone().unwrap_or_default());
                        ui.label(RichText::new(fw).small().color(T.dim));
                        if btn(ui, "Disconnect", true) {
                            self.be.call("disconnect", json!({}));
                        }
                    } else {
                        ui.selectable_value(&mut self.use_tcp, true, "Network");
                        ui.selectable_value(&mut self.use_tcp, false, "USB");
                        if self.use_tcp {
                            ui.add(egui::TextEdit::singleline(&mut self.tcp).desired_width(150.0).hint_text("host:port"));
                        } else {
                            let ports = self.be.shared.lock().unwrap().slots.get("ports").and_then(|v| v.as_array().cloned());
                            if ports.is_none() && !self.be.busy("ports_list") && !self.ports_asked {
                                self.ports_asked = true;
                                self.be.fetch("ports", "ports_list", json!({}));
                            }
                            let ports = ports.unwrap_or_default();
                            let (cnc, other): (Vec<&Value>, Vec<&Value>) = ports.iter().partition(|p| p["recognized"].as_bool().unwrap_or(false));
                            egui::ComboBox::from_label("Port").selected_text(if self.port.is_empty() { "Choose port" } else { &self.port }).width(190.0).show_ui(ui, |ui| {
                                if ports.is_empty() {
                                    ui.label(RichText::new("No ports found").color(T.dim));
                                }
                                for p in &cnc {
                                    let name = p["port"].as_str().unwrap_or("").to_string();
                                    ui.selectable_value(&mut self.port, name.clone(), name).on_hover_text(p["description"].as_str().unwrap_or(""));
                                }
                                if !other.is_empty() {
                                    ui.separator();
                                    ui.label(RichText::new("Other ports").small().color(T.dim));
                                    for p in &other {
                                        let name = p["port"].as_str().unwrap_or("").to_string();
                                        ui.selectable_value(&mut self.port, name.clone(), RichText::new(&name).color(T.dim)).on_hover_text(p["description"].as_str().unwrap_or(""));
                                    }
                                }
                            });
                            if ui.small_button("Refresh").on_hover_text("Look for ports again").clicked() {
                                self.be.fetch("ports", "ports_list", json!({}));
                            }
                            egui::ComboBox::from_label("Baud").selected_text(self.baud.to_string()).width(80.0).show_ui(ui, |ui| {
                                for b in [9600, 57600, 115200, 230400, 250000] {
                                    ui.selectable_value(&mut self.baud, b, b.to_string());
                                }
                            });
                        }
                        let busy = self.be.busy("connect");
                        if big_btn(ui, if busy { "Connecting…" } else { "Connect" }, T.accent, !busy) {
                            let args = if self.use_tcp { json!({ "tcp": self.tcp }) } else { json!({ "port": self.port, "baud": self.baud }) };
                            self.be.call("connect", args);
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let Some(m) = m.as_ref().filter(|_| connected) else { return };
                        let st = m.status.state.as_str();
                        let running = matches!(st, "Run" | "Jog" | "Home");
                        if big_btn(ui, "Reset", T.err, true) {
                            self.be.call("soft_reset", json!({}));
                        }
                        if st == "Hold" || st == "Door" {
                            if big_btn(ui, "Resume", T.ok, true) {
                                self.be.call("cycle_start", json!({}));
                            }
                        } else if big_btn(ui, "Hold", T.warn, running) {
                            self.be.call("feed_hold", json!({}));
                        }
                        if st == "Alarm" && big_btn(ui, "Unlock", T.warn, true) {
                            self.be.call("unlock", json!({}));
                        }
                        if big_btn(ui, "Home", T.header, st == "Idle" || st == "Alarm") {
                            self.be.call("home", json!({}));
                        }
                        ui.add_space(8.0);
                        let label = match &m.alarm {
                            Some(a) if st == "Alarm" => format!("Alarm {} · {}", a.code, a.title),
                            _ => st.to_string(),
                        };
                        chip(ui, &label, state_color(st));
                    });
                });
            });
        });
    }

    fn status_bar(&mut self, ctx: &egui::Context, full: Rect, status: &Option<Value>, m: &Option<MachineState>) {
        egui::Area::new(Id::unique("status_bar")).fixed_pos(Pos2::new(full.min.x, full.max.y - 26.0)).order(Order::Middle).show(ctx, |ui| {
            egui::Frame::new().fill(T.bar).inner_margin(egui::Margin::symmetric(12, 4)).show(ui, |ui| {
                ui.set_width(full.width() - 24.0);
                ui.set_height(18.0);
                ui.horizontal_centered(|ui| {
                    let Some(m) = m.as_ref() else {
                        ui.label(RichText::new("Starting…").small().color(T.dim));
                        return;
                    };
                    let st = if m.connection.state == ConnState::Connected { m.status.state.as_str() } else { "Disconnected" };
                    let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), 4.0, state_color(st));
                    ui.label(RichText::new(st).small());
                    ui.separator();
                    let p = m.status.mpos;
                    ui.label(RichText::new(format!("MPos {:.3} {:.3} {:.3}", p[0], p[1], p[2])).monospace().small().color(T.dim));
                    ui.separator();
                    ui.label(RichText::new(format!("F {:.0}  S {:.0}", m.status.feed, m.status.spindle_rpm)).monospace().small().color(T.dim));
                    if let Some(modal) = &m.modal {
                        ui.separator();
                        ui.label(RichText::new(modal).monospace().small().color(T.dim));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let pol = status.as_ref().map(|s| s["policy"]["agent_confirm_motion"].as_bool().unwrap_or(true)).unwrap_or(true);
                        let (txt, c) = if pol { ("Agents: ask before moving", T.ok) } else { ("Agents: move without asking", T.warn) };
                        ui.label(RichText::new(txt).small().color(c));
                        if let Some((free, size)) = m.status.buffer {
                            ui.separator();
                            ui.label(RichText::new(format!("Planner {free} free · RX {size}")).small().color(T.dim));
                        }
                    });
                });
            });
        });
    }

    fn program_card(&mut self, ctx: &egui::Context, full: Rect, status: &Option<Value>, m: &Option<MachineState>) {
        let top = full.min + vec2(10.0, 56.0);
        let h = full.height() - 56.0 - 36.0;
        egui::Area::new(Id::unique("program_card")).fixed_pos(top).order(Order::Middle).show(ctx, |ui| {
            card_frame().show(ui, |ui| {
                ui.set_width(292.0);
                ui.set_height(h - 20.0);
                ui.horizontal(|ui| {
                    ui.heading("Program");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if btn(ui, "Open…", true) {
                            if let Some(p) = rfd::FileDialog::new().add_filter("G-code", &["nc", "gcode", "ngc", "tap", "txt", "cnc", "gc"]).pick_file() {
                                self.be.call("file_load", json!({ "path": p.to_string_lossy() }));
                            }
                        }
                        let has = status.as_ref().is_some_and(|s| !s["file"].is_null());
                        if has && ui.small_button("Close").on_hover_text("Close the program").clicked() {
                            self.be.call("file_unload", json!({}));
                        }
                    });
                });
                let file = status.as_ref().map(|s| s["file"].clone()).unwrap_or(Value::Null);
                if file.is_null() {
                    ui.add_space(20.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("No program loaded").color(T.dim));
                        ui.label(RichText::new("Open a G-code file, or ask an agent to load one.").small().color(T.dim));
                    });
                    return;
                }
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
                    if let Some(sr) = info["spindle_range"].as_array() {
                        kv(ui, "Spindle", format!("{:.0}–{:.0} rpm", sr[0].as_f64().unwrap_or(0.0), sr[1].as_f64().unwrap_or(0.0)));
                    }
                });
                let warn_n = info["invalid_lines"].as_array().map(|a| a.len()).unwrap_or(0) + info["unsupported"].as_array().map(|a| a.len()).unwrap_or(0);
                if warn_n > 0 {
                    ui.label(RichText::new(format!("{warn_n} lines need a look (see Info)")).small().color(T.warn));
                }

                ui.separator();
                let Some(m) = m.as_ref() else { return };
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
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Start at line").small().color(T.dim));
                    ui.add(egui::DragValue::new(&mut self.start_line).range(1..=info["total_lines"].as_u64().unwrap_or(1) as usize));
                    if btn(ui, "Check", connected && !active) {
                        self.be.fetch("dry_run", "job_dry_run", json!({}));
                    }
                    if btn(ui, "Outline", connected && !active) {
                        self.be.call("job_outline", json!({}));
                    }
                });
                if let Some(d) = self.be.shared.lock().unwrap().slots.get("dry_run").cloned() {
                    let ok = d["ok"].as_bool().unwrap_or(false);
                    let n = d["blocking"].as_array().map(|a| a.len()).unwrap_or(0);
                    let w = d["warnings"].as_array().map(|a| a.len()).unwrap_or(0);
                    let c = if ok { T.ok } else { T.err };
                    ui.label(RichText::new(if ok { format!("Fits the machine · {w} warnings") } else { format!("{n} problems block the run") }).small().color(c));
                    for i in d["blocking"].as_array().into_iter().flatten().chain(d["warnings"].as_array().into_iter().flatten()).take(4) {
                        ui.label(RichText::new(format!("· {}", i["message"].as_str().unwrap_or(""))).small().color(T.dim));
                    }
                }
                if js != JobState::None && js != JobState::Loaded {
                    let total = m.job.total_lines.max(1);
                    let f = m.job.current_line as f32 / total as f32;
                    ui.add(egui::ProgressBar::new(f).desired_height(8.0).fill(T.accent));
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{:?} · line {}/{}", js, m.job.current_line, total)).small());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let rem = m.job.remaining_seconds.map(fmt_time).unwrap_or_else(|| "–".into());
                            ui.label(RichText::new(format!("{} · left {}", fmt_time(m.job.elapsed_seconds), rem)).monospace().small().color(T.dim));
                        });
                    });
                    if let Some(r) = m.job.pause_reason.as_ref().filter(|_| js == JobState::Paused) {
                        ui.label(RichText::new(format!("Paused: {r:?}")).small().color(T.warn));
                    }
                }

                ui.separator();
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
            });
        });
    }

    fn machine_card(&mut self, ctx: &egui::Context, full: Rect, m: &Option<MachineState>) {
        let w = 330.0;
        let top = Pos2::new(full.max.x - w - 10.0 - 20.0, full.min.y + 56.0);
        let h = full.height() - 56.0 - 36.0;
        egui::Area::new(Id::unique("machine_card")).fixed_pos(top).order(Order::Middle).show(ctx, |ui| {
            card_frame().show(ui, |ui| {
                ui.set_width(w);
                ui.set_height(h - 20.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for t in [Tab::Control, Tab::Probe, Tab::Macros, Tab::Tools, Tab::Settings, Tab::Info] {
                        let sel = self.tab == t;
                        let b = egui::Button::new(RichText::new(t.label()).size(12.0).color(if sel { T.text } else { T.dim }))
                            .fill(if sel { T.accent_soft } else { Color32::TRANSPARENT })
                            .stroke(if sel { Stroke::new(1.0, T.accent) } else { Stroke::NONE });
                        if ui.add(b).clicked() {
                            self.tab = t;
                        }
                    }
                });
                ui.separator();
                let Some(m) = m.as_ref() else { return };
                egui::ScrollArea::vertical().id_salt("machine_scroll").auto_shrink([false, false]).show(ui, |ui| match self.tab {
                    Tab::Control => self.tab_control(ui, m),
                    Tab::Probe => self.tab_probe(ui, m),
                    Tab::Macros => self.tab_macros(ui, m),
                    Tab::Tools => self.tab_tools(ui, m),
                    Tab::Settings => self.tab_settings(ui, m),
                    Tab::Info => self.tab_info(ui, m),
                });
            });
        });
    }

    fn tab_control(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let connected = m.connection.state == ConnState::Connected;
        let idle = connected && m.status.state == "Idle";
        // DRO.
        let wcs = m.modal.as_deref().and_then(|s| s.split_whitespace().find(|w| w.starts_with("G5") && w.len() >= 3)).unwrap_or("G54").to_string();
        ui.horizontal(|ui| {
            section(ui, "Position");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                egui::ComboBox::from_label("Work offset").selected_text(&wcs).width(70.0).show_ui(ui, |ui| {
                    for (i, n) in ["G54", "G55", "G56", "G57", "G58", "G59"].iter().enumerate() {
                        if ui.selectable_label(wcs == *n, *n).clicked() {
                            self.be.call("wcs_select", json!({ "wcs": 54 + i }));
                        }
                    }
                });
            });
        });
        egui::Frame::new().fill(T.field).corner_radius(6).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
            for (i, ax) in ["X", "Y", "Z"].iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(*ax).size(16.0).strong().color(T.axis[i]));
                    ui.add_sized(vec2(118.0, 26.0), egui::Label::new(RichText::new(format!("{:>9.3}", m.status.wpos[i])).monospace().size(21.0)));
                    ui.vertical(|ui| {
                        ui.label(RichText::new(format!("{:.3}", m.status.mpos[i])).monospace().size(10.5).color(T.dim));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add_enabled(idle, egui::Button::new("→0").small()).on_hover_text(format!("Go to work {ax}0")).clicked() {
                            self.be.call("goto_zero", json!({ "axes": ax }));
                        }
                        if ui.add_enabled(connected, egui::Button::new(format!("Zero {ax}")).small()).clicked() {
                            self.be.call("zero", json!({ "axes": ax }));
                        }
                    });
                });
            }
        });
        ui.horizontal(|ui| {
            if btn(ui, "Zero all", connected) {
                self.be.call("zero", json!({}));
            }
            if btn(ui, "Go to XY zero", idle) {
                self.be.call("goto_zero", json!({ "axes": "XY" }));
            }
            if btn(ui, "Park", idle) {
                self.be.call("park", json!({}));
            }
        });

        // Jog.
        section(ui, "Jog");
        ui.horizontal(|ui| {
            for s in [0.1, 1.0, 10.0, 100.0] {
                if ui.selectable_label(self.step == s, format!("{s}")).clicked() {
                    self.step = s;
                    self.z_step = s.min(10.0);
                }
            }
            ui.label(RichText::new("mm").small().color(T.dim));
            ui.add(egui::DragValue::new(&mut self.jog_feed).range(10.0..=10000.0).speed(10).suffix(" mm/min"));
        });
        let can_jog = connected && matches!(m.status.state.as_str(), "Idle" | "Jog");
        let jog = |be: &Backend, x: f64, y: f64, z: f64, feed: f64| {
            let mut a = json!({ "feed": feed });
            if x != 0.0 {
                a["x"] = json!(x);
            }
            if y != 0.0 {
                a["y"] = json!(y);
            }
            if z != 0.0 {
                a["z"] = json!(z);
            }
            be.call("jog", a);
        };
        ui.horizontal(|ui| {
            let sz = vec2(44.0, 36.0);
            egui::Grid::new("jogpad").spacing(vec2(4.0, 4.0)).show(ui, |ui| {
                let s = self.step;
                let cells: [[(&str, f64, f64); 3]; 3] = [
                    [("↖", -s, s), ("Y+", 0.0, s), ("↗", s, s)],
                    [("X−", -s, 0.0), ("·", 0.0, 0.0), ("X+", s, 0.0)],
                    [("↙", -s, -s), ("Y−", 0.0, -s), ("↘", s, -s)],
                ];
                for row in cells {
                    for (label, x, y) in row {
                        if label == "·" {
                            if ui.add_enabled(can_jog, egui::Button::new(RichText::new("Stop").size(11.0)).min_size(sz)).on_hover_text("Stop jogging").clicked() {
                                self.be.call("jog_stop", json!({}));
                            }
                        } else if ui.add_enabled(can_jog, egui::Button::new(RichText::new(label).strong()).min_size(sz)).clicked() {
                            jog(&self.be, x, y, 0.0, self.jog_feed);
                        }
                    }
                    ui.end_row();
                }
            });
            ui.add_space(10.0);
            ui.vertical(|ui| {
                let zs = self.z_step;
                if ui.add_enabled(can_jog, egui::Button::new(RichText::new("Z+").strong().color(T.axis[2])).min_size(vec2(52.0, 56.0))).clicked() {
                    jog(&self.be, 0.0, 0.0, zs, self.jog_feed);
                }
                if ui.add_enabled(can_jog, egui::Button::new(RichText::new("Z−").strong().color(T.axis[2])).min_size(vec2(52.0, 56.0))).clicked() {
                    jog(&self.be, 0.0, 0.0, -zs, self.jog_feed);
                }
            });
        });

        // Overrides.
        section(ui, "Overrides");
        for (label, target, value) in [("Feed", "feed", m.status.overrides.feed), ("Spindle", "spindle", m.status.overrides.spindle)] {
            ui.horizontal(|ui| {
                ui.add_sized(vec2(52.0, 20.0), egui::Label::new(RichText::new(label).small().color(T.dim)));
                ui.add_sized(vec2(44.0, 20.0), egui::Label::new(RichText::new(format!("{value}%")).monospace()));
                for (t, a) in [("-10", "minus10"), ("-1", "minus1"), ("100", "reset"), ("+1", "plus1"), ("+10", "plus10")] {
                    if ui.add_enabled(connected, egui::Button::new(RichText::new(t).size(11.0)).min_size(vec2(32.0, 20.0))).clicked() {
                        self.be.call("override", json!({ "target": target, "action": a }));
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            ui.add_sized(vec2(52.0, 20.0), egui::Label::new(RichText::new("Rapid").small().color(T.dim)));
            ui.add_sized(vec2(44.0, 20.0), egui::Label::new(RichText::new(format!("{}%", m.status.overrides.rapid)).monospace()));
            for v in ["25", "50", "100"] {
                if ui.add_enabled(connected, egui::Button::new(RichText::new(v).size(11.0)).min_size(vec2(40.0, 20.0))).clicked() {
                    self.be.call("override", json!({ "target": "rapid", "action": v }));
                }
            }
        });

        // Spindle and coolant.
        section(ui, "Spindle and coolant");
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut self.rpm).range(0.0..=60000.0).speed(100).suffix(" rpm"));
            let a = &m.status.accessories;
            if ui.add_enabled(idle || connected, egui::Button::new("CW").selected(a.spindle_cw)).clicked() {
                self.be.call("spindle", json!({ "state": "cw", "rpm": self.rpm }));
            }
            if ui.add_enabled(connected, egui::Button::new("CCW").selected(a.spindle_ccw)).clicked() {
                self.be.call("spindle", json!({ "state": "ccw", "rpm": self.rpm }));
            }
            if ui.add_enabled(connected, egui::Button::new("Off")).clicked() {
                self.be.call("spindle", json!({ "state": "off" }));
            }
        });
        ui.horizontal(|ui| {
            let a = &m.status.accessories;
            if ui.add_enabled(connected, egui::Button::new("Flood").selected(a.flood)).clicked() {
                self.be.call("coolant", json!({ "flood": !a.flood }));
            }
            if ui.add_enabled(connected, egui::Button::new("Mist").selected(a.mist)).clicked() {
                self.be.call("coolant", json!({ "mist": !a.mist }));
            }
        });
    }

    fn tab_probe(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let idle = m.connection.state == ConnState::Connected && m.status.state == "Idle";
        section(ui, "Touch plate probing");
        ui.label(RichText::new("Place the plate, attach the clip, then test the circuit before you probe.").small().color(T.dim));
        ui.horizontal(|ui| {
            for k in ["z", "xyz", "xy", "x", "y"] {
                ui.selectable_value(&mut self.probe_kind, k.to_string(), k.to_uppercase());
            }
        });
        if self.probe_kind != "z" {
            egui::ComboBox::from_label("Plate corner").selected_text(self.probe_corner.replace('_', " ")).show_ui(ui, |ui| {
                for c in ["front_left", "front_right", "back_left", "back_right"] {
                    ui.selectable_value(&mut self.probe_corner, c.to_string(), c.replace('_', " "));
                }
            });
            ui.horizontal(|ui| {
                ui.label("Bit diameter");
                ui.add(egui::DragValue::new(&mut self.probe_bit).range(0.1..=50.0).speed(0.05).suffix(" mm"));
            });
        }
        ui.horizontal(|ui| {
            if btn(ui, "Test circuit", idle) {
                self.be.fetch("probe_test", "probe_test", json!({}));
            }
            if big_btn(ui, "Probe", T.accent, idle) {
                let mut a = json!({ "kind": self.probe_kind });
                if self.probe_kind != "z" {
                    a["corner"] = json!(self.probe_corner);
                    a["bit_diameter"] = json!(self.probe_bit);
                }
                self.be.call_toast("probe", a, "Probing done; work zero set");
            }
        });
        if let Some(t) = self.be.shared.lock().unwrap().slots.get("probe_test") {
            ui.label(RichText::new(t.to_string()).small().monospace().color(T.dim));
        }
        if let Some(p) = &m.probe {
            ui.label(RichText::new(format!("Last touch: {:.3} {:.3} {:.3} ({})", p.mpos[0], p.mpos[1], p.mpos[2], if p.ok { "contact" } else { "no contact" })).small());
        }
        let pins = &m.status.pins;
        ui.label(RichText::new(format!("Input pins: {}", if pins.is_empty() { "none active" } else { pins })).small().color(T.dim));
    }

    fn tab_macros(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let idle = m.connection.state == ConnState::Connected && m.status.state == "Idle";
        if !self.be.shared.lock().unwrap().slots.contains_key("macros") && !self.be.busy("macro_list") && self.be.connected() {
            self.be.fetch("macros", "macro_list", json!({}));
        }
        section(ui, "Macros");
        let list = self.be.shared.lock().unwrap().slots.get("macros").cloned().unwrap_or(json!([]));
        for mac in list.as_array().into_iter().flatten() {
            let name = mac["name"].as_str().unwrap_or("").to_string();
            ui.horizontal(|ui| {
                if ui.add_enabled(idle, egui::Button::new("Run").small()).on_hover_text("Run this macro").clicked() {
                    self.be.call("macro_run", json!({ "name": name }));
                }
                ui.label(RichText::new(&name).strong()).on_hover_text(mac["gcode"].as_str().unwrap_or(""));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("Delete").clicked() {
                        let be = self.be.clone();
                        self.be.call_then("macro_delete", json!({ "name": name }), None, Some(move |s: &mut Shared, _: &Value| {
                            s.slots.remove("macros");
                            let _ = be;
                        }));
                    }
                    if ui.small_button("Edit").clicked() {
                        self.macro_name = name.clone();
                        self.macro_code = mac["gcode"].as_str().unwrap_or("").to_string();
                    }
                });
            });
        }
        if list.as_array().is_none_or(|a| a.is_empty()) {
            ui.label(RichText::new("No macros yet.").small().color(T.dim));
        }
        ui.separator();
        section(ui, "New or edit");
        ui.add(egui::TextEdit::singleline(&mut self.macro_name).hint_text("Name"));
        ui.add(egui::TextEdit::multiline(&mut self.macro_code).code_editor().desired_rows(5).hint_text("G-code, e.g. G0 Z10"));
        if btn(ui, "Save macro", !self.macro_name.is_empty() && !self.macro_code.is_empty()) {
            self.be.call_then("macro_save", json!({ "name": self.macro_name, "gcode": self.macro_code }), None, Some(|s: &mut Shared, _: &Value| {
                s.slots.remove("macros");
            }));
        }
    }

    fn tab_tools(&mut self, ui: &mut egui::Ui, _m: &MachineState) {
        section(ui, "Surfacing");
        ui.label(RichText::new("Flattens the stock from work zero. Generates a program you can check, then run.").small().color(T.dim));
        egui::Grid::new("surf").num_columns(2).spacing(vec2(10.0, 4.0)).show(ui, |ui| {
            for (k, label, unit, speed) in [
                ("width", "Width (X)", "mm", 1.0),
                ("length", "Length (Y)", "mm", 1.0),
                ("depth", "Depth", "mm", 0.05),
                ("stepdown", "Step down", "mm", 0.05),
                ("bit_diameter", "Bit diameter", "mm", 0.1),
                ("stepover", "Step over", "× bit", 0.01),
                ("feed", "Feed", "mm/min", 10.0),
                ("rpm", "Spindle", "rpm", 100.0),
                ("safe_z", "Safe height", "mm", 0.5),
            ] {
                ui.label(RichText::new(label).small());
                let mut v = self.surf[k].as_f64().unwrap_or(0.0);
                if ui.add(egui::DragValue::new(&mut v).speed(speed).suffix(format!(" {unit}"))).changed() {
                    self.surf[k] = json!(v);
                }
                ui.end_row();
            }
            ui.label(RichText::new("Pattern").small());
            ui.horizontal(|ui| {
                for p in ["zigzag", "spiral"] {
                    if ui.selectable_label(self.surf["pattern"] == json!(p), p).clicked() {
                        self.surf["pattern"] = json!(p);
                    }
                }
            });
            ui.end_row();
        });
        if big_btn(ui, "Generate and load", T.accent, true) {
            let mut a = self.surf.clone();
            a["load"] = json!(true);
            self.be.call_toast("surfacing_generate", a, "Surfacing program loaded");
        }
        ui.separator();
        section(ui, "Outline");
        ui.label(RichText::new("Traces the program's outline at safe height so you can check it fits the stock.").small().color(T.dim));
        ui.horizontal(|ui| {
            if btn(ui, "Square", true) {
                self.be.call("job_outline", json!({ "style": "square" }));
            }
            if btn(ui, "Detailed", true) {
                self.be.call("job_outline", json!({ "style": "detailed" }));
            }
        });
    }

    fn tab_settings(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let connected = m.connection.state == ConnState::Connected;
        section(ui, "Agents on this machine");
        let pol = self.be.shared.lock().unwrap().status.as_ref().map(|s| (s["policy"].clone(), s["machine"]["connection"]["target"].clone()));
        if let Some((pol, _)) = pol.filter(|_| connected) {
            let mut ask = pol["agent_confirm_motion"].as_bool().unwrap_or(true);
            let mut home = pol["require_homing"].as_bool().unwrap_or(false);
            let mut bounds = pol["block_out_of_bounds"].as_bool().unwrap_or(true);
            let mut changed = ui.checkbox(&mut ask, "Ask me before an agent moves the machine").changed();
            changed |= ui.checkbox(&mut home, "Require homing before a run").changed();
            changed |= ui.checkbox(&mut bounds, "Block runs that leave the machine travel").changed();
            if changed {
                let mut p = pol.clone();
                p["agent_confirm_motion"] = json!(ask);
                p["require_homing"] = json!(home);
                p["block_out_of_bounds"] = json!(bounds);
                self.be.call("policy_set", json!({ "policy": p }));
            }
        } else {
            ui.label(RichText::new("Connect to set rules for this machine.").small().color(T.dim));
        }
        ui.separator();
        ui.horizontal(|ui| {
            section(ui, "Firmware settings");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if btn(ui, "Reload", connected) {
                    self.be.fetch("settings", "settings_list", json!({}));
                }
            });
        });
        if !connected {
            return;
        }
        if !self.be.shared.lock().unwrap().slots.contains_key("settings") && !self.be.busy("settings_list") {
            self.be.fetch("settings", "settings_list", json!({}));
        }
        ui.add(egui::TextEdit::singleline(&mut self.settings_filter).hint_text("Filter, e.g. travel or 130"));
        let list = self.be.shared.lock().unwrap().slots.get("settings").cloned().unwrap_or(json!([]));
        let f = self.settings_filter.to_lowercase();
        for row in list.as_array().into_iter().flatten() {
            if !f.is_empty() && !row.to_string().to_lowercase().contains(&f) {
                continue;
            }
            let key = row["key"].as_u64().unwrap_or(0);
            let cur = row["value"].as_str().unwrap_or("").to_string();
            ui.horizontal(|ui| {
                ui.add_sized(vec2(40.0, 20.0), egui::Label::new(RichText::new(format!("${key}")).monospace().small().color(T.accent)));
                let name = row["name"].as_str().unwrap_or("");
                let unit = row["unit"].as_str().unwrap_or("");
                ui.allocate_ui_with_layout(vec2(150.0, 20.0), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_width(150.0);
                    ui.add(egui::Label::new(RichText::new(name).small()).truncate()).on_hover_text(row["help"].as_str().unwrap_or(""));
                });
                let e = self.settings_edit.entry(key).or_insert_with(|| cur.clone());
                let resp = ui.add(egui::TextEdit::singleline(e).desired_width(62.0).font(egui::TextStyle::Monospace));
                ui.label(RichText::new(unit).small().color(T.dim));
                let dirty = *e != cur;
                if dirty && (ui.small_button("Save").clicked() || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))) {
                    let v = e.clone();
                    self.be.call_then("settings_set", json!({ "key": key, "value": v }), None, Some(|s: &mut Shared, _: &Value| {
                        s.slots.remove("settings");
                    }));
                }
            });
        }
    }

    fn tab_info(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        section(ui, "Controller");
        let c = &m.connection;
        egui::Grid::new("ctl_info").num_columns(2).spacing(vec2(10.0, 3.0)).show(ui, |ui| {
            let kv = |ui: &mut egui::Ui, k: &str, v: String| {
                ui.label(RichText::new(k).small().color(T.dim));
                ui.label(RichText::new(v).small().monospace());
                ui.end_row();
            };
            kv(ui, "Firmware", format!("{:?} {}", c.firmware, c.version.clone().unwrap_or_default()));
            kv(ui, "Options", c.options.clone().unwrap_or_default());
            kv(ui, "RX buffer", c.rx_buffer.map(|b| b.to_string()).unwrap_or_default());
            kv(ui, "Homed", m.status.homed.to_string());
            for (k, v) in &m.offsets {
                kv(ui, k, format!("{:.3} {:.3} {:.3}", v[0], v[1], v[2]));
            }
        });
        if let Some(a) = &m.alarm {
            section(ui, "Alarm");
            ui.label(RichText::new(format!("{} – {}", a.code, a.title)).color(T.err));
            ui.label(RichText::new(&a.help).small());
        }
        let file = self.be.shared.lock().unwrap().status.as_ref().map(|s| s["file"]["info"].clone()).unwrap_or(Value::Null);
        for (k, title) in [("invalid_lines", "Lines the controller may reject"), ("unsupported", "Unsupported commands"), ("machine_moves", "Moves in machine coordinates")] {
            if let Some(a) = file[k].as_array().filter(|a| !a.is_empty()) {
                section(ui, title);
                for n in a.iter().take(30) {
                    ui.label(RichText::new(format!("line {}: {}", n["line"], n["text"].as_str().unwrap_or(""))).small().monospace());
                }
            }
        }
    }

    fn console_card(&mut self, ctx: &egui::Context, full: Rect) {
        let left = full.min.x + 10.0 + 312.0 + 10.0;
        let right = full.max.x - 360.0 - 10.0;
        let w = (right - left).max(200.0);
        let h = if self.console_open { 190.0 } else { 34.0 };
        let pos = Pos2::new(left, full.max.y - 26.0 - 10.0 - h);
        egui::Area::new(Id::unique("console_card")).fixed_pos(pos).order(Order::Middle).show(ctx, |ui| {
            card_frame().inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                ui.set_width(w - 20.0);
                ui.set_height(h - 12.0);
                ui.horizontal(|ui| {
                    let arrow = if self.console_open { "−" } else { "+" };
                    if ui.add(egui::Button::new(RichText::new(format!("{arrow} Console")).strong()).frame(false)).clicked() {
                        self.console_open = !self.console_open;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("Clear").clicked() {
                            self.be.shared.lock().unwrap().console.clear();
                        }
                    });
                });
                if !self.console_open {
                    return;
                }
                let lines: Vec<(String, String)> = self.be.shared.lock().unwrap().console.iter().cloned().collect();
                egui::ScrollArea::vertical().id_salt("console").stick_to_bottom(true).auto_shrink([false, false]).max_height(h - 74.0).show_rows(ui, 15.0, lines.len(), |ui, range| {
                    for (dir, text) in &lines[range] {
                        let (pre, c) = match dir.as_str() {
                            "out" => ("›", T.accent),
                            _ if text.starts_with("error") || text.starts_with("ALARM") => ("‹", T.err),
                            _ => ("‹", T.dim),
                        };
                        ui.horizontal(|ui| {
                            ui.set_height(15.0);
                            ui.label(RichText::new(pre).monospace().size(11.0).color(c));
                            ui.label(RichText::new(text).monospace().size(11.0).color(if dir == "out" { T.text } else { T.dim }));
                        });
                    }
                });
                ui.horizontal(|ui| {
                    let r = ui.add(egui::TextEdit::singleline(&mut self.console_input).desired_width(w - 100.0).font(egui::TextStyle::Monospace).hint_text("G-code or $ command"));
                    let send = ui.button("Send").clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                    if send && !self.console_input.trim().is_empty() {
                        self.be.call("console_send", json!({ "line": self.console_input.trim() }));
                        self.console_input.clear();
                        r.request_focus();
                    }
                });
            });
        });
    }

    fn view_buttons(&mut self, ctx: &egui::Context, full: Rect) {
        let left = full.min.x + 10.0 + 312.0 + 10.0;
        let right = full.max.x - 360.0 - 10.0;
        let cx = (left + right) / 2.0;
        egui::Area::new(Id::unique("view_buttons")).fixed_pos(Pos2::new(cx - 150.0, full.min.y + 58.0)).order(Order::Middle).show(ctx, |ui| {
            egui::Frame::new().fill(T.panel.gamma_multiply(0.92)).stroke(Stroke::new(1.0, T.border)).corner_radius(14).inner_margin(egui::Margin::symmetric(8, 3)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (v, l) in [(View::Iso, "3D"), (View::Top, "Top"), (View::Front, "Front"), (View::Right, "Side")] {
                        if ui.add(egui::Button::new(RichText::new(l).size(12.0)).frame(false)).clicked() {
                            self.view.set_view(v);
                        }
                    }
                    ui.separator();
                    if ui.add(egui::Button::new(RichText::new("Fit").size(12.0)).frame(false)).on_hover_text("Fit the program (double-click the view)").clicked() {
                        self.view.follow_fit = true;
                        self.view.set_view(View::Iso);
                    }
                });
            });
        });
    }

    fn approvals(&mut self, ctx: &egui::Context, full: Rect, status: &Option<Value>) {
        let list = status.as_ref().and_then(|s| s["approvals"].as_array().cloned()).unwrap_or_default();
        let pending: Vec<Value> = list.into_iter().filter(|a| a["state"] == json!("pending")).collect();
        if pending.is_empty() {
            return;
        }
        egui::Area::new(Id::unique("approvals")).anchor(Align2::CENTER_TOP, vec2(0.0, 100.0)).order(Order::Foreground).show(ctx, |ui| {
            egui::Frame::new()
                .fill(T.panel)
                .stroke(Stroke::new(1.5, T.warn))
                .corner_radius(10)
                .inner_margin(egui::Margin::same(14))
                .shadow(theme::card_shadow())
                .show(ui, |ui| {
                    ui.set_width(420.0);
                    ui.label(RichText::new("An agent wants to move the machine").heading().color(T.warn));
                    for a in pending {
                        let id = a["id"].as_u64().unwrap_or(0);
                        ui.add_space(6.0);
                        ui.label(RichText::new(a["summary"].as_str().unwrap_or("")).size(13.5));
                        ui.label(RichText::new(format!("{} · request {id} · {:.0} s ago", a["op"].as_str().unwrap_or(""), a["age_s"].as_f64().unwrap_or(0.0))).small().color(T.dim));
                        ui.horizontal(|ui| {
                            if big_btn(ui, "Allow", T.ok, true) {
                                self.be.call("approve", json!({ "id": id }));
                            }
                            if big_btn(ui, "Deny", T.err, true) {
                                self.be.call("deny", json!({ "id": id }));
                            }
                        });
                    }
                });
        });
        let _ = full;
    }

    fn toasts(&mut self, ctx: &egui::Context, full: Rect) {
        let now = Instant::now();
        let toasts = {
            let mut s = self.be.shared.lock().unwrap();
            s.toasts.retain(|t| now.duration_since(t.at).as_secs_f32() < if t.error { 10.0 } else { 5.0 });
            s.toasts.clone()
        };
        if toasts.is_empty() {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
        egui::Area::new(Id::unique("toasts")).fixed_pos(Pos2::new(full.max.x - 360.0 - 10.0 - 340.0, full.min.y + 56.0)).order(Order::Foreground).show(ctx, |ui| {
            ui.set_width(330.0);
            for t in toasts.iter().rev() {
                let c = if t.error { T.err } else { T.accent };
                egui::Frame::new().fill(T.panel).stroke(Stroke::new(1.0, c)).corner_radius(8).inner_margin(egui::Margin::same(10)).shadow(theme::card_shadow()).show(ui, |ui| {
                    ui.set_width(310.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&t.text).small().color(T.text));
                        ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                            if ui.small_button("×").clicked() {
                                self.be.shared.lock().unwrap().toasts.retain(|x| x.id != t.id);
                            }
                        });
                    });
                });
                ui.add_space(6.0);
            }
        });
    }

    fn daemon_banner(&mut self, ctx: &egui::Context, _full: Rect) {
        let err = self.be.shared.lock().unwrap().daemon_error.clone();
        if let Some(e) = err {
            egui::Area::new(Id::unique("daemon")).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).order(Order::Foreground).show(ctx, |ui| {
                card_frame().show(ui, |ui| {
                    ui.label(RichText::new("Waiting for the xsender daemon").heading());
                    ui.label(RichText::new(e).small().color(T.dim));
                });
            });
        }
    }

    fn screenshot(&mut self, ctx: &egui::Context, status: &Option<Value>) {
        let Some(s) = self.screenshot.as_mut() else { return };
        if let Some(r) = s.done.lock().unwrap().take() {
            match r {
                Ok(()) => eprintln!("screenshot saved to {}", s.path.display()),
                Err(e) => eprintln!("screenshot failed: {e}"),
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        let ready = status.is_some() && self.started.elapsed().as_secs_f32() >= s.after;
        if ready && !s.requested {
            s.requested = true;
            let path = s.path.clone();
            let done = s.done.clone();
            let c2 = ctx.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                let [w, h] = img.size;
                let bytes: Vec<u8> = img.pixels.iter().flat_map(|p| p.to_array()).collect();
                let r = image::RgbaImage::from_raw(w as u32, h as u32, bytes)
                    .ok_or_else(|| "bad image".to_string())
                    .and_then(|i| i.save(&path).map_err(|e| e.to_string()));
                *done.lock().unwrap() = Some(r);
                c2.request_repaint();
            })));
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
}
