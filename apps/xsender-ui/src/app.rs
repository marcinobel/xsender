//! The xsender window: a full-window toolpath view with floating cards.

use crate::backend::{Backend, Shared};
use crate::theme::{self, card_frame, section, space, T};
use crate::ui_kit::{self, btn, icons::Icon};
use control::PendingUndo;
use crate::viewport::{Scene, View, Viewport};
use egui::{vec2, Align, Align2, Color32, Id, Layout, Order, Rect, RichText, Stroke};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use xsender_core::state::{ConnState, JobState, MachineState};
use xsender_gcode::{analyze, AnalyzeOptions, Segment};

mod alerts;
mod control;
mod jog;
pub mod gate;
pub mod layout;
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
mod settings;
mod shell;
pub use alerts::APPROVAL_ARM;
pub use info::modal_groups;
pub use settings::{rules_off, SETTINGS_PAGES};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Control,
    Probe,
    Macros,
    Tools,
    Settings,
    Info,
    /// The console as a machine-card tab; only in the stacked layout, where
    /// there is no docked console card.
    Console,
}

impl Tab {
    pub const ALL: [Tab; 6] = [Tab::Control, Tab::Probe, Tab::Macros, Tab::Tools, Tab::Settings, Tab::Info];

    pub fn from_name(s: &str) -> Option<Tab> {
        Some(match s {
            "control" => Tab::Control,
            "probe" => Tab::Probe,
            "macros" => Tab::Macros,
            "tools" => Tab::Tools,
            "settings" => Tab::Settings,
            "info" => Tab::Info,
            "console" => Tab::Console,
            _ => return None,
        })
    }
    pub fn label(self) -> &'static str {
        match self {
            Tab::Control => "Control",
            Tab::Probe => "Probe",
            Tab::Macros => "Macros",
            Tab::Tools => "Tools",
            Tab::Settings => "Settings",
            Tab::Info => "Machine info",
            Tab::Console => "Console",
        }
    }

    /// The label on a tab row that has no room for the full one.
    pub fn short_label(self) -> &'static str {
        match self {
            Tab::Info => "Info",
            t => t.label(),
        }
    }

    /// Icon for the collapsed panel's rail.
    fn icon(self) -> Icon {
        match self {
            Tab::Control => Icon::Crosshair,
            Tab::Probe => Icon::Target,
            Tab::Macros => Icon::Play,
            Tab::Tools => Icon::Pencil,
            Tab::Settings => Icon::More,
            Tab::Info => Icon::Info,
            Tab::Console => Icon::Bookmark,
        }
    }
}

/// Why the position of the machine cannot be used, and the way out (hazard H34).
const REPORTS_INCHES: &str = "The machine reports in inches. Type $13=0 in the console first.";
/// `$13` changed and the board has not told its position again (hazard H34).
const UNITS_CHANGED: &str = "The positions are not known in mm yet, so the machine will not move. Type $# in the console when it rests.";

/// Pages of the Tools tab.
pub const TOOL_PAGES: [&str; 5] = ["Surfacing", "Outline", "Calibrate", "Tool change", "Rotary"];
/// Short labels of the Tools pages in their segmented switch (same order),
/// short enough that the switch never wraps.
const TOOL_LABELS: [&str; 5] = ["Surface", "Outline", "Calibrate", "Tool", "Rotary"];

