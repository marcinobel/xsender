//! xsender's own settings, macros and history, stored under `$XSENDER_HOME`
//! (default `~/.xsender`).

use crate::controller::ToolChangeMode;
use crate::transport::Target;
use anyhow::{Context, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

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

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(default)]
pub struct ProbeConfig {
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
}

impl Default for ProbeConfig {
    fn default() -> Self {
        ProbeConfig {
            z_thickness: 15.0,
            xy_thickness: 10.0,
            bit_diameter: 6.35,
            fast_feed: 150.0,
            slow_feed: 75.0,
            distance: 30.0,
            retract: 2.0,
            xy_clearance: 15.0,
            xy_depth: 5.0,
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
    pub tool_change: ToolChangeMode,
    /// Safe Z for go-to moves, in mm below machine Z top (machine coordinates).
    pub safe_height: f64,
    /// Outline feed (mm/min); 0 = rapid.
    pub outline_feed: f64,
    pub automations: Automations,
    /// Park position in machine coordinates.
    pub park: Option<[f64; 3]>,
    /// Seconds to wait after a spindle start in start-from-line.
    pub spindle_delay_s: f64,
    /// "mm" or "inch" for display.
    pub units: String,
    pub dro_decimals: u8,
    /// "dark" or "light"
    pub theme: String,
    pub recent_files: Vec<String>,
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
}

impl Default for Config {
    fn default() -> Self {
        Config {
            last_target: None,
            auto_reconnect: false,
            machines: BTreeMap::new(),
            jog: JogConfig::default(),
            probe: ProbeConfig::default(),
            tool_change: ToolChangeMode::Pause,
            safe_height: 5.0,
            outline_feed: 0.0,
            automations: Automations::default(),
            park: None,
            spindle_delay_s: 3.0,
            units: "mm".into(),
            dro_decimals: 3,
            theme: "dark".into(),
            recent_files: vec![],
            laser_offset: [0.0, 0.0],
            shortcuts: default_shortcuts(),
            check_on_load: false,
            fallback_firmware: crate::protocol::Firmware::Grbl,
            trace_log: false,
            revert_wcs_at_end: false,
            confirm_zero: false,
        }
    }
}

pub fn default_shortcuts() -> BTreeMap<String, String> {
    [
        ("job_run", "Shift+Enter"),
        ("job_pause", "Space"),
        ("job_stop", "Escape"),
        ("jog_x_plus", "Right"),
        ("jog_x_minus", "Left"),
        ("jog_y_plus", "Up"),
        ("jog_y_minus", "Down"),
        ("jog_z_plus", "PageUp"),
        ("jog_z_minus", "PageDown"),
        ("jog_preset_next", "Shift+J"),
        ("zero_x", "Shift+Q"),
        ("zero_y", "Shift+W"),
        ("zero_z", "Shift+E"),
        ("zero_all", "Shift+R"),
        ("goto_zero_xy", "Shift+A"),
        ("home", "Shift+H"),
        ("unlock", "Shift+U"),
        ("file_open", "Shift+L"),
        ("view_3d", "Shift+1"),
        ("view_top", "Shift+2"),
        ("view_front", "Shift+3"),
        ("view_fit", "Shift+F"),
        ("feed_plus_10", "Shift+Plus"),
        ("feed_minus_10", "Shift+Minus"),
        ("command_palette", "Ctrl+K"),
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
}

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
