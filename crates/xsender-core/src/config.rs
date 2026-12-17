//! xsender's own settings, macros and history, stored under `$XSENDER_HOME`
//! (default `~/.xsender`).

use crate::controller::ToolChangeMode;
use crate::transport::Target;
use anyhow::{Context, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub fn home_dir() -> PathBuf {
    if let Ok(h) = std::env::var("XSENDER_HOME") {
        return PathBuf::from(h);
    }
    dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join(".xsender")
}

/// Safety rules for one machine (keyed by connection target).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default)]
pub struct MachinePolicy {
    /// Motion requested by an AI agent (MCP) waits for a person to approve it.
    pub agent_confirm_motion: bool,
    /// Refuse to run a job when the machine is not homed.
    pub require_homing: bool,
    /// Refuse to run a job whose toolpath leaves machine travel.
    pub block_out_of_bounds: bool,
    /// Longest single jog an agent may ask for, in mm.
    pub agent_max_jog_mm: f64,
    /// Seconds an approval request waits before it is refused.
    pub approval_timeout_s: u64,
}

impl Default for MachinePolicy {
    fn default() -> Self {
        MachinePolicy {
            agent_confirm_motion: true,
            require_homing: false,
            block_out_of_bounds: true,
            agent_max_jog_mm: 100.0,
            approval_timeout_s: 300,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct JogPreset {
    pub xy: f64,
    pub z: f64,
    pub a: f64,
    /// mm/min
    pub feed: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default)]
pub struct JogConfig {
    pub rapid: JogPreset,
    pub normal: JogPreset,
    pub precise: JogPreset,
    /// "rapid" | "normal" | "precise"
    pub active: String,
    /// Clamp jogs to machine travel when limits are known.
    pub clamp_to_limits: bool,
}

impl Default for JogConfig {
    fn default() -> Self {
        JogConfig {
            rapid: JogPreset { xy: 20.0, z: 10.0, a: 90.0, feed: 5000.0 },
            normal: JogPreset { xy: 5.0, z: 2.0, a: 10.0, feed: 3000.0 },
            precise: JogPreset { xy: 0.5, z: 0.1, a: 1.0, feed: 500.0 },
            active: "normal".into(),
            clamp_to_limits: true,
        }
    }
}

/// Kind of touch probe.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Default)]
#[serde(rename_all = "snake_case")]
pub enum PlateKind {
    /// Corner block: Z top plus two side walls (Z, XYZ, XY, X, Y).
    #[default]
    Standard,
    /// Z-only puck.
    ZOnly,
    /// 3D touch probe: the tip touches the stock directly.
    Probe3d,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default)]
pub struct ProbeConfig {
    pub plate: PlateKind,
    /// 3D probe ball tip diameter (mm).
    pub tip_diameter: f64,
    /// 3D probe: Z offset added to the touch (mm), e.g. tip length difference.
    pub z_offset: f64,
    /// Feed for moves between touches (mm/min); 0 = rapid.
    pub travel_feed: f64,
    /// Lift above the touch point when done (mm).
    pub final_retract: f64,
    /// Touch plate thickness under the bit (mm).
    pub z_thickness: f64,
    /// Plate wall thickness beside the stock edge (mm).
    pub xy_thickness: f64,
    /// Bit diameter used for XY probing (mm).
    pub bit_diameter: f64,
    pub fast_feed: f64,
    pub slow_feed: f64,
    /// Search distance (mm).
    pub distance: f64,
    /// Back-off between fast and slow touch (mm).
    pub retract: f64,
    /// Sideways clearance before an XY probe (mm).
    pub xy_clearance: f64,
    /// How far below the plate top to drop for XY probing (mm).
    pub xy_depth: f64,
    /// Stock corner last picked in the window's Probe tab, so it opens on
    /// the same corner. The `probe` operation takes its corner from its own
    /// arguments, not from here.
    pub corner: crate::generators::Corner,
}

impl Default for ProbeConfig {
    fn default() -> Self {
        ProbeConfig {
            plate: PlateKind::Standard,
            tip_diameter: 2.0,
            z_offset: 0.0,
            travel_feed: 0.0,
            final_retract: 5.0,
            z_thickness: 15.0,
            xy_thickness: 10.0,
            bit_diameter: 6.35,
            fast_feed: 150.0,
            slow_feed: 75.0,
            distance: 30.0,
            retract: 2.0,
            xy_clearance: 15.0,
            xy_depth: 5.0,
            corner: crate::generators::Corner::default(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default)]
pub struct Automations {
    pub on_start: String,
    pub on_pause: String,
    pub on_resume: String,
    pub on_stop: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default)]
pub struct Config {
    pub last_target: Option<Target>,
    pub auto_reconnect: bool,
    /// Per-machine safety rules, keyed by `Target` display string.
    pub machines: BTreeMap<String, MachinePolicy>,
    pub jog: JogConfig,
    pub probe: ProbeConfig,
    /// What happens at an M6 tool change in a job.
    pub toolchange: ToolChangeConfig,
    /// Rotary (A axis) settings and mode.
    pub rotary: RotaryConfig,
    /// Safe Z for go-to moves, in mm below machine Z top (machine coordinates).
    pub safe_height: f64,
    /// Outline feed (mm/min); 0 = rapid.
    pub outline_feed: f64,
    /// Laser mode: keep the laser on at this power (percent of $30) while it
    /// traces the outline; 0 = off.
    pub laser_outline_power: f64,
    pub automations: Automations,
    /// Park position in machine coordinates.
    pub park: Option<[f64; 3]>,
    /// Seconds to wait after a spindle start in start-from-line.
    pub spindle_delay_s: f64,
    /// Wait `spindle_delay_s` after every spindle start (M3/M4) in jobs and
    /// from the spindle buttons, so the spindle reaches speed before cutting.
    pub spindle_dwell: bool,
    /// Spindle speed range (rpm) written to $30/$31 when leaving laser mode.
    pub spindle_range: [f64; 2],
    /// Laser power range (S values) written to $30/$31 when entering laser mode.
    pub laser_range: [f64; 2],
    /// Show the spindle/laser and coolant panels on the Control tab.
    /// Save a copy of the firmware settings when connecting, on this schedule.
    pub settings_backup: BackupSchedule,
    /// Last backup time (Unix seconds) per machine.
    pub last_backup: std::collections::BTreeMap<String, u64>,
    /// Saved console commands.
    pub mdi: Vec<MdiCommand>,
    /// Quick macro bar above the console.
    pub macro_bar: bool,
    /// Pop-up messages: "timed", "until_closed" or "off".
    pub toast_mode: String,
    /// Seconds a timed pop-up stays (errors stay at least 10 s).
    pub toast_seconds: f64,
    /// Sound cues on or off.
    pub sounds_on: bool,
    /// Seconds without a status report before the link counts as lost (2–120).
    pub status_timeout_s: f64,
    /// Machine profile id (see `machine_profiles`).
    pub machine_profile: String,
    /// Window look: light colours instead of dark.
    pub ui_light: bool,
    /// Window size factor (0.75–2.0).
    pub ui_scale: f32,
    /// Ask before the window closes.
    pub ask_on_exit: bool,
    /// Keep the screen awake while a job runs.
    pub keep_awake: bool,
    /// No animations. `None` until the person picks: the window then follows
    /// the operating system's setting and saves it once.
    pub reduce_motion: Option<bool>,
    /// Screen reader: announce job progress every N percent (0 = off).
    pub announce_step: u32,
    /// Window layout: "auto" (narrow windows stack the panels), "wide" or "narrow".
    pub ui_layout: String,
    /// Window density: "comfortable" or "shop_floor" (bigger targets for
    /// gloves and reading from a distance).
    pub ui_density: String,
    /// The program card's big progress view (percent and time left) is open.
    pub big_progress: bool,
    /// Single cues switched off: job_done, alarm, tool_change, probe_ok, approval.
    pub sounds_off: Vec<String>,
    /// 3D view: light colours (older switch; `vis_background` wins when set).
    pub vis_light_theme: bool,
    /// 3D view background: "follow" (the window look), "dark" or "light".
    pub vis_background: String,
    /// 3D view: hide lines already cut.
    pub vis_hide_done: bool,
    /// 3D view: a colour for each tool.
    pub vis_tool_colours: bool,
    /// 3D view: lightweight mode shows "light" (box) or "off" (nothing).
    pub vis_light_level: String,
    pub show_spindle: bool,
    /// Spindle speed as a slider instead of a number box.
    pub spindle_slider: bool,
    pub show_coolant: bool,
    pub dro_decimals: u8,
    /// "dark" or "light"
    pub theme: String,
    pub recent_files: Vec<String>,
    /// Folder to watch for G-code files (empty = none).
    pub watch_dir: String,
    /// Laser offset from the spindle (mm), applied when switching to laser mode.
    pub laser_offset: [f64; 2],
    /// Keyboard shortcuts: action → key chord, e.g. "jog_x_plus" → "Shift+Right".
    pub shortcuts: BTreeMap<String, String>,
    pub check_on_load: bool,
    /// Firmware type to assume when a controller never identifies itself.
    pub fallback_firmware: crate::protocol::Firmware,
    /// Write all controller traffic to `<home>/logs/` for troubleshooting.
    pub trace_log: bool,
    /// Let M2/M30 leave the machine in G54 at job end (otherwise the work
    /// offset the job started in is put back).
    pub revert_wcs_at_end: bool,
    /// Ask before setting work zero from the window.
    pub confirm_zero: bool,
    /// All keyboard shortcuts on or off.
    pub shortcuts_enabled: bool,
    /// Actions whose shortcut is switched off (the binding is kept).
    pub shortcuts_disabled: Vec<String>,
    /// Hold a jog key or button this long (ms) to jog continuously.
    pub jog_hold_ms: u64,
    pub jog_a_step: f64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            last_target: None,
            auto_reconnect: false,
            machines: BTreeMap::new(),
            jog: JogConfig::default(),
            probe: ProbeConfig::default(),
            toolchange: ToolChangeConfig::default(),
            rotary: RotaryConfig::default(),
            safe_height: 5.0,
            outline_feed: 0.0,
            laser_outline_power: 0.0,
            automations: Automations::default(),
            park: None,
            spindle_delay_s: 3.0,
            spindle_dwell: false,
            spindle_range: [0.0, 24000.0],
            laser_range: [0.0, 1000.0],
            settings_backup: BackupSchedule::Off,
            last_backup: Default::default(),
            mdi: vec![],
            macro_bar: false,
            toast_mode: "timed".into(),
            toast_seconds: 5.0,
            sounds_on: true,
            status_timeout_s: 5.0,
            machine_profile: "generic".into(),
            ui_light: false,
            ui_scale: 1.0,
            ask_on_exit: true,
            keep_awake: true,
            reduce_motion: None,
            announce_step: 10,
            ui_layout: "auto".into(),
            ui_density: "comfortable".into(),
            big_progress: false,
            sounds_off: vec![],
            vis_light_theme: false,
            vis_background: "follow".into(),
            vis_hide_done: false,
            vis_tool_colours: true,
            vis_light_level: "light".into(),
            show_spindle: true,
            spindle_slider: false,
            show_coolant: true,
            dro_decimals: 3,
            theme: "dark".into(),
            recent_files: vec![],
            watch_dir: String::new(),
            laser_offset: [0.0, 0.0],
            shortcuts: default_shortcuts(),
            check_on_load: false,
            fallback_firmware: crate::protocol::Firmware::Grbl,
            trace_log: false,
            revert_wcs_at_end: false,
            confirm_zero: false,
            shortcuts_enabled: true,
            shortcuts_disabled: vec![],
            jog_hold_ms: 250,
            jog_a_step: 5.0,
        }
    }
}

/// Default key bindings. Keys follow gSender's defaults where it has one.
pub fn default_shortcuts() -> BTreeMap<String, String> {
    [
        // Jogging: Shift+arrows, Shift+PageUp/PageDown, Ctrl+4/6 for A.
        ("jog_x_plus", "Shift+Right"),
        ("jog_x_minus", "Shift+Left"),
        ("jog_y_plus", "Shift+Up"),
        ("jog_y_minus", "Shift+Down"),
        ("jog_z_plus", "Shift+PageUp"),
        ("jog_z_minus", "Shift+PageDown"),
        ("jog_a_plus", "Ctrl+6"),
        ("jog_a_minus", "Ctrl+4"),
        ("jog_xp_yp", ""),
        ("jog_xp_ym", ""),
        ("jog_xm_yp", ""),
        ("jog_xm_ym", ""),
        ("jog_stop", ""),
        ("jog_preset_rapid", "Shift+V"),
        ("jog_preset_normal", "Shift+C"),
        ("jog_preset_precise", "Shift+X"),
        ("jog_preset_next", "Shift+Z"),
        // Zeroing and go-to.
        ("zero_x", "Shift+Q"),
        ("zero_y", "Shift+W"),
        ("zero_z", "Shift+E"),
        ("zero_all", "Shift+R"),
        ("zero_a", "Shift+Y"),
        ("goto_zero_x", "Shift+A"),
        ("goto_zero_y", "Shift+S"),
        ("goto_zero_z", "Shift+D"),
        ("goto_zero_xy", "Shift+F"),
        ("goto_zero_a", "Shift+T"),
        // Machine.
        ("home", "Ctrl+Alt+H"),
        ("unlock", "Shift+U"),
        ("soft_reset", "Ctrl+X"),
        ("status_report", "Backtick"),
        ("feed_hold", ""),
        ("cycle_start", ""),
        ("spindle_cw", ""),
        ("spindle_ccw", ""),
        ("spindle_off", ""),
        ("coolant_mist", ""),
        ("coolant_flood", ""),
        ("coolant_off", ""),
        ("probe_start", ""),
        ("probe_confirm", ""),
        // Job and file.
        ("job_run", "Shift+Enter"),
        ("job_pause", "Space"),
        ("job_stop", "Escape"),
        ("file_open", "Shift+L"),
        ("file_unload", "Shift+K"),
        ("hold_toggle", "Ctrl+8"),
        ("clear_error", ""),
        // Overrides.
        ("feed_plus_10", "Shift+Plus"),
        ("feed_minus_10", "Shift+Minus"),
        ("feed_plus_1", ""),
        ("feed_minus_1", ""),
        ("feed_reset", ""),
        ("spindle_plus_10", ""),
        ("spindle_minus_10", ""),
        ("spindle_plus_1", ""),
        ("spindle_minus_1", ""),
        ("spindle_reset", ""),
        ("rapid_100", ""),
        ("rapid_50", ""),
        ("rapid_25", ""),
        // View.
        ("view_3d", "Shift+B"),
        ("view_top", "Shift+N"),
        ("view_front", "Shift+P"),
        ("view_right", "Shift+O"),
        ("view_fit", "Shift+I"),
        ("view_lightweight", "Shift+M"),
        ("view_left", ""),
        ("tool_change_ack", "Ctrl+Alt+Cmd+A"),
        ("rotary_toggle", "Ctrl+5"),
        ("view_cycle", ""),
        ("view_zoom_in", ""),
        ("view_zoom_out", ""),
        // Window.
        ("tab_control", ""),
        ("tab_probe", ""),
        ("tab_macros", ""),
        ("tab_tools", ""),
        ("tab_settings", ""),
        ("tab_info", ""),
        ("toggle_console", ""),
        ("shortcuts_toggle", "Shift+6"),
    ]
    .into_iter()
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .collect()
}

impl Config {
    pub fn path() -> PathBuf {
        home_dir().join("config.toml")
    }
    pub fn load() -> Config {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) -> Result<()> {
        let p = Self::path();
        std::fs::create_dir_all(p.parent().unwrap())?;
        std::fs::write(&p, toml::to_string_pretty(self)?).with_context(|| format!("write {}", p.display()))
    }
    pub fn policy(&self, target: Option<&Target>) -> MachinePolicy {
        target
            .and_then(|t| self.machines.get(&t.to_string()))
            .cloned()
            .unwrap_or_default()
    }

    /// These settings after "Reset preferences" (`config_reset`): the
    /// window's look, notifications and keyboard go back to their defaults,
    /// everything else stays (owner decision 2026-12-16). Listing what resets,
    /// not what stays, means a setting added later is kept until it is named
    /// here, so a reset never quietly changes how the machine is set up.
    pub fn with_preferences_reset(&self) -> Config {
        let d = Config::default();
        Config {
            // Look and window.
            ui_light: d.ui_light,
            ui_scale: d.ui_scale,
            ui_layout: d.ui_layout,
            ui_density: d.ui_density,
            reduce_motion: d.reduce_motion,
            announce_step: d.announce_step,
            ask_on_exit: d.ask_on_exit,
            keep_awake: d.keep_awake,
            big_progress: d.big_progress,
            theme: d.theme,
            dro_decimals: d.dro_decimals,
            show_spindle: d.show_spindle,
            show_coolant: d.show_coolant,
            spindle_slider: d.spindle_slider,
            macro_bar: d.macro_bar,
            vis_light_theme: d.vis_light_theme,
            vis_background: d.vis_background,
            vis_hide_done: d.vis_hide_done,
            vis_tool_colours: d.vis_tool_colours,
            vis_light_level: d.vis_light_level,
            // Notifications.
            toast_mode: d.toast_mode,
            toast_seconds: d.toast_seconds,
            sounds_on: d.sounds_on,
            sounds_off: d.sounds_off,
            // Keyboard.
            shortcuts: d.shortcuts,
            shortcuts_enabled: d.shortcuts_enabled,
            shortcuts_disabled: d.shortcuts_disabled,
            ..self.clone()
        }
    }

    /// Where `config_reset` saves the preferences it is about to reset: in
    /// `dir`, one file per reset (`at_ms` in Unix milliseconds).
    pub fn reset_export_path(dir: &Path, at_ms: u64) -> PathBuf {
        Self::reset_export_name(dir, at_ms, 1)
    }

    /// The `n`th name for a copy made at `at_ms`: the first has no number,
    /// later ones end in `-2`, `-3`…
    fn reset_export_name(dir: &Path, at_ms: u64, n: u32) -> PathBuf {
        let stamp = format!("{}.{:03}", utc_stamp(at_ms / 1000).replace(' ', "_").replace(':', "-"), at_ms % 1000);
        let again = if n > 1 { format!("-{n}") } else { String::new() };
        dir.join(format!("{RESET_EXPORT_PREFIX}{stamp}{again}.toml"))
    }

    /// Saves these preferences in `dir` (made when missing) before a reset,
    /// and returns the file. An earlier copy is never written over: a name
    /// already taken gets a number, and after [`RESET_EXPORT_TRIES`] names
    /// it is an error, so no copy and no reset.
    pub fn save_reset_export(&self, dir: &Path, at_ms: u64) -> Result<PathBuf> {
        use std::io::Write;
        let text = toml::to_string_pretty(self)?;
        std::fs::create_dir_all(dir).with_context(|| format!("make the folder {}", dir.display()))?;
        for n in 1..=RESET_EXPORT_TRIES {
            let export = Self::reset_export_name(dir, at_ms, n);
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&export) {
                Ok(mut f) => {
                    f.write_all(text.as_bytes()).with_context(|| format!("save the preferences to {} before the reset", export.display()))?;
                    return Ok(export);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e).with_context(|| format!("save the preferences to {} before the reset", export.display())),
            }
        }
        anyhow::bail!("save the preferences before the reset: {} copies from this moment exist already in {}", RESET_EXPORT_TRIES, dir.display())
    }
}