/// Docked console card heights: open, collapsed, and the extra macro bar.
const CONSOLE_OPEN_H: f32 = 190.0;
const CONSOLE_CLOSED_H: f32 = 34.0;
const CONSOLE_BAR_H: f32 = 30.0;
/// Widest the file name gets in the view toolbar before "…".
const FILE_NOTE_W: f32 = 160.0;
/// The preset views and their toolbar names.
const VIEW_NAMES: [(View, &str); 5] = [(View::Iso, "3D"), (View::Top, "Top"), (View::Front, "Front"), (View::Left, "Left"), (View::Right, "Right")];
/// Width of the narrow toolbar's view picker.
const VIEW_PICKER_W: f32 = 64.0;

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
    /// `jog_tick` ended a hold this frame (its release step is sent).
    jog_released: bool,
    // Position.
    dro_edit: Option<control::DroEdit>,
    /// The DRO shows the work position in large digits.
    big_dro: bool,
    goto_open: bool,
    goto_vals: [String; 3],
    goto_relative: bool,
    confirm_zero: Option<String>,
    // Settings pages and shortcuts.
    settings_page: &'static str,
    info_page: &'static str,
    tc_small: bool,
    /// Height of the tool-change card's pinned foot, last frame.
    tc_foot_h: f32,
    display: display::Display,
    rot: rotary::RotaryUi,
    profile_confirm: bool,
    panel_hidden: bool,
    tool_page: &'static str,
    /// "Skip the steps…" was clicked for this tool change (tool, line).
    tc_force_ask: Option<(u32, usize)>,
    /// "Z is unchanged…" was clicked at this tool change (tool, line): with
    /// Pause or Run code, the second step that goes on without setting Z.
    tc_z_ask: Option<(u32, usize)>,
    /// One of the two questions above was just opened: its Cancel takes
    /// the keyboard focus on the next frame (the clicked button is gone).
    tc_ask_focus: bool,
    /// The controller has reported its accessories (`A:` with S, C, F or M)
    /// since it connected, so an empty `A:` means the spindle is off (see
    /// `toolchange::App::spindle_on`).
    accessories_seen: bool,
    tc_code: std::collections::HashMap<String, String>,
    notices_open: bool,
    notices_tab: &'static str,
    confirm_clear: Option<String>,
    maint_name: String,
    /// Undo offer for the last maintenance Done or Delete.
    maint_undo: Option<stats::MaintenanceUndo>,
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
    /// Restore defaults or import, waiting for its snapshot.
    fw_guarded: Option<firmware::GuardedWrite>,
    /// Firmware settings whose explanation is unfolded.
    fw_help_open: std::collections::BTreeSet<u32>,
    confirm_prefs_reset: bool,
    /// The Reset preferences confirm just opened: scroll it into view once.
    prefs_reset_reveal: bool,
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
    ovr_drag: std::collections::HashMap<&'static str, f64>,
    /// The overrides show ±1 % steps.
    ovr_fine: bool,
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
    /// Edit was clicked: scroll to the macro form and focus its name.
    macro_focus: bool,
    confirm_macro_delete: Option<String>,
    console_hist: Vec<String>,
    console_hist_pos: Option<usize>,
    console_popout: bool,
    /// The reason the Control tab already gave once at its top this frame
    /// (every motion group off for one reason, e.g. an alarm): the groups
    /// skip their own line for it (UX-L7).
    off_said: Option<String>,
    // Surfacing.
    surf: Value,
    /// The previewed surfacing program and its toolpath (the ghost layer).
    surf_ghost: Option<(String, Arc<Vec<Segment>>)>,
    // Settings.
    /// The search field at the top of Settings.
    settings_search: String,
    /// The search running in this frame, if any.
    search: Option<settings::SearchFrame>,
    /// The safety rule waiting for its "Turn off?" answer.
    safety_ask: Option<&'static str>,
    settings_filter: String,
    settings_edit: std::collections::HashMap<u64, String>,
    screenshot: Option<Screenshot>,
    /// This frame's layout.
    rects: layout::LayoutRects,
    /// Changes that can still be taken back.
    undo: Vec<PendingUndo>,
    /// This frame uses the stacked (tablet) layout.
    narrow: bool,
    /// Measured width of the top bar's right group and the action bar's
    /// safety cluster (last frame), so they can be laid out left to right.
    bar_right_w: f32,
    action_right_w: f32,
    /// Newest notice id seen in the Notifications window (unread badge).
    notices_seen: u64,
    /// Where the bell was drawn; the Notifications window hangs under it.
    bell_rect: Rect,
    /// Where the view toolbar and the alert banner were drawn.
    toolbar_rect: Rect,
    banner_rect: Rect,
    /// Where the tool-change card was drawn this frame (NOTHING when hidden).
    tc_rect: Rect,
    /// The disconnect-during-a-job dialog is open.
    confirm_disconnect: bool,
    /// When each waiting approval was first shown (Allow arms after a delay).
    approval_seen: std::collections::HashMap<u64, Instant>,
    /// Enter / Shift+Enter taken for the approval dialog this frame.
    approval_key: Option<alerts::ApprovalKey>,
    /// Last frame's link: (a job was active, connect arguments of the target).
    link: Option<(bool, Option<Value>)>,
    /// The connection dropped during a job: connect arguments to reconnect.
    lost_job: Option<Value>,
    /// A limit alarm (1 or 2) was cleared and the machine has not homed
    /// since: the banner keeps the next steps up.
    limit_follow: Option<u32>,
    /// Errors up to this id were dismissed from the banner.
    banner_error_seen: u64,
    /// Tips dismissed from the banner this session.
    tips_dismissed: Vec<&'static str>,
    /// Targets connected to this session (newest last), for the connect card.
    recent_targets: Vec<Value>,
    /// The saved distance-mode choice was read from the config.
    big_progress_synced: bool,
    /// Window title last sent.
    title: String,
    /// Colour the state rail was painted with (before any pulse).
    rail_color: Color32,
    /// A widget had the keyboard focus at the end of the last frame (egui
    /// drops the focus on Escape before the shortcut check runs).
    focus_last: bool,
    /// DRO rows (axis index) that just changed, and when, for the flash.
    dro_flash: Option<(Vec<usize>, Instant)>,
    /// "Run from line N" waits for its confirm dialog.
    run_from_confirm: bool,
    /// The fit check lists every problem, not only the first few.
    dry_all: bool,
    /// A console line that waits for "Send anyway" while a job runs.
    console_confirm: Option<String>,
    /// "Skip this line and continue" waits for its second click, for this
    /// rejected line.
    skip_ask: Option<usize>,
    /// Recent files were asked for once for the empty program card.
    recent_asked: bool,
    /// The last probe's routine and what its result card's Undo restores.
    probe_before: Option<probe::ProbeUndo>,
    /// The tool-change pause (tool, line) the cached helper state is for.
    tc_key: Option<(u32, usize)>,
    /// When the helper state was last asked for.
    tc_fetched: Option<Instant>,
    /// When a bare Escape last asked to stop the job (a second press within
    /// a second stops it).
    escape_at: Option<Instant>,
    /// "sleep" or "reboot" waits for its confirm dialog.
    confirm_power: Option<&'static str>,
    /// This frame's machine state, parsed once (for code that has no `m`).
    frame_machine: Option<MachineState>,
    /// The saved plate corner was read from the config.
    probe_corner_synced: bool,
    /// When the probe preview started its loop (window time), or `None` when
    /// it rests on the numbered steps.
    probe_play_from: Option<f64>,
    /// This frame's xsender settings (see `cfg`).
    frame_cfg: Arc<Value>,
    /// Until when a text box counts as just used: plain and Shift letter
    /// shortcuts wait until then (see `keys.rs`).
    typed_until: Option<Instant>,
    /// The cooldown (its `typed_until`) for which a skipped shortcut was
    /// already mentioned, so the note comes once per cooldown.
    typed_told: Option<Instant>,
    /// "Start without testing…" was clicked in the probe confirm step.
    probe_untested_ask: bool,
    /// "Stop spindle" during a running job waits for its confirm.
    spindle_stop_ask: bool,
    /// The "Run from line N?" summary, made once when it opens: (line,
    /// program revision, text).
    run_from_text: Option<(usize, u64, String)>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, tab: Tab, screenshot: Option<Screenshot>) -> App {
        Self::with_backend(&cc.egui_ctx, Backend::start(cc.egui_ctx.clone()), tab, screenshot)
    }

    /// Opens a page inside Tools or Settings (for screenshots): a Tools page
    /// such as "Rotary" or a Settings page such as "Machine".
    pub fn open_page(&mut self, page: &str) {
        let page = page.replace(['-', '_'], " ");
        if let Some(i) = TOOL_PAGES.iter().zip(TOOL_LABELS).position(|(p, l)| p.eq_ignore_ascii_case(&page) || l.eq_ignore_ascii_case(&page)) {
            self.tool_page = TOOL_PAGES[i];
        } else if let Some(p) = SETTINGS_PAGES.iter().find(|p| p.eq_ignore_ascii_case(&page)) {
            self.settings_page = p;
        }
    }

    /// Where every card and bar went in the last frame.
    pub fn layout_rects(&self) -> layout::LayoutRects {
        self.rects
    }

    /// Works out this frame's layout from the window rect.
    fn compute_layout(&mut self, full: Rect) {
        let narrow = display::narrow(&self.cfg(), full);
        self.narrow = narrow;
        // The console tab exists only in the stacked layout.
        if !narrow && self.tab == Tab::Console {
            self.tab = Tab::Control;
        }
        let bar = self.cfg()["macro_bar"].as_bool().unwrap_or(false);
        let console_h = if narrow || self.console_popout {
            0.0
        } else {
            (if self.console_open { CONSOLE_OPEN_H } else { CONSOLE_CLOSED_H }) + if bar { CONSOLE_BAR_H } else { 0.0 }
        };
        self.rects = layout::layout(layout::LayoutInput { full, narrow, console_h, panel_hidden: self.panel_hidden, density: theme::density() });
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
            jog_released: false,
            dro_edit: None,
            big_dro: false,
            goto_open: false,
            goto_vals: Default::default(),
            goto_relative: false,
            confirm_zero: None,
            settings_page: "Safety",
            info_page: "Machine",
            tc_small: false,
            tc_foot_h: 0.0,
            display: Default::default(),
            rot: Default::default(),
            profile_confirm: false,
            panel_hidden: false,
            tool_page: "Surfacing",
            tc_force_ask: None,
            tc_z_ask: None,
            tc_ask_focus: false,
            accessories_seen: false,
            tc_code: Default::default(),
            notices_open: false,
            notices_tab: "All",
            confirm_clear: None,
            maint_name: String::new(),
            maint_undo: None,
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
            fw_guarded: None,
            fw_help_open: Default::default(),
            confirm_prefs_reset: false,
            prefs_reset_reveal: false,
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
            ovr_drag: Default::default(),
            ovr_fine: false,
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
            macro_focus: false,
            confirm_macro_delete: None,
            console_hist: vec![],
            console_hist_pos: None,
            console_popout: false,
            off_said: None,
            surf: json!({ "width": 200.0, "length": 150.0, "depth": 1.0, "stepdown": 1.0, "bit_diameter": 25.4, "stepover": 0.4, "feed": 2000.0, "rpm": 18000.0, "pattern": "zigzag", "safe_z": 5.0, "start": "lower_left", "direction": "x", "flood": false, "mist": false, "spindle_dwell": 3.0, "from_current": false }),
            surf_ghost: None,
            settings_search: String::new(),
            search: None,
            safety_ask: None,
            settings_filter: String::new(),
            settings_edit: Default::default(),
            screenshot,
            rects: layout::layout(layout::LayoutInput {
                full: ctx.content_rect(),
                narrow: false,
                console_h: 0.0,
                panel_hidden: false,
                density: theme::density(),
            }),
            undo: vec![],
            narrow: false,
            bar_right_w: 0.0,
            action_right_w: 0.0,
            notices_seen: 0,
            bell_rect: Rect::NOTHING,
            toolbar_rect: Rect::NOTHING,
            banner_rect: Rect::NOTHING,
            tc_rect: Rect::NOTHING,
            confirm_disconnect: false,
            approval_seen: Default::default(),
            approval_key: None,
            link: None,
            lost_job: None,
            limit_follow: None,
            banner_error_seen: 0,
            tips_dismissed: vec![],
            recent_targets: vec![],
            big_progress_synced: false,
            title: String::new(),
            rail_color: Color32::TRANSPARENT,
            focus_last: false,
            dro_flash: None,
            run_from_confirm: false,
            dry_all: false,
            console_confirm: None,
            skip_ask: None,
            recent_asked: false,
            probe_before: None,
            tc_key: None,
            tc_fetched: None,
            escape_at: None,
            confirm_power: None,
            frame_machine: None,
            probe_corner_synced: false,
            probe_play_from: Some(0.0),
            frame_cfg: Arc::new(Value::Null),
            typed_until: None,
            typed_told: None,
            probe_untested_ask: false,
            spindle_stop_ask: false,
            run_from_text: None,
        }
    }

    /// Colour of the state rail in the last frame (its tone, before any
    /// alarm pulse).
    pub fn rail_color(&self) -> Color32 {
        self.rail_color
    }

    /// The window title last set.
    pub fn title(&self) -> &str {
        &self.title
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
    pub fn console_popout(&self) -> bool {
        self.console_popout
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
        self.view.light_theme = display::ViewBackground::from_cfg(&have).light(theme::is_light());
        self.view.hide_done = have["vis_hide_done"].as_bool().unwrap_or(false);
        self.view.tool_colours = have["vis_tool_colours"].as_bool().unwrap_or(true);
        self.view.light_level = if have["vis_light_level"] == json!("off") { crate::viewport::VisMode::Off } else { crate::viewport::VisMode::Light };
        if !self.big_progress_synced {
            self.big_progress_synced = true;
            self.big_progress = have["big_progress"].as_bool().unwrap_or(false);
        }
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

/// Tool-change strategies (config value, plain name).
const TC_STRATEGIES: [(&str, &str); 6] =
    [("ignore", "Ignore"), ("pause", "Pause"), ("standard", "Standard re-zero"), ("flexible", "Flexible re-zero"), ("fixed_sensor", "Fixed tool sensor"), ("code", "Run code")];

/// Plain name of a tool-change strategy.
fn toolchange_name(strategy: &str) -> &'static str {
    TC_STRATEGIES.iter().find(|(v, _)| *v == strategy).map(|(_, n)| *n).unwrap_or("Pause")
}

fn fmt_time(s: f64) -> String {
    let s = s.max(0.0) as u64;
    format!("{:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let (status, machine) = self.snapshot();
        self.frame_machine = machine.clone();
        self.frame_cfg = Arc::new(self.be.shared.lock().unwrap().slots.get("config").cloned().unwrap_or(Value::Null));
        self.sync_program(&status);
        self.sync_config();
        self.track_accessories(&machine);
        self.sync_toolchange(&ctx, &machine);
        self.track_undo(&machine);
        // Before the shortcuts: Enter answers a waiting approval.
        self.approval_keys(&ctx, &status);
        self.handle_keys(&ctx, &machine);
        self.display_tick(&ctx, &machine);
        self.jog_tick(&ctx);
        let full = ui.max_rect();
        self.compute_layout(full);
        self.track_link(&machine);
        self.track_limit(&machine);

        // ---- Viewport (background; named, but not a Tab stop) ----
        {
            let program = self.program.clone();
            let prog = program.lock().unwrap();
            // The surfacing preview shows while its page is open.
            let ghost = self.surf_ghost.as_ref().filter(|_| self.tab == Tab::Tools && self.tool_page == "Surfacing").map(|(_, s)| s.clone());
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
                loading: status.as_ref().and_then(|s| s["file"]["revision"].as_u64()).is_some() && prog.is_none(),
                preview: self.approval_target(&status, &machine).or_else(|| self.goto_preview(&machine)),
                preview_segments: match &ghost {
                    Some(g) => g.as_slice(),
                    None => &[],
                },
            };
            self.view.show(ui, self.rects.view, &scene);
        }

        // Drawn in reading order, so Tab moves the way the eye does.
        self.top_bar(&ctx, &machine, &status);
        self.state_rail(&ctx, &machine);
        self.alert_banner(&ctx, &machine, &status);
        self.approvals(&ctx, &status, &machine);
        // The program card draws the tool-change card when one is shown.
        self.tc_rect = Rect::NOTHING;
        self.program_card(&ctx, full, &status, &machine);
        self.view_buttons(&ctx, &status);
        self.distance_overlay(&ctx, &machine);
        self.machine_card(&ctx, &machine);
        self.console_card(&ctx, full, &machine);
        self.action_bar(&ctx, &machine);
        // After the cards, so a Zero click opens the dialog in the same frame.
        self.zero_modal(&ctx, &machine);
        self.spindle_stop_modal(&ctx, &machine);
        self.power_modal(&ctx, &machine);
        self.toasts(&ctx, &machine);
        self.status_bar(&ctx, &status, &machine);
        self.file_drop(&ctx, &machine);
        self.play_cues();
        self.notice_window(&ctx);
        self.daemon_card(&ctx);
        self.calibration_windows(&ctx);
        self.leave_settings_guard(&ctx);
        self.window_title(&ctx, &status, &machine);
        self.screenshot(&ctx, &status);
        // Last, so the ring sits on top of every card and window.
        ui_kit::a11y::focus_ring(&ctx);
        // Remember whether someone was typing, or any widget had the focus:
        // egui drops the focus on Escape before the next frame's shortcut
        // check runs.
        self.typing = ctx.text_edit_focused();
        if self.typing {
            self.typed_until = Some(Instant::now() + keys::TYPED_GRACE);
        }
        self.focus_last = ctx.memory(|mem| mem.focused().is_some());
    }
}

