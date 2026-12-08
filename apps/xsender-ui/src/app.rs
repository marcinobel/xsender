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

mod control;
mod info;
mod job;
mod firmware;
mod calibrate;
mod display;
mod rotary;
mod machine;
mod toolchange;
mod notices;
mod stats;
mod surfacing;
mod console;
mod macros;
mod spindle;
mod keys;
mod prefs;
mod probe;
pub use info::modal_groups;

#[derive(Clone, Copy, PartialEq, Debug)]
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
    step_a: f64,
    preset: String,
    jog_hold: Option<control::JogHold>,
    // Position.
    dro_edit: Option<(usize, String)>,
    home_mode: bool,
    goto_open: bool,
    goto_vals: [String; 3],
    goto_relative: bool,
    confirm_zero: Option<String>,
    // Settings pages and shortcuts.
    settings_page: &'static str,
    info_page: &'static str,
    tc_small: bool,
    display: display::Display,
    rot: rotary::RotaryUi,
    profile_confirm: bool,
    panel_hidden: bool,
    tool_page: &'static str,
    tc_force_ask: bool,
    tc_code: std::collections::HashMap<String, String>,
    notices_open: bool,
    notices_tab: &'static str,
    confirm_clear: Option<String>,
    maint_name: String,
    maint_hours: f64,
    key_capture: Option<String>,
    key_map_open: bool,
    shortcut_cat: String,
    shortcut_filter: String,
    cfg_asked: bool,
    probe_plan_key: String,
    auto_edit: std::collections::HashMap<String, String>,
    typing: bool,
    confirm_fw_reset: bool,
    confirm_prefs_reset: bool,
    settings_changed_only: bool,
    settings_group: String,
    settings_pending: std::collections::BTreeMap<u32, String>,
    leave_to: Option<(Tab, Option<&'static str>)>,
    axis_test_step: f64,
    wizard_step: f64,
    tuning: Option<calibrate::Tuning>,
    squaring: Option<calibrate::Squaring>,
    laser_power: f64,
    laser_secs: f64,
    spindles_asked: bool,
    range_edit: std::collections::HashMap<u32, f64>,
    ovr_drag: std::collections::HashMap<&'static str, f64>,
    editor: Option<job::Editor>,
    dry_rev: Option<u64>,
    outline_style: String,
    outline_feed: f64,
    big_progress: bool,
    prev_job: JobState,
    job_summary: Option<(JobState, String, f64, usize)>,
    last_stop_line: Option<usize>,
    probe_confirm: bool,
    probe_preview_step: usize,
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
    macro_desc: String,
    macro_old: Option<String>,
    confirm_macro_delete: Option<String>,
    console_hist: Vec<String>,
    console_hist_pos: Option<usize>,
    console_popout: bool,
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

    /// Opens a page inside Tools or Settings (for screenshots): a Tools page
    /// such as "Rotary" or a Settings page such as "Machine".
    pub fn open_page(&mut self, page: &str) {
        const TOOLS: [&str; 5] = ["Surfacing", "Outline", "Calibrate", "Tool change", "Rotary"];
        const SETTINGS: [&str; 5] = ["Safety", "Machine", "xsender", "Keyboard", "Firmware"];
        if let Some(p) = TOOLS.iter().find(|p| p.eq_ignore_ascii_case(page)) {
            self.tool_page = p;
        } else if let Some(p) = SETTINGS.iter().find(|p| p.eq_ignore_ascii_case(page)) {
            self.settings_page = p;
        }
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
            step_a: 5.0,
            preset: String::new(),
            jog_hold: None,
            dro_edit: None,
            home_mode: false,
            goto_open: false,
            goto_vals: Default::default(),
            goto_relative: false,
            confirm_zero: None,
            settings_page: "Safety",
            info_page: "Machine",
            tc_small: false,
            display: Default::default(),
            rot: Default::default(),
            profile_confirm: false,
            panel_hidden: false,
            tool_page: "Surfacing",
            tc_force_ask: false,
            tc_code: Default::default(),
            notices_open: false,
            notices_tab: "All",
            confirm_clear: None,
            maint_name: String::new(),
            maint_hours: 50.0,
            key_capture: None,
            key_map_open: false,
            shortcut_cat: "All".into(),
            shortcut_filter: String::new(),
            cfg_asked: false,
            probe_plan_key: String::new(),
            auto_edit: Default::default(),
            typing: false,
            confirm_fw_reset: false,
            confirm_prefs_reset: false,
            settings_changed_only: false,
            settings_group: "All".into(),
            settings_pending: Default::default(),
            leave_to: None,
            axis_test_step: 10.0,
            wizard_step: 1.0,
            tuning: None,
            squaring: None,
            laser_power: 10.0,
            laser_secs: 1.0,
            spindles_asked: false,
            range_edit: Default::default(),
            ovr_drag: Default::default(),
            editor: None,
            dry_rev: None,
            outline_style: "square".into(),
            outline_feed: 0.0,
            big_progress: false,
            prev_job: JobState::None,
            job_summary: None,
            last_stop_line: None,
            probe_confirm: false,
            probe_preview_step: 0,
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
            macro_desc: String::new(),
            macro_old: None,
            confirm_macro_delete: None,
            console_hist: vec![],
            console_hist_pos: None,
            console_popout: false,
            surf: json!({ "width": 200.0, "length": 150.0, "depth": 1.0, "stepdown": 1.0, "bit_diameter": 25.4, "stepover": 0.4, "feed": 2000.0, "rpm": 18000.0, "pattern": "zigzag", "safe_z": 5.0, "start": "lower_left", "direction": "x", "flood": false, "mist": false, "spindle_dwell": 3.0, "from_current": false }),
            settings_filter: String::new(),
            settings_edit: Default::default(),
            screenshot,
        }
    }

    pub fn tab(&self) -> Tab {
        self.tab
    }
    pub fn viewport(&self) -> &Viewport {
        &self.view
    }
    pub fn viewport_mut(&mut self) -> &mut Viewport {
        &mut self.view
    }
    /// Changes tab; asks first when firmware setting changes are not applied.
    pub(super) fn switch_tab(&mut self, t: Tab) {
        if t != self.tab && self.tab == Tab::Settings && self.settings_page == "Firmware" && !self.settings_pending.is_empty() {
            self.leave_to = Some((t, None));
        } else {
            self.tab = t;
        }
    }

    pub fn probe_preview_step(&self) -> usize {
        self.probe_preview_step
    }
    pub fn console_open(&self) -> bool {
        self.console_open
    }
    pub fn jog_steps(&self) -> (f64, f64, f64) {
        (self.step, self.z_step, self.jog_feed)
    }

    pub(crate) fn open_file_dialog(&self) {
        if let Some(p) = rfd::FileDialog::new().add_filter("G-code", &["nc", "gcode", "ngc", "tap", "txt", "cnc", "gc"]).pick_file() {
            self.be.call("file_load", json!({ "path": p.to_string_lossy() }));
        }
    }

    /// Loads xsender settings once, and picks up the saved jog preset.
    fn sync_config(&mut self) {
        let have = self.cfg();
        if !have.is_object() {
            if !self.cfg_asked && self.be.connected() {
                self.cfg_asked = true;
                self.be.fetch("config", "config_get", json!({}));
            }
            return;
        }
        self.view.light_theme = have["vis_light_theme"].as_bool().unwrap_or(false);
        self.view.hide_done = have["vis_hide_done"].as_bool().unwrap_or(false);
        self.view.tool_colours = have["vis_tool_colours"].as_bool().unwrap_or(true);
        self.view.light_level = if have["vis_light_level"] == json!("off") { crate::viewport::VisMode::Off } else { crate::viewport::VisMode::Light };
        if self.preset.is_empty() {
            let p = have["jog"]["active"].as_str().unwrap_or("normal").to_string();
            let c = &have["jog"][&p];
            self.step = c["xy"].as_f64().unwrap_or(self.step);
            self.z_step = c["z"].as_f64().unwrap_or(self.z_step);
            self.step_a = c["a"].as_f64().unwrap_or(self.step_a);
            self.jog_feed = c["feed"].as_f64().unwrap_or(self.jog_feed);
            self.preset = p;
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
        self.sync_config();
        self.handle_keys(&ctx, &machine);
        self.display_tick(&ctx, &machine);
        self.jog_tick(&ctx);
        let full = ui.max_rect();

        // ---- Viewport (background) ----
        {
            let program = self.program.clone();
            let prog = program.lock().unwrap();
            let rot = prog.as_ref().and_then(|p| self.rotary_scene(p, &status, &machine));
            let travel = machine.as_ref().and_then(|m| {
                let b = xsender_core::safety::machine_limits(m)?;
                let w = m.status.wco;
                Some(([b.min[0] - w[0], b.min[1] - w[1], b.min[2] - w[2]], [b.max[0] - w[0], b.max[1] - w[1], b.max[2] - w[2]]))
            });
            let scene = Scene {
                segments: match &rot {
                    Some((s, _)) => s.as_slice(),
                    None => prog.as_ref().map(|p| p.segments.as_slice()).unwrap_or(&[]),
                },
                revision: prog.as_ref().map(|p| p.revision).unwrap_or(0),
                done_line: machine.as_ref().filter(|m| m.job.state != JobState::Loaded && m.job.state != JobState::None).map(|m| m.job.current_line).unwrap_or(0),
                tool: match &rot {
                    Some((_, t)) => *t,
                    None => machine.as_ref().filter(|m| m.connection.state == ConnState::Connected).map(|m| m.status.wpos),
                },
                travel,
                laser: machine.as_ref().is_some_and(|m| m.settings.get(&32).is_some_and(|v| v.trim() == "1")),
                name: status.as_ref().and_then(|s| s["file"]["name"].as_str()),
                loading: status.as_ref().and_then(|s| s["file"]["revision"].as_u64()).is_some() && prog.is_none(),
            };
            let vp = Rect::from_min_max(full.min + vec2(0.0, 46.0), full.max - vec2(0.0, 26.0));
            self.view.show(ui, vp, &scene);
        }

        self.top_bar(&ctx, full, &machine);
        self.status_bar(&ctx, full, &status, &machine);
        self.program_card(&ctx, full, &status, &machine);
        self.machine_card(&ctx, full, &machine);
        self.console_card(&ctx, full, &machine);
        self.view_buttons(&ctx, full);
        self.approvals(&ctx, full, &status);
        self.toasts(&ctx, full);
        self.play_cues();
        self.notice_window(&ctx);
        self.daemon_banner(&ctx, full);
        self.calibration_windows(&ctx);
        self.leave_settings_guard(&ctx);
        self.screenshot(&ctx, &status);
        // Remember whether someone was typing: egui drops the focus on
        // Escape before the next frame's shortcut check runs.
        self.typing = ctx.egui_wants_keyboard_input();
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
                        self.notice_button(ui);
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
                        // Alarm 11 means "home first": offer Home, not Unlock.
                        let needs_home = st == "Alarm" && m.alarm.as_ref().is_some_and(|a| a.code == 11);
                        if st == "Alarm" && !needs_home && big_btn(ui, "Unlock", T.warn, true) {
                            self.be.call("unlock", json!({}));
                        }
                        if big_btn(ui, "Home", if needs_home { T.accent } else { T.header }, st == "Idle" || st == "Alarm") {
                            self.be.call("home", json!({}));
                        }
                        ui.add_space(8.0);
                        let a = &m.status.accessories;
                        if a.spindle_cw || a.spindle_ccw {
                            let laser = m.settings.get(&32).is_some_and(|v| v == "1");
                            let what = if laser { "Laser" } else { "Spindle" };
                            chip(ui, &format!("{what} {:.0}", m.status.spindle_rpm), T.warn);
                        }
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
                    if let Some(modal) = m.modal.as_ref().filter(|_| full.width() >= 1100.0) {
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

    fn machine_card(&mut self, ctx: &egui::Context, full: Rect, m: &Option<MachineState>) {
        let narrow = display::narrow(&self.cfg(), full);
        let (w, top, h) = if narrow {
            // Stacked: the machine card takes the lower part, full width.
            let y = full.min.y + (full.height() * 0.42).max(260.0);
            (full.width() - 40.0, Pos2::new(full.min.x + 10.0, y), full.max.y - 36.0 - y + 10.0)
        } else {
            (330.0, Pos2::new(full.max.x - 330.0 - 10.0 - 20.0, full.min.y + 56.0), full.height() - 56.0 - 36.0)
        };
        if self.panel_hidden {
            egui::Area::new(Id::unique("panel_show")).fixed_pos(Pos2::new(full.max.x - 130.0, full.min.y + 56.0)).order(Order::Middle).show(ctx, |ui| {
                card_frame().show(ui, |ui| {
                    if btn(ui, "Show panel", true) {
                        self.panel_hidden = false;
                    }
                });
            });
            return;
        }
        egui::Area::new(Id::unique("machine_card")).fixed_pos(top).order(Order::Middle).show(ctx, |ui| {
            card_frame().show(ui, |ui| {
                ui.set_width(w);
                ui.set_height(h - 20.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let r = ui.small_button("»").on_hover_text("Hide this panel to see more of the 3D view");
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Hide panel"));
                    if r.clicked() {
                        self.panel_hidden = true;
                    }
                    for t in [Tab::Control, Tab::Probe, Tab::Macros, Tab::Tools, Tab::Settings, Tab::Info] {
                        let sel = self.tab == t;
                        let b = egui::Button::new(RichText::new(t.label()).size(12.0).color(if sel { T.text } else { T.dim }))
                            .fill(if sel { T.accent_soft } else { Color32::TRANSPARENT })
                            .stroke(if sel { Stroke::new(1.0, T.accent) } else { Stroke::NONE });
                        if ui.add(b).clicked() {
                            self.switch_tab(t);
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

    fn tab_tools(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        // Every tool and helper in one place.
        let idle = m.status.state == "Idle";
        ui.horizontal_wrapped(|ui| {
            let mut pages = vec!["Surfacing", "Outline", "Calibrate", "Tool change"];
            if self.cfg()["rotary"]["show_tab"].as_bool().unwrap_or(false) {
                pages.push("Rotary");
            }
            for p in pages {
                if ui.selectable_label(self.tool_page == p, p).clicked() {
                    self.tool_page = p;
                }
            }
        });
        ui.separator();
        match self.tool_page {
            "Outline" => {}
            "Calibrate" => {
                section(ui, "Calibrate");
                ui.label(RichText::new("Check and fix how far each axis moves, and square the X and Y axes.").small().color(T.dim));
                ui.horizontal(|ui| {
                    if btn(ui, "Movement tuning…", idle) {
                        self.open_calibration(None);
                    }
                    if btn(ui, "XY squaring…", idle) {
                        self.open_squaring();
                    }
                });
                return;
            }
            "Rotary" => {
                self.rotary_page(ui, m);
                return;
            }
            "Tool change" => {
                let c = self.cfg();
                self.toolchange_settings(ui, &c, Some(m));
                return;
            }
            _ => {
                self.surfacing_panel(ui);
                return;
            }
        }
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
        ui.horizontal(|ui| {
            for p in ["Safety", "Machine", "xsender", "Keyboard", "Firmware"] {
                if ui.selectable_label(self.settings_page == p, p).clicked() && self.settings_page != p {
                    if self.settings_page == "Firmware" && !self.settings_pending.is_empty() {
                        self.leave_to = Some((Tab::Settings, Some(p)));
                    } else {
                        self.settings_page = p;
                    }
                }
            }
        });
        ui.separator();
        match self.settings_page {
            "xsender" => return self.settings_app(ui),
            "Machine" => return self.settings_machine(ui, m),
            "Keyboard" => return self.settings_keys(ui),
            "Firmware" => return self.settings_firmware(ui, m),
            _ => {}
        }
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
    }

    fn view_buttons(&mut self, ctx: &egui::Context, full: Rect) {
        let narrow = display::narrow(&self.cfg(), full);
        let left = if narrow { full.min.x + 10.0 + display::narrow_program_width(full) + 10.0 } else { full.min.x + 10.0 + 312.0 + 10.0 };
        let right = if narrow { full.max.x - 10.0 } else { full.max.x - 360.0 - 10.0 };
        let cx = (left + right) / 2.0;
        egui::Area::new(Id::unique("view_buttons")).fixed_pos(Pos2::new(cx - 150.0, full.min.y + 58.0)).order(Order::Middle).show(ctx, |ui| {
            egui::Frame::new().fill(T.panel.gamma_multiply(0.92)).stroke(Stroke::new(1.0, T.border)).corner_radius(14).inner_margin(egui::Margin::symmetric(8, 3)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (v, l) in [(View::Iso, "3D"), (View::Top, "Top"), (View::Front, "Front"), (View::Left, "Left"), (View::Right, "Right")] {
                        let on = self.view.current == v;
                        let t = RichText::new(l).size(12.0).color(if on { T.accent } else { T.text });
                        if ui.add(egui::Button::new(t).frame(false)).clicked() {
                            self.view.set_view(v);
                        }
                    }
                    ui.separator();
                    for (t, label, f) in [("−", "Zoom out", 1.0 / 1.25), ("+", "Zoom in", 1.25)] {
                        let r = ui.add(egui::Button::new(RichText::new(t).size(13.0)).frame(false));
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
                        if r.clicked() {
                            self.view.zoom_by(f);
                        }
                    }
                    if ui.add(egui::Button::new(RichText::new("Fit").size(12.0)).frame(false)).on_hover_text("Fit the program (double-click the view)").clicked() {
                        self.view.follow_fit = true;
                        self.view.set_view(self.view.current);
                    }
                    ui.separator();
                    ui.menu_button(RichText::new("View options").size(12.0), |ui| {
                        let cfg = self.cfg();
                        let mut light = cfg["vis_light_theme"].as_bool().unwrap_or(false);
                        if ui.checkbox(&mut light, "Light view colours").changed() {
                            self.cfg_set(json!({ "vis_light_theme": light }));
                        }
                        let mut hide = cfg["vis_hide_done"].as_bool().unwrap_or(false);
                        if ui.checkbox(&mut hide, "Hide lines already cut").changed() {
                            self.cfg_set(json!({ "vis_hide_done": hide }));
                        }
                        let mut tools = cfg["vis_tool_colours"].as_bool().unwrap_or(true);
                        if ui.checkbox(&mut tools, "A colour for each tool").changed() {
                            self.cfg_set(json!({ "vis_tool_colours": tools }));
                        }
                        let mut lw = self.view.lightweight;
                        if ui.checkbox(&mut lw, "Lightweight mode").changed() {
                            self.view.lightweight = lw;
                        }
                        ui.horizontal(|ui| {
                            ui.label("Lightweight shows");
                            let lvl = cfg["vis_light_level"].as_str().unwrap_or("light").to_string();
                            for (v, t) in [("light", "Box only"), ("off", "Nothing")] {
                                if ui.selectable_label(lvl == v, t).clicked() {
                                    self.cfg_set(json!({ "vis_light_level": v }));
                                }
                            }
                        });
                    });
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
        let cfg = self.cfg();
        let mode = cfg["toast_mode"].as_str().unwrap_or("timed").to_string();
        let secs = cfg["toast_seconds"].as_f64().unwrap_or(5.0) as f32;
        let toasts = {
            let mut s = self.be.shared.lock().unwrap();
            match mode.as_str() {
                "off" => s.toasts.clear(),
                "until_closed" => {}
                _ => s.toasts.retain(|t| now.duration_since(t.at).as_secs_f32() < if t.error { secs.max(10.0) } else { secs }),
            }
            s.toasts.clone()
        };
        if toasts.is_empty() {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
        egui::Area::new(Id::unique("toasts")).fixed_pos(Pos2::new(full.max.x - 360.0 - 10.0 - 340.0, full.min.y + 56.0)).order(Order::Foreground).show(ctx, |ui| {
            ui.set_width(330.0);
            for t in toasts.iter().rev() {
                let c = match t.kind { "error" => T.err, "success" => T.ok, _ => T.accent };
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
            self.display.close_ok = true;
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