/// Start of the file name `config_reset` saves the old preferences under.
pub const RESET_EXPORT_PREFIX: &str = "config-before-reset-";

/// Names `config_reset` tries for copies made in the same millisecond.
const RESET_EXPORT_TRIES: u32 = 100;

/// What "Reset preferences" sets back to defaults, in the window's words
/// (see [`Config::with_preferences_reset`]).
pub const PREFERENCES_RESET: [&str; 3] = ["Look, size, layout and 3D view", "Notifications and sounds", "Keyboard shortcuts"];

/// What "Reset preferences" keeps, in the window's words.
pub const PREFERENCES_KEPT: [&str; 8] = [
    "Machine safety rules",
    "Probe plate and probing",
    "Tool change and rotary",
    "Machine profile, park position and safe height",
    "Spindle and laser ranges",
    "Saved commands",
    "Jogging, jobs and connection",
    "Firmware backups",
];

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct Macro {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub gcode: String,
}

pub fn load_macros() -> Vec<Macro> {
    std::fs::read_to_string(home_dir().join("macros.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_macros(m: &[Macro]) -> Result<()> {
    std::fs::create_dir_all(home_dir())?;
    std::fs::write(home_dir().join("macros.json"), serde_json::to_string_pretty(m)?)?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct HistoryEntry {
    /// Unix seconds.
    pub at: u64,
    /// "job" | "alarm" | "error"
    pub kind: String,
    pub name: String,
    pub state: String,
    pub seconds: f64,
    pub machine: String,
}

pub fn append_history(e: &HistoryEntry) {
    use std::io::Write;
    let _ = std::fs::create_dir_all(home_dir());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(home_dir().join("history.jsonl")) {
        let _ = writeln!(f, "{}", serde_json::to_string(e).unwrap_or_default());
    }
}

pub fn read_history() -> Vec<HistoryEntry> {
    std::fs::read_to_string(home_dir().join("history.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

pub fn clear_history() -> Result<()> {
    let p = home_dir().join("history.jsonl");
    if p.exists() {
        std::fs::remove_file(p)?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct MaintenanceTask {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Due after this many hours of cutting.
    pub interval_hours: f64,
    /// Cutting hours counted since the last reset.
    #[serde(default)]
    pub hours_since_reset: f64,
}

pub fn load_maintenance() -> Vec<MaintenanceTask> {
    std::fs::read_to_string(home_dir().join("maintenance.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| {
            vec![
                MaintenanceTask { name: "Lubricate rails".into(), description: "Clean and oil linear guides and lead screws.".into(), interval_hours: 40.0, hours_since_reset: 0.0 },
                MaintenanceTask { name: "Check belts and couplers".into(), description: "Check tension and set screws.".into(), interval_hours: 80.0, hours_since_reset: 0.0 },
                MaintenanceTask { name: "Spindle brushes / bearings".into(), description: "Inspect spindle wear.".into(), interval_hours: 200.0, hours_since_reset: 0.0 },
            ]
        })
}

pub fn save_maintenance(m: &[MaintenanceTask]) -> Result<()> {
    std::fs::create_dir_all(home_dir())?;
    std::fs::write(home_dir().join("maintenance.json"), serde_json::to_string_pretty(m)?)?;
    Ok(())
}


/// How often to save a copy of the firmware settings when connecting.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BackupSchedule {
    #[default]
    Off,
    EveryConnect,
    Daily,
    Weekly,
    Monthly,
}

impl BackupSchedule {
    pub fn interval_secs(self) -> Option<u64> {
        match self {
            BackupSchedule::Off => None,
            BackupSchedule::EveryConnect => Some(0),
            BackupSchedule::Daily => Some(86_400),
            BackupSchedule::Weekly => Some(7 * 86_400),
            BackupSchedule::Monthly => Some(30 * 86_400),
        }
    }
}

/// A file-name-safe form of a machine key ("tcp 127.0.0.1:23" → "tcp_127.0.0.1_23").
pub fn machine_file(key: &str) -> String {
    key.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect()
}

/// Settings snapshot taken at the first connection to a machine.
pub fn load_snapshot(key: &str) -> Option<std::collections::BTreeMap<u32, String>> {
    let t = std::fs::read_to_string(home_dir().join("snapshots").join(format!("{}.json", machine_file(key)))).ok()?;
    serde_json::from_str(&t).ok()
}

pub fn save_snapshot(key: &str, s: &std::collections::BTreeMap<u32, String>) -> Result<()> {
    let d = home_dir().join("snapshots");
    std::fs::create_dir_all(&d)?;
    std::fs::write(d.join(format!("{}.json", machine_file(key))), serde_json::to_string_pretty(s)?)?;
    Ok(())
}

/// "2026-12-08 14:03:05" (UTC) from Unix seconds.
pub fn utc_stamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}", rem / 3600, (rem / 60) % 60, rem % 60)
}

#[cfg(test)]
mod stamp_tests {
    #[test]
    fn tool_change_strategies_map_to_controller_modes() {
        use super::{TcStrategy, ToolChangeConfig};
        use crate::controller::ToolChangeMode as M;
        let c = |strategy, passthrough| ToolChangeConfig { strategy, passthrough, ..Default::default() }.controller_mode();
        assert_eq!(c(TcStrategy::Ignore, false), M::Ignore);
        assert_eq!(c(TcStrategy::Ignore, true), M::Passthrough);
        for s in [TcStrategy::Pause, TcStrategy::Standard, TcStrategy::Flexible, TcStrategy::FixedSensor, TcStrategy::Code] {
            assert_eq!(c(s, false), M::Pause);
            assert_eq!(c(s, true), M::PauseAndSend);
        }
    }

    #[test]
    fn utc_stamp_reads_dates() {
        assert_eq!(super::utc_stamp(0), "1970-01-01 00:00:00");
        assert_eq!(super::utc_stamp(1_796_738_585), "2026-12-08 14:03:05");
        assert_eq!(super::machine_file("tcp 127.0.0.1:23"), "tcp_127.0.0.1_23");
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct MdiCommand {
    pub name: String,
    pub command: String,
}

/// Tool change strategy (close to gSender's choices).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Default)]
#[serde(rename_all = "snake_case")]
pub enum TcStrategy {
    /// Drop M6 and keep going.
    Ignore,
    /// Pause; the person changes the tool and sets Z themself.
    #[default]
    Pause,
    /// Pause; change the tool; probe the work surface with the touch plate (or zero by hand).
    Standard,
    /// Pause; measure the old tool on a plate kept off the work, change, measure again; Z is shifted by the difference.
    Flexible,
    /// Like flexible, but on a fixed tool sensor at a known machine position.
    FixedSensor,
    /// Run your own G-code before and after the change.
    Code,
}

/// First tool change of a job with a fixed sensor and no reference yet.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Default)]
#[serde(rename_all = "snake_case")]
pub enum FirstTool {
    /// Measure the old tool, change, measure the new one.
    #[default]
    FullWizard,
    /// Only measure the new tool's length (it becomes the reference).
    ProbeOnly,
    /// Ask each time.
    Prompt,
}

/// Where the rotary motor is plugged in.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum RotaryPort {
    /// A axis when the board reports one (AXS or $103), else the Y port.
    #[default]
    Auto,
    /// A real A axis (4-axis board, e.g. TwoTrees TTC450 Ultra, TTC6050).
    AAxis,
    /// The rotary replaces the Y motor (3-axis grbl boards): A moves are sent as Y.
    YPort,
}

/// See [`RotaryConfig::unwritten`]. Each value waits on its own: one a person
/// never saved must not be offered for writing.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default)]
pub struct UnwrittenRotary {
    pub resolution: Option<f64>,
    pub max_rate: Option<f64>,
}

/// Rotary (A axis) settings.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default)]
pub struct RotaryConfig {
    /// Rotary mode is on.
    pub enabled: bool,
    /// Show the Rotary page in Tools.
    pub show_tab: bool,
    pub port: RotaryPort,
    /// Steps per degree of the rotary ($103 on an A axis, $101 on the Y port).
    pub resolution: f64,
    /// Maximum speed in degrees per minute ($113 or $111).
    pub max_rate: f64,
    /// Y port: keep soft limits ($20) on in rotary mode.
    pub force_soft_limits: bool,
    /// Y port: keep hard limits ($21) on in rotary mode.
    pub force_hard_limits: bool,
    /// Height of the touched surface above the rotation axis for the rotary
    /// Z probe (mm). For a round stock of diameter D this is D/2.
    pub probe_z_offset: f64,
    /// 3D view: shift Z by half the cylinder diameter for files zeroed on the
    /// stock surface (diameter read from a "Cylinder Dia:" comment).
    pub diameter_offset: bool,
    /// Y port: firmware values saved when rotary mode started ($101 $111 $20 $21).
    pub saved: std::collections::BTreeMap<String, String>,
    /// Values a person saved while no board was connected, until they are
    /// written to one. Rotary mode does not replace them with the board's.
    pub unwritten: UnwrittenRotary,
}

impl Default for RotaryConfig {
    fn default() -> Self {
        RotaryConfig {
            enabled: false,
            show_tab: false,
            port: RotaryPort::Auto,
            resolution: 19.75308642,
            max_rate: 8000.0,
            force_soft_limits: false,
            force_hard_limits: false,
            probe_z_offset: 39.0,
            diameter_offset: false,
            saved: Default::default(),
            unwritten: Default::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default)]
pub struct ToolChangeConfig {
    pub strategy: TcStrategy,
    /// Also send M6 to the controller as it is.
    pub passthrough: bool,
    /// Pause: no message. Code: run before and after code without waiting.
    pub skip_dialog: bool,
    pub first_tool: FirstTool,
    /// Fixed sensor: offer a move to a handy place for changing the tool.
    pub move_to_manual: bool,
    /// Machine coordinates of the handy place.
    pub manual_position: [f64; 3],
    /// Machine coordinates above the fixed tool sensor (Z = where probing starts).
    pub sensor_position: [f64; 3],
    /// Machine Z to travel at (negative: below the top).
    pub safe_z: f64,
    /// Code strategy: before the change.
    pub pre_code: String,
    /// Code strategy: after the change.
    pub post_code: String,
}

impl Default for ToolChangeConfig {
    fn default() -> Self {
        ToolChangeConfig {
            strategy: TcStrategy::Pause,
            passthrough: false,
            skip_dialog: false,
            first_tool: FirstTool::FullWizard,
            move_to_manual: false,
            manual_position: [0.0, 0.0, -5.0],
            sensor_position: [0.0, 0.0, -5.0],
            safe_z: -5.0,
            pre_code: String::new(),
            post_code: String::new(),
        }
    }
}

impl ToolChangeConfig {
    /// What the controller does with an M6 line.
    pub fn controller_mode(&self) -> ToolChangeMode {
        match (self.strategy, self.passthrough) {
            (TcStrategy::Ignore, false) => ToolChangeMode::Ignore,
            (TcStrategy::Ignore, true) => ToolChangeMode::Passthrough,
            (_, false) => ToolChangeMode::Pause,
            (_, true) => ToolChangeMode::PauseAndSend,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generators::Corner;

    /// The window's own settings survive the settings file (TOML), set and
    /// unset: an unset "reduce motion" stays unset, so the window can still
    /// follow the operating system.
    #[test]
    fn window_settings_survive_the_settings_file() {
        let fresh = Config::default();
        let back: Config = toml::from_str(&toml::to_string_pretty(&fresh).unwrap()).unwrap();
        assert_eq!(back.reduce_motion, None);
        assert_eq!((back.ui_density.as_str(), back.vis_background.as_str(), back.big_progress), ("comfortable", "follow", false));
        assert_eq!(back.probe.corner, Corner::FrontLeft);

        let set = Config {
            ui_density: "shop_floor".into(),
            vis_background: "light".into(),
            reduce_motion: Some(false),
            big_progress: true,
            probe: ProbeConfig { corner: Corner::BackRight, ..ProbeConfig::default() },
            ..Config::default()
        };
        let back: Config = toml::from_str(&toml::to_string_pretty(&set).unwrap()).unwrap();
        assert_eq!(back, set);
        // A settings file from before these fields still loads, with defaults.
        let old: Config = toml::from_str("ui_light = true\n[probe]\nz_thickness = 12.0\n").unwrap();
        assert_eq!((old.ui_density.as_str(), old.reduce_motion, old.probe.corner, old.probe.z_thickness), ("comfortable", None, Corner::FrontLeft, 12.0));
    }

    /// Two resets in one second get two names (review R1-M6, R5-m4).
    #[test]
    fn reset_export_name_has_milliseconds() {
        let dir = Path::new("/x");
        let (a, b) = (Config::reset_export_path(dir, 1_796_738_585_001), Config::reset_export_path(dir, 1_796_738_585_002));
        assert_ne!(a, b, "same second, different milliseconds");
        assert_eq!(a, dir.join("config-before-reset-2026-12-08_14-03-05.001.toml"));
    }

    /// A copy already saved under the name is never written over: the
    /// old preferences in it stay, and this copy goes to a new file.
    #[test]
    fn reset_export_never_overwrites_a_copy() {
        let dir = tempfile::tempdir().unwrap();
        let at = 1_796_738_585_001;
        let first = Config::reset_export_path(dir.path(), at);
        std::fs::write(&first, "earlier copy").unwrap();
        let c = Config { dro_decimals: 1, ..Config::default() };
        let saved = c.save_reset_export(dir.path(), at).unwrap();
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "earlier copy", "the earlier copy stays");
        assert_ne!(saved, first);
        assert!(saved.file_name().unwrap().to_string_lossy().starts_with(RESET_EXPORT_PREFIX), "{saved:?}");
        let back: Config = toml::from_str(&std::fs::read_to_string(&saved).unwrap()).unwrap();
        assert_eq!(back, c, "this copy holds these preferences");
    }

    /// The xsender folder may not exist yet: the copy creates it.
    #[test]
    fn reset_export_creates_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("new-home");
        let saved = Config::default().save_reset_export(&home, 1_796_738_585_001).unwrap();
        assert_eq!(saved.parent(), Some(home.as_path()));
        assert!(saved.is_file(), "{saved:?}");
    }
}