/// One group of a wrapping toolbar row, kept whole: when last frame's width
/// of the group does not fit between the cursor and `right` (the row's right
/// edge), the group starts the next row instead of being split across two.
/// A separator goes before a group only when another group is before it on
/// the same row, so no row starts or ends with one.
fn toolbar_group(ui: &mut egui::Ui, id: &str, right: f32, add: impl FnOnce(&mut egui::Ui)) {
    let key = Id::unique(("toolbar_group", id));
    let last: f32 = ui.ctx().data(|d| d.get_temp(key)).unwrap_or(0.0);
    let x = ui.cursor().min.x;
    let row_start = ui.max_rect().min.x + 0.5;
    let mut first = x <= row_start;
    if !first && x + last > right {
        ui.end_row();
        first = true;
    }
    let w = ui
        .horizontal(|ui| {
            if !first {
                ui.separator();
            }
            add(ui)
        })
        .response
        .rect
        .width();
    ui.ctx().data_mut(|d| d.insert_temp(key, w));
}

impl App {
    /// The tabs the machine card offers in this layout: (tab, label, the
    /// short label shown when the row is tight).
    fn card_tabs(&self) -> Vec<(Tab, &'static str, &'static str)> {
        let mut tabs: Vec<(Tab, &str, &str)> = Tab::ALL.iter().map(|t| (*t, t.label(), t.short_label())).collect();
        if self.narrow {
            tabs.push((Tab::Console, Tab::Console.label(), Tab::Console.short_label()));
        }
        tabs
    }

    /// The collapsed machine panel: an icon rail with "Show panel" and one
    /// button per tab (opens the panel on that tab).
    fn panel_rail(&mut self, ctx: &egui::Context, rect: Rect) {
        let m = theme::layout::current();
        let pad = ((m.rail_w - m.small_h) / 2.0).max(0.0) as i8;
        let frame = card_frame().inner_margin(egui::Margin::same(pad));
        layout::card(ctx, "machine_card", "Machine panel", rect, frame, |ui| {
            ui.spacing_mut().item_spacing.y = space::XS;
            if ui_kit::icon_btn(ui, Icon::Sidebar, "Show panel", true).clicked() {
                self.panel_hidden = false;
            }
            for (t, label, _) in self.card_tabs() {
                if ui_kit::icon_btn(ui, t.icon(), &format!("Open {label}"), true).clicked() {
                    self.panel_hidden = false;
                    self.switch_tab(t);
                }
            }
        });
    }

    fn machine_card(&mut self, ctx: &egui::Context, m: &Option<MachineState>) {
        let rect = self.rects.machine;
        if self.panel_hidden {
            self.panel_rail(ctx, rect);
            return;
        }
        let tabs = self.card_tabs();
        let daemon_down = self.be.shared.lock().unwrap().daemon_error.is_some();
        layout::card(ctx, "machine_card", "Machine panel", rect, card_frame(), |ui| {
            ui.horizontal(|ui| {
                let side = theme::layout::current().small_h;
                let room = ui.available_width() - side - ui.spacing().item_spacing.x;
                ui.scope(|ui| {
                    ui.set_max_width(room);
                    if let Some(t) = ui_kit::tabs(ui, &self.tab, &tabs) {
                        self.switch_tab(t);
                    }
                });
                // Hide control at the card's top-right.
                ui.add_space((ui.available_width() - side).max(0.0));
                if ui_kit::icon_btn(ui, Icon::Sidebar, "Hide panel", true).clicked() {
                    self.panel_hidden = true;
                }
            });
            ui.separator();
            let Some(m) = m.as_ref() else {
                let text = if self.daemon_ended() { "Not connected" } else if daemon_down { "Waiting for the xsender daemon…" } else { "Starting…" };
                ui.label(RichText::new(text).color(T.dim));
                return;
            };
            if self.tab == Tab::Console {
                self.console_tab(ui, m);
                return;
            }
            let disconnected = m.connection.state != ConnState::Connected;
            layout::card_body(ui, "machine_scroll", |ui| {
                if disconnected {
                    self.connect_card(ui);
                }
                match self.tab {
                    Tab::Control => self.tab_control(ui, m),
                    Tab::Probe => self.tab_probe(ui, m),
                    Tab::Macros => self.tab_macros(ui, m),
                    Tab::Tools => self.tab_tools(ui, m),
                    Tab::Settings => self.tab_settings(ui, m),
                    Tab::Info | Tab::Console => self.tab_info(ui, m),
                }
            });
        });
    }

    /// The Rotary page shows when asked for, when the machine profile has a
    /// rotary, or when the loaded program turns A.
    fn rotary_page_shown(&self) -> bool {
        let cfg = self.cfg();
        let asked = cfg["rotary"]["show_tab"].as_bool().unwrap_or(false);
        let profile = xsender_core::profiles::get(cfg["machine_profile"].as_str().unwrap_or("")).is_some_and(|p| p.rotary.is_some());
        let file = self.be.shared.lock().unwrap().status.as_ref().is_some_and(|s| s["file"]["info"]["a_used"].as_bool().unwrap_or(false));
        asked || profile || file
    }

    fn tab_tools(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        // Every tool and helper in one place, behind one switch that never wraps.
        let rotary = self.rotary_page_shown();
        let pages: Vec<(&'static str, &str)> = TOOL_PAGES.iter().zip(TOOL_LABELS).filter(|(p, _)| **p != "Rotary" || rotary).map(|(p, l)| (*p, l)).collect();
        if !pages.iter().any(|(p, _)| *p == self.tool_page) {
            self.tool_page = TOOL_PAGES[0];
        }
        let mut page = self.tool_page;
        if ui_kit::segmented_fill(ui, &mut page, &pages) {
            self.tool_page = page;
        }
        ui.add_space(space::XS);
        match self.tool_page {
            "Outline" => self.tool_outline(ui, m),
            "Calibrate" => self.tool_calibrate(ui, m),
            "Rotary" => self.rotary_page(ui, m),
            "Tool change" => self.tool_toolchange(ui, m),
            _ => self.surfacing_panel(ui, m),
        }
    }

    fn tool_outline(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        section(ui, "Outline");
        let free = gate::machine_free(m);
        ui_kit::inset(ui, theme::Tone::Neutral, |ui| {
            ui_kit::help(ui, "Traces the program's outline at safe height so you can check it fits the stock.");
            ui.horizontal(|ui| {
                for (label, style) in [("Square", "square"), ("Detailed", "detailed")] {
                    if control::gated_btn(ui, label, &free).clicked() {
                        self.be.call("job_outline", json!({ "style": style }));
                    }
                }
            });
        });
        ui_kit::about(ui, "the outline", "Square goes round the program's bounding box. Detailed follows the program's outer shape. The spindle stays off; with a laser, Settings › Spindle and coolant sets an optional low power so the path shows on the work.");
    }

    fn tool_calibrate(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let free = gate::machine_free(m);
        section(ui, "Calibrate");
        ui_kit::inset(ui, theme::Tone::Neutral, |ui| {
            ui_kit::help(ui, "Check and fix how far each axis moves, and square the X and Y axes.");
            ui.horizontal(|ui| {
                if control::gated_btn(ui, "Movement tuning…", &free).clicked() {
                    self.open_calibration(None);
                }
                if control::gated_btn(ui, "XY squaring…", &free).clicked() {
                    self.open_squaring();
                }
            });
        });
        ui_kit::about(
            ui,
            "calibration",
            "Movement tuning moves an axis by a set distance; you measure what it really moved and xsender works out new steps per mm. XY squaring marks three points; the two diagonals tell whether the gantry is square.",
        );
    }

    /// Tools › Tool: what happens at M6 now, the length measure for a fixed
    /// sensor, and a link to the settings (they live in Settings › Tool change).
    fn tool_toolchange(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let c = self.cfg();
        let strategy = c["toolchange"]["strategy"].as_str().unwrap_or("pause").to_string();
        section(ui, "Tool change");
        ui_kit::inset(ui, theme::Tone::Neutral, |ui| {
            ui_kit::form_row(ui, "When M6 comes", |ui| {
                ui.label(RichText::new(toolchange_name(&strategy)).strong());
            });
            if strategy == "fixed_sensor" {
                let free = gate::machine_free(m);
                if control::gated_btn(ui, "Measure tool length now", &free).clicked() {
                    self.be.call_toast("tool_length_probe", json!({}), "Tool length measured");
                }
            }
            if btn(ui, "Tool-change settings…", true) {
                self.switch_tab(Tab::Settings);
                if self.tab == Tab::Settings {
                    self.settings_search.clear();
                    self.go_settings_page("Tool change");
                }
            }
        });
    }

    /// The floating view toolbar: file name, preset views, zoom, fit, view
    /// options, and (stacked layout) the console pop-out. It wraps inside the
    /// free view column instead of running over the cards.
    fn view_buttons(&mut self, ctx: &egui::Context, status: &Option<Value>) {
        let slot = self.rects.toolbar;
        let (left, right) = self.view_column();
        let max_w = (right - left).max(slot.width());
        let name = status.as_ref().and_then(|s| s["file"]["name"].as_str()).map(String::from);
        let area = egui::Area::new(Id::unique("view_buttons")).fixed_pos(slot.center_top()).pivot(Align2::CENTER_TOP).order(Order::Middle).accessible_name("View toolbar");
        let r = area.show(ctx, |ui| {
            // Opaque, like the cards: text over a busy toolpath keeps its
            // contrast.
            let frame = egui::Frame::new()
                .fill(T.panel)
                .stroke(Stroke::new(1.0, T.border))
                .corner_radius(theme::radius::LG)
                .inner_margin(egui::Margin::symmetric(space::S as i8, space::XXS as i8));
            let resp = frame.show(ui, |ui| {
                ui.set_max_width(max_w - 2.0 * space::S);
                // Each group is one piece of the wrapping row, so a narrow
                // column breaks between groups and never inside one (the
                // zoom pair and Fit stay together).
                ui.horizontal_wrapped(|ui| {
                    // egui reports the whole row as available in a wrapping
                    // layout, so the groups measure against the right edge.
                    let right = ui.max_rect().right();
                    if let Some(n) = &name {
                        toolbar_group(ui, "file", right, |ui| {
                            // As tall as the preset track, centred on it, so
                            // the name sits on the controls' centre line
                            // (VD-20).
                            let h = theme::layout::current().small_h + 2.0 * space::XXS;
                            ui.allocate_ui_with_layout(vec2(FILE_NOTE_W, h), Layout::left_to_right(Align::Center), |ui| {
                                ui.set_min_height(h);
                                ui.set_max_width(FILE_NOTE_W);
                                ui.add(egui::Label::new(RichText::new(n).text_style(egui::TextStyle::Small).color(T.dim)).truncate());
                            });
                        });
                    }
                    toolbar_group(ui, "views", right, |ui| {
                        if self.narrow {
                            // No room for five buttons: one picker.
                            self.view_picker(ui);
                        } else {
                            // The preset views on one shared track, like
                            // every other set of options.
                            let mut v = self.view.current;
                            if ui_kit::segmented(ui, &mut v, &VIEW_NAMES) {
                                self.view.set_view(v);
                            }
                        }
                    });
                    toolbar_group(ui, "zoom", right, |ui| {
                        for (icon, label, f) in [(Icon::ZoomOut, "Zoom out", 1.0 / 1.25), (Icon::ZoomIn, "Zoom in", 1.25)] {
                            if ui_kit::icon_btn(ui, icon, label, true).clicked() {
                                self.view.zoom_by(f);
                            }
                        }
                        if ui_kit::btn_sm(ui, "Fit", true).on_hover_text("Fit the program (double-click the view)").clicked() {
                            self.view.follow_fit = true;
                            self.view.set_view(self.view.current);
                        }
                    });
                    toolbar_group(ui, "options", right, |ui| {
                        ui.menu_button(RichText::new("View options").text_style(egui::TextStyle::Small), |ui| self.view_options(ui));
                    });
                    // The narrow layout's console is a tab of the machine
                    // card, with its own Pop out: no Console button here to
                    // wrap onto a row of its own (VD-10).
                });
            });
            let rect = resp.response.rect;
            ui.ctx().accesskit_node_builder(ui.unique_id(), |n| {
                n.set_bounds(egui::accesskit::Rect { x0: rect.min.x.into(), y0: rect.min.y.into(), x1: rect.max.x.into(), y1: rect.max.y.into() });
            });
            rect
        });
        self.toolbar_rect = r.inner;
    }

    /// The preset views as one picker (narrow toolbar).
    fn view_picker(&mut self, ui: &mut egui::Ui) {
        let shown = VIEW_NAMES.iter().find(|(v, _)| *v == self.view.current).map(|(_, l)| *l).unwrap_or("3D");
        let mut pick = None;
        let r = egui::ComboBox::from_id_salt("view_preset").width(VIEW_PICKER_W).selected_text(RichText::new(shown).text_style(egui::TextStyle::Small)).show_ui(ui, |ui| {
            for (v, l) in VIEW_NAMES {
                if ui_kit::menu_option(ui, self.view.current == v, l).clicked() {
                    pick = Some(v);
                }
            }
        });
        r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("View: {shown}")));
        if let Some(v) = pick {
            self.view.set_view(v);
        }
    }

    fn view_options(&mut self, ui: &mut egui::Ui) {
        let cfg = self.cfg();
        self.view_background_picker(ui, &cfg);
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
                if ui_kit::choice(ui, lvl == v, t).clicked() {
                    self.cfg_set(json!({ "vis_light_level": v }));
                }
            }
        });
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
            // Save at one pixel per point of the display, so a Retina
            // display gives the same size as any other. The native scale,
            // not `pixels_per_point`: that includes the UI scale, and a shot
            // at 125% would shrink to 80% of the window (code L1).
            let ppp = ctx.native_pixels_per_point().unwrap_or(1.0);
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                let [w, h] = img.size;
                let bytes: Vec<u8> = img.pixels.iter().flat_map(|p| p.to_array()).collect();
                let r = image::RgbaImage::from_raw(w as u32, h as u32, bytes)
                    .ok_or_else(|| "bad image".to_string())
                    .map(|i| {
                        if ppp > 1.0 {
                            let (nw, nh) = ((w as f32 / ppp).round() as u32, (h as f32 / ppp).round() as u32);
                            image::imageops::resize(&i, nw, nh, image::imageops::FilterType::Lanczos3)
                        } else {
                            i
                        }
                    })
                    .and_then(|i| i.save(&path).map_err(|e| e.to_string()));
                *done.lock().unwrap() = Some(r);
                c2.request_repaint();
            })));
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
}
