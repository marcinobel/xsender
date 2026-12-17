//! The operation catalogue: every action xsender can take, in one place.
//!
//! The CLI, the MCP server and the desktop UI all call [`Service::call`] with an
//! operation name and JSON arguments, so what one front end can do, all can.
//! Agent calls ([`Origin::Agent`]) pass through the approval gate for motion.

use crate::codes;
use crate::config::{self, Config, HistoryEntry, Macro, MachinePolicy, MaintenanceTask};
use crate::controller::{Controller, Event, JobSpec, Mark, RunOptions};
use crate::generators::{self, Corner, OutlineStyle, ProbeKind, ProbeStep, SurfacingParams};
use crate::protocol::{self, rt};
use crate::safety::{self, Preflight, Risk, ZeroTracker};
use crate::state::{ConnState, JobState, MachineState};
use crate::transport::{self, Target};
use anyhow::{anyhow, bail, Context, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use tokio::sync::oneshot;
use xsender_gcode::{fmt_num, AnalyzeOptions, FileInfo, Segment};

/// Who is asking.
mod toolchange;
mod rotary;
pub use rotary::{a_to_y, program_a_to_y, rotary_surfacing, track_holes, RotarySurfacingParams, TrackHolesParams, TrackLayout};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Ui,
    Cli,
    Agent,
}

/// One entry of the catalogue.
#[derive(Debug, Clone, Serialize)]
pub struct OpSpec {
    pub name: &'static str,
    pub summary: &'static str,
    /// Default risk; some operations raise or lower it from their arguments.
    pub risk: Risk,
    /// False for operations an agent must never call (approving its own requests,
    /// changing safety rules).
    pub agent_allowed: bool,
    pub schema: Value,
}

fn schema<T: JsonSchema>() -> Value {
    serde_json::to_value(schemars::schema_for!(T)).unwrap_or(json!({"type": "object"}))
}

#[derive(Debug, Deserialize, JsonSchema, Default)]
pub struct NoArgs {}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ConnectArgs {
    /// Serial port, e.g. /dev/tty.usbmodem1101 or COM3.
    pub port: Option<String>,
    /// Baud rate for serial (default 115200).
    pub baud: Option<u32>,
    /// host:port for a network controller or the simulator.
    pub tcp: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct AxesArgs {
    /// Axis letters, e.g. "XYZ", "XY", "Z". Default: all.
    pub axes: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LineArgs {
    /// One G-code line or $ command.
    pub line: String,
    /// Seconds to wait for the reply (default 30).
    pub timeout_s: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LimitArgs {
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct JogArgs {
    /// Relative distances in mm.
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub z: Option<f64>,
    /// Rotary A axis, in degrees (not clamped: rotary axes have no travel limit).
    pub a: Option<f64>,
    /// Feed in mm/min (default: active jog preset).
    pub feed: Option<f64>,
    /// Wait until the move finishes (default true).
    pub wait: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct JogContinuousArgs {
    /// One axis: "x", "y", "z" or "a" (with `direction`). Or give x/y/z/a signs instead.
    pub axis: Option<String>,
    /// +1 or -1 for `axis`.
    pub direction: Option<f64>,
    /// Direction signs per axis (+1, -1 or 0) for diagonal jogs.
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub z: Option<f64>,
    pub a: Option<f64>,
    pub feed: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GotoArgs {
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub z: Option<f64>,
    /// Coordinates are machine coordinates (G53) instead of work coordinates.
    #[serde(default)]
    pub machine: bool,
    /// Feed in mm/min; omitted = rapid.
    pub feed: Option<f64>,
    /// Coordinates are distances from the current work position.
    #[serde(default)]
    pub relative: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ExportArgs {
    pub path: String,
    /// "json" (default, can be imported) or "html" (a printable table).
    pub format: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CornerArgs {
    /// back_left, back_right, front_left or front_right (seen from the front of the machine).
    pub corner: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetPosArgs {
    /// Make the current position read these work coordinates.
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub z: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WcsArgs {
    /// 1 = G54 ... 6 = G59
    pub wcs: u8,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct OverrideArgs {
    /// "feed", "rapid" or "spindle"
    pub target: String,
    /// "reset", "plus10", "minus10", "plus1", "minus1"; for rapid: "100", "50", "25".
    /// Or give `value` (percent) instead.
    pub action: Option<String>,
    pub value: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SpindleArgs {
    /// "cw", "ccw" or "off"
    pub state: String,
    pub rpm: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CoolantArgs {
    pub flood: Option<bool>,
    pub mist: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LaserTestArgs {
    /// Spindle S value (power) for the test.
    pub power: f64,
    /// Seconds to fire.
    pub seconds: f64,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SettingsManyArgs {
    /// Setting number → new value.
    pub values: std::collections::BTreeMap<u32, String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct KeyArgs {
    pub key: u32,
}

/// "1000.000" and "1000" are the same setting value.
fn same_value(a: &str, b: &str) -> bool {
    match (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
        (Ok(x), Ok(y)) => (x - y).abs() < 1e-9,
        _ => a.trim() == b.trim(),
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct NumberArgs {
    pub number: u32,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct EnabledArgs {
    pub enabled: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PathArgs {
    pub path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TextFileArgs {
    pub name: String,
    pub gcode: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FileLinesArgs {
    /// 1-based first line (default 1).
    pub from: Option<usize>,
    /// Number of lines (default 50, max 2000).
    pub count: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FileSaveArgs {
    /// Path to write; default the loaded file's path.
    pub path: Option<String>,
    /// New program text; default the loaded program.
    pub gcode: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DryRunArgs {
    /// Also stream the file through controller check mode ($C) to catch errors.
    #[serde(default)]
    pub check: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RunArgs {
    /// 1-based line to start from (default 1). Modal state is restored first.
    pub start_line: Option<usize>,
    /// Run even when the pre-run check blocks (not available to agents).
    #[serde(default)]
    pub force: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct OutlineArgs {
    /// "square" (default) or "detailed"
    pub style: Option<OutlineStyle>,
    /// mm/min; 0 = rapid. Default from settings.
    pub feed: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ProbeArgs {
    /// z, xyz, xy, x or y
    pub kind: ProbeKind,
    /// Stock corner the plate sits on (default front_left).
    pub corner: Option<Corner>,
    /// Override plate Z thickness (mm).
    pub z_thickness: Option<f64>,
    /// Override plate XY wall thickness (mm).
    pub xy_thickness: Option<f64>,
    /// Override bit diameter (mm).
    pub bit_diameter: Option<f64>,
    /// Override the probe type: standard, z_only or probe3d.
    pub plate: Option<config::PlateKind>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct NameArgs {
    pub name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct MacroSaveArgs {
    pub name: String,
    pub gcode: String,
    pub description: Option<String>,
    /// The macro's old name when it is renamed.
    pub old_name: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TcStepArgs {
    pub step: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RotaryModeArgs {
    /// true = rotary mode on, false = off.
    pub on: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RotarySettingsArgs {
    /// Steps per degree ($103 on an A axis, $101 on the Y port in rotary mode).
    pub resolution: Option<f64>,
    /// Maximum speed in degrees per minute ($113 or $111).
    pub max_rate: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RotarySurfacingArgs {
    #[serde(flatten)]
    pub params: RotarySurfacingParams,
    /// Load the program (default true).
    pub load: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TrackHolesArgs {
    #[serde(flatten)]
    pub params: TrackHolesParams,
    /// Load the program (default true).
    pub load: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ProfileSetArgs {
    /// Profile id from `machine_profiles`.
    pub id: String,
    /// Also write the profile's firmware values (default false).
    #[serde(default)]
    pub apply_settings: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RotaryCenterArgs {
    /// Height of the stock top above the rotation axis (mm); default rotary.probe_z_offset.
    pub offset: Option<f64>,
    /// How far out to go on each side before touching (mm, default 32).
    pub reach: Option<f64>,
    /// How far below the top the side touches happen (mm, default 3).
    pub below: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RotaryProbeArgs {
    /// Height of the touched surface above the rotation axis (mm); default
    /// from settings (rotary.probe_z_offset). For round stock: diameter / 2.
    pub offset: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TcContinueArgs {
    /// Go on even if Z for the new tool was not set.
    pub force: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct KindArgs {
    pub kind: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct MdiArgs {
    pub name: String,
    pub command: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct MacroMoveArgs {
    pub name: String,
    /// New place in the list (0 = first).
    pub index: usize,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FilterArgs {
    /// Text to match in setting number, name or help.
    pub filter: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SettingsSetArgs {
    /// Setting number, e.g. 110.
    pub key: u32,
    /// New value; a number or a string.
    #[serde(deserialize_with = "string_or_number")]
    #[schemars(with = "String")]
    pub value: String,
}

fn string_or_number<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<String, D::Error> {
    match Value::deserialize(d)? {
        Value::String(s) => Ok(s),
        Value::Number(n) => Ok(n.to_string()),
        Value::Bool(b) => Ok(if b { "1".into() } else { "0".into() }),
        other => Err(serde::de::Error::custom(format!("expected a number or string, got {other}"))),
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PatchArgs {
    /// JSON object merged into the stored settings.
    pub patch: Value,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PolicySetArgs {
    /// Machine key (connection string); default the connected machine.
    pub machine: Option<String>,
    pub policy: MachinePolicy,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SurfacingArgs {
    #[serde(flatten)]
    pub params: SurfacingParams,
    /// Load the result as the current file (default true).
    pub load: Option<bool>,
    /// Start at the machine's current X/Y instead of work zero.
    pub from_current: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CalibrateArgs {
    /// "x", "y" or "z"
    pub axis: String,
    /// Distance the machine was told to move (mm).
    pub commanded_mm: f64,
    /// Distance it really moved (mm), measured.
    pub measured_mm: f64,
    /// Write the new steps/mm to the firmware.
    #[serde(default)]
    pub apply: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SquaringArgs {
    /// Measured diagonal from point 1 to point 3 (mm).
    pub diagonal_a: f64,
    /// Measured diagonal from point 2 to point 4 (mm).
    pub diagonal_b: f64,
    /// Side lengths of the marked rectangle (mm).
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CodeArgs {
    pub code: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct IdArgs {
    pub id: u64,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct MaintenanceArgs {
    pub tasks: Vec<MaintenanceTask>,
}

/// Every operation, in catalogue order.
pub fn catalog() -> Vec<OpSpec> {
    use Risk::*;
    macro_rules! op {
        ($name:literal, $args:ty, $risk:expr, $agent:expr, $sum:literal) => {
            OpSpec { name: $name, summary: $sum, risk: $risk, agent_allowed: $agent, schema: schema::<$args>() }
        };
    }
    vec![
        op!("ports_list", NoArgs, Safe, true, "List serial/USB ports."),
        op!("connect", ConnectArgs, Safe, true, "Connect to a controller by serial port or TCP address (default: last used)."),
        op!("disconnect", NoArgs, Safe, true, "Disconnect from the controller. Stops the machine first when it moves, holds, runs a job or has the spindle on."),
        op!("status", NoArgs, Safe, true, "Full machine state: connection, position, job, alarm, loaded file, pending approvals."),
        op!("home", AxesArgs, Motion, true, "Home the machine ($H) or single axes ($HX...)."),
        op!("unlock", NoArgs, Safe, true, "Clear an alarm lock ($X). Use only when the position is known to be right."),
        op!("soft_reset", NoArgs, Safe, true, "Soft reset the controller (stops everything immediately)."),
        op!("feed_hold", NoArgs, Safe, true, "Feed hold: decelerate and pause motion."),
        op!("cycle_start", NoArgs, Motion, true, "Cycle start: resume from a hold."),
        op!("sleep", NoArgs, Safe, true, "Put the controller to sleep ($SLP)."),
        op!("status_full", NoArgs, Safe, true, "Ask for a complete status report now (grblHAL 0x87; '?' on grbl)."),
        op!("reboot", NoArgs, Settings, true, "Reboot a grblHAL controller ($REBOOT)."),
        op!("steppers_lock", EnabledArgs, Settings, true, "Keep stepper motors powered when idle ($1=255), or restore the previous idle delay."),
        op!("firmware_info", NoArgs, Safe, true, "Firmware type (detected or assumed), version, options, and grblHAL setting groups."),
        op!("console_send", LineArgs, Safe, true, "Send one line to the controller and return its reply. Motion lines need approval for agents."),
        op!("console_log", LimitArgs, Safe, true, "Recent console traffic (sent and received)."),
        op!("jog", JogArgs, Motion, true, "Jog by a relative distance (mm). Clamped to machine travel."),
        op!("jog_continuous", JogContinuousArgs, Motion, false, "Start a continuous jog that stops unless jog_keepalive is called every 0.5 s (UI hold-to-jog)."),
        op!("jog_keepalive", NoArgs, Safe, false, "Keep a continuous jog going."),
        op!("jog_stop", NoArgs, Safe, true, "Cancel any jog now."),
        op!("goto", GotoArgs, Motion, true, "Move to a position. Lifts to safe height first, then XY, then Z."),
        op!("goto_zero", AxesArgs, Motion, true, "Move to work zero on the given axes (default XY), safe height first."),
        op!("goto_corner", CornerArgs, Motion, true, "Rapid to a machine corner (back_left, back_right, front_left, front_right) at safe height."),
        op!("park", NoArgs, Motion, true, "Move to the saved park position."),
        op!("park_set", NoArgs, Safe, true, "Save the current machine position as the park position."),
        op!("zero", AxesArgs, Safe, true, "Set work zero at the current position for the given axes (default all)."),
        op!("set_position", SetPosArgs, Safe, true, "Make the current position read the given work coordinates."),
        op!("wcs_select", WcsArgs, Safe, true, "Select work coordinate system 1-6 (G54-G59)."),
        op!("offsets", NoArgs, Safe, true, "Read all work offsets ($#)."),
        op!("override", OverrideArgs, Safe, true, "Feed, rapid or spindle override."),
        op!("spindle", SpindleArgs, Motion, true, "Spindle on (cw/ccw) at rpm, or off."),
        op!("coolant", CoolantArgs, Motion, true, "Flood/mist coolant on or off."),
        op!("laser_test", LaserTestArgs, Motion, true, "Fire the laser at low power for a few seconds (laser mode)."),
        op!("laser_mode", EnabledArgs, Settings, true, "Switch laser mode ($32) on or off. Swaps the $30/$31 range between the spindle and laser ranges and applies the laser offset."),
        op!("spindles_list", NoArgs, Safe, true, "Spindles the controller offers (grblHAL $spindles)."),
        op!("spindle_select", NumberArgs, Settings, true, "Make another spindle active (grblHAL M104 Qn)."),
        op!("file_load", PathArgs, Safe, true, "Load a G-code file from disk and analyse it."),
        op!("file_load_text", TextFileArgs, Safe, true, "Load G-code given as text."),
        op!("file_info", NoArgs, Safe, true, "Loaded file summary: size, bounds, time, tools, warnings."),
        op!("file_lines", FileLinesArgs, Safe, true, "Read lines of the loaded program."),
        op!("file_text", NoArgs, Safe, false, "Whole loaded program as text, with its revision (for viewers)."),
        op!("file_save", FileSaveArgs, Safe, true, "Save (edited) G-code to disk and reload it."),
        op!("file_unload", NoArgs, Safe, true, "Unload the current file."),
        op!("recent_files", NoArgs, Safe, true, "Recently loaded files."),
        op!("watch_files", NoArgs, Safe, true, "G-code files in the watch folder (setting `watch_dir`), newest first."),
        op!("file_reload", NoArgs, Safe, true, "Read the loaded file again from disk (after an edit in another program)."),
        op!("job_dry_run", DryRunArgs, Safe, true, "Pre-run check with no motion: work envelope, machine limits, warnings; optional controller check mode."),
        op!("job_run", RunArgs, Motion, true, "Run the loaded file (optionally from a line). Blocked if the pre-run check fails."),
        op!("job_pause", NoArgs, Safe, true, "Pause the job (feed hold)."),
        op!("job_resume", NoArgs, Motion, true, "Resume a paused job."),
        op!("job_stop", NoArgs, Safe, true, "Stop the job, or any other move: hold, wait until the machine is at rest, then reset."),
        op!("job_status", NoArgs, Safe, true, "Job progress: state, lines, time, pause reason, errors."),
        op!("job_outline", OutlineArgs, Motion, true, "Trace the job outline at safe height."),
        op!("probe", ProbeArgs, Motion, true, "Probe with a touch plate: z, xyz, xy, x or y. Sets work zero."),
        op!("probe_plan", ProbeArgs, Safe, true, "The probing routine as G-code lines and a preview path, without moving."),
        op!("probe_test", NoArgs, Safe, true, "Report whether the probe input is triggered now (continuity check)."),
        op!("macro_list", NoArgs, Safe, true, "List macros."),
        op!("macro_save", MacroSaveArgs, Safe, true, "Create or replace a macro."),
        op!("macro_delete", NameArgs, Safe, true, "Delete a macro."),
        op!("macro_run", NameArgs, Motion, true, "Run a macro. `[expr]` is math with names posx/posy/posz, mposx…, xmin/xmax…, tool, feedrate, spindle, modal.units/distance/wcs/plane/spindle/coolant and saved globals; `%name = expr` saves a global; `%wait` waits for idle; `%if expr` / `%else` / `%endif`."),
        op!("macro_move", MacroMoveArgs, Safe, true, "Move a macro to another place in the list."),
        op!("rotary_status", NoArgs, Safe, true, "Rotary: mode on or off, wiring (a_axis or y_port), whether A moves go to the Y motor, steps per degree, speed, A position and the loaded file's rotary kind."),
        op!("rotary_mode", RotaryModeArgs, Settings, true, "Turn rotary mode on or off. Y port: writes the rotary values into $101/$111/$20/$21 (saved and put back when off) and sends A moves as Y. A axis: keeps the board's own $103/$113 and writes nothing (save new values with rotary_settings)."),
        op!("rotary_settings", RotarySettingsArgs, Settings, true, "Set rotary steps per degree and maximum speed (degrees/min); written to the firmware where live."),
        op!("rotary_surfacing_generate", RotarySurfacingArgs, Safe, true, "Generate a rotary surfacing job (turns square stock round along X) and load it. Work zero: X 0 at the stock end, Z 0 on the rotation axis."),
        op!("rotary_track_holes_generate", TrackHolesArgs, Safe, true, "Generate the rotary track mounting-hole boring job (single pair, 6 or 10 holes) and load it. Work zero: first hole centre, Z 0 on the bed."),
        op!("machine_profiles", NoArgs, Safe, true, "Machine profiles (generic and TwoTrees TTC450 / Pro / Ultra / 6050 / 3018): travel, firmware values, rotary preset; the current one and one suggested from $130-$132."),
        op!("machine_profile_set", ProfileSetArgs, Settings, true, "Choose a machine profile: takes its rotary preset; with apply_settings also writes its firmware values (returns the old values)."),
        op!("rotary_find_center", RotaryCenterArgs, Motion, true, "Find the rotary centre in Y: touch the stock from the back and front, set work Y 0 halfway, then set Z so 0 is the rotation axis. Start above the middle of the stock."),
        op!("rotary_probe_z", RotaryProbeArgs, Motion, true, "Probe Z on the rotary: the touched surface becomes `offset` above the rotation axis, so work Z 0 is the axis centre."),
        op!("toolchange_status", NoArgs, Safe, true, "The tool change a job waits at: tool, line, strategy, steps to do and done, reference length."),
        op!("toolchange_step", TcStepArgs, Motion, true, "Do one tool change step: change, manual_location, probe_initial, probe_length, probe_new, probe_plate, zero_here, choose_full, choose_probe_only."),
        op!("toolchange_continue", TcContinueArgs, Motion, true, "Go back to where the job stopped, put the modes back and resume. Refuses until Z for the new tool is set, unless force."),
        op!("tool_length_probe", NoArgs, Motion, true, "Measure the tool on the fixed tool sensor and keep it as the reference length."),
        op!("toolchange_ack", NoArgs, Safe, true, "Tell grblHAL the tool was changed (real-time 0xA3; state must be Tool)."),
        op!("mdi_list", NoArgs, Safe, true, "Saved console commands (name and G-code line)."),
        op!("mdi_save", MdiArgs, Safe, true, "Save a console command under a name (send it with console_send)."),
        op!("mdi_delete", NameArgs, Safe, true, "Delete a saved console command."),
        op!("console_clear", NoArgs, Safe, true, "Clear the console history."),
        op!("macro_globals", NoArgs, Safe, true, "Values macros saved with `%name = …`."),
        op!("macro_export", PathArgs, Safe, true, "Export macros to a JSON file."),
        op!("macro_import", PathArgs, Safe, true, "Import macros from a JSON file (merged by name)."),
        op!("settings_list", FilterArgs, Safe, true, "Firmware $ settings with names and help."),
        op!("settings_set", SettingsSetArgs, Settings, true, "Change one firmware setting."),
        op!("settings_export", PathArgs, Safe, true, "Save firmware settings to a file."),
        op!("settings_import", PathArgs, Settings, true, "Apply firmware settings from a file."),
        op!("settings_restore_defaults", NoArgs, Settings, true, "Restore firmware settings to firmware defaults ($RST=$)."),
        op!("settings_set_many", SettingsManyArgs, Settings, true, "Change several firmware settings at once ({\"values\": {\"110\": \"3000\"}})."),
        op!("settings_snapshot", NoArgs, Settings, true, "Take a new settings snapshot for this machine (the base for 'changed' and 'reset')."),
        op!("settings_reset", KeyArgs, Settings, true, "Put one firmware setting back to its snapshot value."),
        op!("backups_list", NoArgs, Safe, true, "Saved copies of firmware settings (made by the backup schedule)."),
        op!("config_export", PathArgs, Safe, false, "Save xsender's own preferences to a file."),
        op!("config_import", PathArgs, Settings, false, "Load xsender's preferences from a file (machine safety rules are kept)."),
        op!("config_reset", NoArgs, Settings, false, "Reset the window's look, notifications and keyboard shortcuts to defaults; the machine setup and safety rules are kept: probe plate, tool change, rotary, machine profile, park, safe height, spindle and laser ranges, saved commands, jogging and job settings. The old preferences are saved first to config-before-reset-<UTC date and time>.toml in the xsender folder."),
        op!("config_get", NoArgs, Safe, true, "xsender settings (jog presets, probe plate, tool change, shortcuts...)."),
        op!("shortcuts_export", ExportArgs, Safe, true, "Save keyboard shortcuts to a file (json to re-import, html to print)."),
        op!("shortcuts_import", PathArgs, Safe, false, "Load keyboard shortcuts from a json file."),
        op!("config_set", PatchArgs, Safe, false, "Change xsender settings (JSON merge)."),
        op!("policy_get", NoArgs, Safe, true, "Safety rules for the connected machine."),
        op!("policy_set", PolicySetArgs, Safe, false, "Change safety rules for a machine (e.g. turn agent motion approval off)."),
        op!("approvals_list", NoArgs, Safe, true, "Agent requests waiting for a person."),
        op!("approve", IdArgs, Safe, false, "Approve an agent request."),
        op!("deny", IdArgs, Safe, false, "Deny an agent request."),
        op!("surfacing_generate", SurfacingArgs, Safe, true, "Generate a surfacing job (zigzag or spiral) and load it."),
        op!("calibrate_steps", CalibrateArgs, Safe, true, "Compute corrected steps/mm from a measured move; optionally apply."),
        op!("squaring_calc", SquaringArgs, Safe, true, "Compute XY skew from measured diagonals."),
        op!("alarm_help", CodeArgs, Safe, true, "Explain an alarm code (or list all)."),
        op!("error_help", CodeArgs, Safe, true, "Explain an error code (or list all)."),
        op!("stats", NoArgs, Safe, true, "Job totals: count, cutting time, average, longest, per machine."),
        op!("history", LimitArgs, Safe, true, "Job, alarm and error history."),
        op!("history_clear", KindArgs, Safe, false, "Clear history: all, only jobs (`kind: job`) or only alarms and errors (`kind: alarm`)."),
        op!("machine_summary", NoArgs, Safe, true, "Plain summary of the machine setup: axes, travel, soft and hard limits, homing and home corner."),
        op!("maintenance_list", NoArgs, Safe, true, "Maintenance tasks and hours since last service."),
        op!("maintenance_set", MaintenanceArgs, Safe, true, "Replace the maintenance task list."),
        op!("maintenance_reset", NameArgs, Safe, true, "Mark a maintenance task done (reset its timer)."),
        op!("diagnostics", PathArgs, Safe, true, "Write a diagnostics bundle (state, settings, alarms, console, file info) to a JSON file."),
    ]
}

/// Operations that stop the machine. They never need a new daemon: one that just
/// starts has no link to the machine.
pub fn is_stop(op: &str) -> bool {
    matches!(op, "soft_reset" | "feed_hold" | "jog_stop" | "job_stop" | "job_pause")
}

pub fn find_op(name: &str) -> Option<OpSpec> {
    catalog().into_iter().find(|o| o.name == name)
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ConsoleLine {
    /// Unix milliseconds.
    pub t: u64,
    pub dir: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ApprovalInfo {
    pub id: u64,
    pub op: String,
    pub summary: String,
    pub args: Value,
    pub age_s: f64,
    /// pending, approved
    pub state: String,
}

struct Approval {
    id: u64,
    op: String,
    summary: String,
    args: Value,
    created: Instant,
    approved: bool,
    /// When it was asked: a later stop ends it.
    since: Mark,
    /// What the arguments only name, such as the text of a macro.
    subject: Option<String>,
    waiter: Option<oneshot::Sender<bool>>,
}

/// How far the person's code of the current pause is.
#[derive(Default)]
struct PauseCode {
    /// Pause code ran, so the resume code is due.
    ran: bool,
    resume: CodeRun,
}

/// How far a person's code got that must run once before the job goes on. A
/// hold can cut it short; its lines must not go out twice.
#[derive(Default)]
struct CodeRun {
    code: String,
    /// Lines of it that the board has.
    sent: usize,
    /// [`Inner::commands`] after its last line.
    commands: u64,
    /// The machine or the code changed after it was cut short: the person was
    /// told, and the rest does not run.
    by_hand: bool,
}

/// The board can have this line, also when its answer did not come in time.
fn reached_board(r: &Result<crate::controller::Reply>) -> bool {
    r.as_ref().err().is_none_or(|e| e.is::<crate::controller::NoAnswer>())
}

/// A line that can change what the machine does next: no question, no dwell.
fn is_command(line: &str) -> bool {
    let dwell = safety::board_text(line).strip_prefix("G4P").is_some_and(|t| t.parse::<f64>().is_ok());
    !dwell && !safety::is_question_or_setting(line)
}

/// The loaded program.
#[derive(Clone)]
pub struct LoadedFile {
    pub name: String,
    pub path: Option<String>,
    pub lines: Arc<Vec<String>>,
    pub info: FileInfo,
    pub segments: Arc<Vec<Segment>>,
}

struct Inner {
    ctl: Controller,
    cfg: Mutex<Config>,
    file: Mutex<Option<LoadedFile>>,
    zeros: Mutex<ZeroTracker>,
    approvals: Mutex<Vec<Approval>>,
    console: Mutex<VecDeque<ConsoleLine>>,
    next_id: AtomicU64,
    jog_deadline: Mutex<Option<Instant>>,
    file_rev: AtomicU64,
    fw: Mutex<crate::fwinfo::FwInfo>,
    idle_delay_restore: Mutex<Option<String>>,
    /// Values saved by macros with `%name = …`, kept while xsender runs.
    globals: Mutex<std::collections::BTreeMap<String, f64>>,
    /// The current tool change (if a job waits at an M6).
    tc: Mutex<toolchange::TcState>,
    /// Held while a person's pause or resume code runs: no resume until it is
    /// done.
    pause_code: tokio::sync::Mutex<PauseCode>,
    /// Held while Continue works at a tool change, so it never runs twice at once.
    tool_change_code: tokio::sync::Mutex<CodeRun>,
    /// Commands that the board got from any work (see [`is_command`]).
    commands: std::sync::atomic::AtomicU64,
    /// Held while the program changes, and while a job starts, from its check to
    /// its first line.
    program: tokio::sync::Mutex<()>,
    /// The board can still be in relative mode (G91) after a probe that failed.
    relative: std::sync::atomic::AtomicBool,
    /// What a probe took from a waiting job: the job must not go on before it
    /// is back (see [`toolchange::Owed`]).
    owed: Mutex<Option<toolchange::Owed>>,
    /// Held while a probe works in a waiting job: the job does not go on then.
    waiting_work: tokio::sync::Mutex<()>,
}

/// The lines of a person's code that go to the board.
fn automation_lines(code: &str) -> Vec<String> {
    code.lines().map(xsender_gcode::clean_line).filter(|l| !l.is_empty()).collect()
}

/// The board does not work in mm, or did not say so; the line was not sent.
#[derive(Debug)]
struct NotMetric(&'static str);

impl std::fmt::Display for NotMetric {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for NotMetric {}

#[derive(Clone)]
pub struct Service {
    inner: Arc<Inner>,
    /// Set in the copy that carries out one piece of work: its lines are refused
    /// after a stop, a reset, an alarm or a lost link.
    since: crate::controller::Since,
    /// The program revision when that work was asked for.
    program: u64,
}

pub use crate::state::is_wcs;

/// Active work offset (G54..G59.3) from the last `$G`.
pub fn active_wcs(st: &MachineState) -> Option<String> {
    st.active_wcs()
}

fn has_word(modes: &str, word: &str) -> bool {
    modes.split_whitespace().any(|w| w == word)
}

/// The link broke in a job: nobody knows where the machine stands. A disconnect
/// that saw the machine stop leaves the job `Stopped` instead.
fn lost_in_a_job(st: &MachineState) -> bool {
    st.job.state == JobState::Failed && st.connection.state == ConnState::Disconnected
}

/// G-code files in a folder, newest first: name, path, size and age.
pub fn watch_files(dir: &std::path::Path) -> Result<Vec<Value>> {
    const EXT: &[&str] = &["nc", "gcode", "gc", "ngc", "tap", "cnc", "txt"];
    let mut v: Vec<(std::time::SystemTime, Value)> = vec![];
    for e in std::fs::read_dir(dir).with_context(|| format!("read watch folder {}", dir.display()))? {
        let e = e?;
        let p = e.path();
        let ext = p.extension().and_then(|x| x.to_str()).map(|x| x.to_ascii_lowercase()).unwrap_or_default();
        if !p.is_file() || !EXT.contains(&ext.as_str()) {
            continue;
        }
        let md = e.metadata()?;
        let t = md.modified().unwrap_or(std::time::UNIX_EPOCH);
        let age = std::time::SystemTime::now().duration_since(t).map(|d| d.as_secs()).unwrap_or(0);
        v.push((t, json!({ "name": e.file_name().to_string_lossy(), "path": p.to_string_lossy(), "size": md.len(), "age_s": age })));
    }
    v.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(v.into_iter().map(|x| x.1).collect())
}

/// Probe settings for one run: saved settings plus per-run overrides.
fn probe_config(mut pc: config::ProbeConfig, x: &ProbeArgs) -> Result<config::ProbeConfig> {
    if let Some(v) = x.z_thickness { pc.z_thickness = v; }
    if let Some(v) = x.xy_thickness { pc.xy_thickness = v; }
    if let Some(v) = x.bit_diameter { pc.bit_diameter = v; }
    if let Some(v) = x.plate { pc.plate = v; }
    if pc.plate == config::PlateKind::ZOnly && x.kind != generators::ProbeKind::Z {
        bail!("a Z-only puck can only probe Z");
    }
    Ok(pc)
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn args<T: for<'de> Deserialize<'de>>(v: Value) -> Result<T> {
    let v = if v.is_null() { json!({}) } else { v };
    serde_json::from_value(v).map_err(|e| anyhow!("bad arguments: {e}"))
}

const T30: Duration = Duration::from_secs(30);
/// Longest wait for the end of a hold or a tool change: a person decides it.
const HOLD_MAX: Duration = Duration::from_secs(3600);
/// How long the new positions may take after `$13` changed: one report (200 ms)
/// and the answer to `$#`.
const NEW_POSITIONS_MAX: Duration = Duration::from_secs(2);
/// What the circuit test says on a board that never shows its probe input.
const PROBE_PIN_HIDDEN: &str = "This board does not show the probe input, so the test cannot see the plate. Its probe still works: use \"Start without testing…\" in the window, and probe slowly the first time.";

const EXPIRED: &str = "expired";
const OWED_AFTER_HOLD: &str = "The hold is over. Resume again: xsender first puts back the place and the modes of the job.";
const HOLD_ENDED_AT_TOOL_CHANGE: &str = "The hold is over. The job still waits at the tool change.";

impl Service {
    pub fn new(ctl: Controller) -> Self {
        crate::controller::set_lost_after(Duration::from_secs_f64(Config::load().status_timeout_s));
        let inner = Arc::new(Inner {
            ctl,
            cfg: Mutex::new(Config::load()),
            file: Mutex::new(None),
            zeros: Mutex::new(ZeroTracker::default()),
            approvals: Mutex::new(vec![]),
            console: Mutex::new(VecDeque::new()),
            next_id: AtomicU64::new(1),
            jog_deadline: Mutex::new(None),
            // Not from 0: the window keeps a program by its revision, also when
            // another xsender with another program takes over.
            file_rev: AtomicU64::new(now_ms()),
            fw: Mutex::new(Default::default()),
            idle_delay_restore: Mutex::new(None),
            globals: Mutex::new(Default::default()),
            tc: Mutex::new(Default::default()),
            pause_code: Default::default(),
            tool_change_code: Default::default(),
            commands: Default::default(),
            program: Default::default(),
            relative: Default::default(),
            owed: Default::default(),
            waiting_work: Default::default(),
        });
        let svc = Service { inner, since: None, program: 0 };
        svc.spawn_watchers();
        svc
    }

    /// A copy for work that began at `since` with the program of that revision.
    fn work_since(&self, since: Mark, program: u64) -> Service {
        Service { inner: self.inner.clone(), since: Some(since), program }
    }

    /// A copy for work that follows from the state `st`.
    fn work_after(&self, st: &MachineState) -> Service {
        self.work_since(Mark { interruptions: st.interruptions, ..self.inner.ctl.mark() }, self.file_revision())
    }

    pub fn controller(&self) -> &Controller {
        &self.inner.ctl
    }
    pub fn config(&self) -> Config {
        self.inner.cfg.lock().unwrap().clone()
    }
    pub fn loaded_file(&self) -> Option<LoadedFile> {
        self.inner.file.lock().unwrap().clone()
    }
    /// Increments each time a different program is loaded (for the UI cache).
    pub fn file_revision(&self) -> u64 {
        self.inner.file_rev.load(Ordering::Relaxed)
    }

    fn spawn_watchers(&self) {
        let me = self.clone();
        let mut ev = self.inner.ctl.subscribe();
        tokio::spawn(async move {
            let mut job_started: Option<(Instant, String)> = None;
            let mut start_wcs: Option<String> = None;
            loop {
                let e = match ev.recv().await {
                    Ok(e) => e,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                };
                match &e {
                    Event::Console { dir, text } => {
                        let mut c = me.inner.console.lock().unwrap();
                        c.push_back(ConsoleLine { t: now_ms(), dir: dir.clone(), text: text.clone() });
                        while c.len() > 2000 {
                            c.pop_front();
                        }
                    }
                    Event::Alarm { code, title, .. } => {
                        config::append_history(&HistoryEntry {
                            at: now_ms() / 1000,
                            kind: "alarm".into(),
                            name: format!("ALARM:{code} {title}"),
                            state: "alarm".into(),
                            seconds: 0.0,
                            machine: me.machine_key(),
                        });
                    }
                    Event::Job { state, .. } => match state {
                        JobState::Paused => {
                            // The event comes just before the state that goes with it.
                            let paused = me.inner.ctl.wait_for(Duration::from_secs(2), |s| s.job.state == *state).await;
                            let st = paused.unwrap_or_else(|_| me.inner.ctl.state());
                            if let Some(crate::state::PauseReason::ToolChange { tool, line }) = st.job.pause_reason {
                                let m2 = me.work_after(&st);
                                tokio::spawn(async move {
                                    if let Err(e) = m2.tc_begin(tool, line).await {
                                        m2.inner.ctl.emit(Event::Message { text: format!("Tool change: {e:#}") });
                                    }
                                });
                            }
                        }
                        JobState::Running if job_started.is_none() => {
                            {
                                // The change of an earlier job is over.
                                let mut t = me.inner.tc.lock().unwrap();
                                t.count = 0;
                                t.active = false;
                            }
                            start_wcs = active_wcs(&me.inner.ctl.state());
                            let name = me.inner.ctl.state().job.name.unwrap_or_default();
                            job_started = Some((Instant::now(), name));
                        }
                        JobState::Completed | JobState::Stopped | JobState::Failed => {
                            // The event comes just before the state that goes with it.
                            let ended = me.inner.ctl.wait_for(Duration::from_secs(2), |s| s.job.state == *state).await;
                            let st = ended.unwrap_or_else(|_| me.inner.ctl.state());
                            let secs = st.job.elapsed_seconds;
                            let (_, name) = job_started.take().unwrap_or((Instant::now(), st.job.name.clone().unwrap_or_default()));
                            if lost_in_a_job(&st) {
                                me.inner.zeros.lock().unwrap().connection_lost_during_job = true;
                            }
                            config::append_history(&HistoryEntry {
                                at: now_ms() / 1000,
                                kind: "job".into(),
                                name,
                                state: format!("{state:?}").to_lowercase(),
                                seconds: secs,
                                machine: me.machine_key(),
                            });
                            if !st.job.check_mode {
                                let mut m = config::load_maintenance();
                                for t in &mut m {
                                    let was_due = t.hours_since_reset >= t.interval_hours;
                                    t.hours_since_reset += secs / 3600.0;
                                    if !was_due && t.hours_since_reset >= t.interval_hours {
                                        me.inner.ctl.emit(Event::Message { text: format!("Maintenance due: {}", t.name) });
                                    }
                                }
                                let _ = config::save_maintenance(&m);
                            }
                            // M2/M30 switch grbl back to G54. Unless the person wants that,
                            // put back the work offset the job started in.
                            let keep = start_wcs.take().filter(|w| w != "G54" && !me.config().revert_wcs_at_end);
                            if let (Some(w), true) = (keep, st.connection.state == ConnState::Connected) {
                                let m2 = me.work_after(&st);
                                tokio::spawn(async move {
                                    let _ = m2.inner.ctl.wait_for(T30, |s| s.is_idle()).await;
                                    if m2.send("$G").await.is_ok() && active_wcs(&m2.inner.ctl.state()).as_deref() != Some(w.as_str()) {
                                        let _ = m2.send(&w).await;
                                        let _ = m2.send("$G").await;
                                    }
                                });
                            }
                            let stop = me.config().automations.on_stop;
                            let stop = if st.job.check_mode { String::new() } else { stop };
                            if !stop.trim().is_empty() && (*state == JobState::Failed || st.alarm.is_some()) {
                                // After an alarm or a reset in motion the position can be wrong.
                                me.inner.ctl.emit(Event::Message { text: "The code at job end or stop was not sent, because the job failed or an alarm came.".into() });
                            } else if !stop.trim().is_empty() && st.connection.state == ConnState::Connected {
                                let m2 = me.work_after(&st);
                                tokio::spawn(async move {
                                    // Never send the stop code into an alarm or a moving machine.
                                    if m2.inner.ctl.wait_for(T30, |s| s.is_idle()).await.is_err() {
                                        return;
                                    }
                                    for l in stop.lines() {
                                        // A refused line does not end it, so a later M5
                                        // still goes out. After a Stop or a reset no
                                        // later line may move the machine again.
                                        match m2.send_automation(l).await {
                                            Err(e) if e.is::<NotMetric>() => {
                                                m2.inner.ctl.emit(Event::Message { text: format!("`{l}` at job end or stop was left out: {e:#}") });
                                            }
                                            Err(e) if !e.is::<crate::controller::LineRefused>() => {
                                                m2.inner.ctl.emit(Event::Message { text: format!("The code at job end or stop did not finish: {e:#}") });
                                                return;
                                            }
                                            _ => {}
                                        }
                                    }
                                });
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
        });
        // Dead-man for continuous jogs.
        let me = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(100)).await;
                let expired = {
                    let mut d = me.inner.jog_deadline.lock().unwrap();
                    match *d {
                        Some(t) if Instant::now() > t => {
                            *d = None;
                            true
                        }
                        _ => false,
                    }
                };
                if expired {
                    let _ = me.inner.ctl.realtime(rt::JOG_CANCEL);
                }
            }
        });
    }

    /// Reads grblHAL's own setting, alarm and error descriptions once per connection.
    async fn ensure_fwinfo(&self) {
        let st = self.inner.ctl.state();
        if st.connection.firmware != Some(crate::protocol::Firmware::GrblHal) || st.connection.firmware_assumed || st.job_active() {
            return;
        }
        if !self.inner.fw.lock().unwrap().is_empty() {
            return;
        }
        let mut info = crate::fwinfo::FwInfo::default();
        for cmd in ["$ES", "$EG", "$EA", "$EE"] {
            if let Ok(r) = self.inner.ctl.send_line(cmd, Duration::from_secs(10)).await {
                for l in &r.lines {
                    info.absorb(l);
                }
            }
        }
        *self.inner.fw.lock().unwrap() = info;
    }

    /// First connection to a machine: keep a snapshot of its settings.
    /// Then save a backup copy when the schedule says one is due.
    fn after_connect_settings(&self) -> Option<String> {
        let st = self.inner.ctl.state();
        let key = self.machine_key();
        if st.settings.is_empty() || key.is_empty() {
            return None;
        }
        if config::load_snapshot(&key).is_none() {
            let _ = config::save_snapshot(&key, &st.settings);
        }
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let mut c = self.inner.cfg.lock().unwrap();
        let every = c.settings_backup.interval_secs()?;
        let last = c.last_backup.get(&key).copied().unwrap_or(0);
        if now.saturating_sub(last) < every {
            return None;
        }
        let dir = config::home_dir().join("backups");
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join(format!("{}-{}.txt", config::machine_file(&key), config::utc_stamp(now).replace([' ', ':'], "-")));
        let text: String = st.settings.iter().map(|(k, v)| format!("${k}={v}\n")).collect();
        std::fs::write(&p, text).ok()?;
        c.last_backup.insert(key, now);
        let _ = c.save();
        Some(p.to_string_lossy().to_string())
    }

    fn machine_key(&self) -> String {
        self.inner.ctl.state().connection.target.map(|t| t.to_string()).unwrap_or_default()
    }

    fn policy(&self) -> MachinePolicy {
        let t = self.inner.ctl.state().connection.target;
        self.inner.cfg.lock().unwrap().policy(t.as_ref())
    }

    /// Risk of a specific call (some ops depend on their arguments).
    fn risk_of(&self, spec: &OpSpec, a: &Value) -> Risk {
        match spec.name {
            "console_send" => safety::classify_line(a.get("line").and_then(|v| v.as_str()).unwrap_or("")),
            "spindle" if a.get("state").and_then(|v| v.as_str()) == Some("off") => Risk::Safe,
            "coolant" if a.get("flood") != Some(&json!(true)) && a.get("mist") != Some(&json!(true)) => Risk::Safe,
            "calibrate_steps" if a.get("apply") == Some(&json!(true)) => Risk::Settings,
            _ => spec.risk,
        }
    }

    /// Runs one operation.
    pub async fn call(&self, name: &str, a: Value, origin: Origin) -> Result<Value> {
        let spec = find_op(name).ok_or_else(|| anyhow!("unknown operation `{name}` (see `xsender ops`)"))?;
        if origin == Origin::Agent && !spec.agent_allowed {
            bail!("`{name}` is reserved for a person (UI or CLI); agents cannot call it");
        }
        let mut a = if a.is_null() { json!({}) } else { a };
        let risk = self.risk_of(&spec, &a);
        // Its positions and speeds would be read 25.4 times too small.
        let reads_positions = risk == Risk::Motion
            || matches!(name, "set_position" | "park_set" | "laser_mode")
            || (name == "surfacing_generate" && a.get("from_current") == Some(&json!(true)));
        if reads_positions {
            self.positions_in_mm().await?;
        }
        let approval_id = a.as_object_mut().and_then(|o| o.remove("approval_id")).and_then(|v| v.as_u64());
        if origin == Origin::Agent {
            let policy = self.policy();
            let needs = match risk {
                Risk::Safe => false,
                Risk::Motion => policy.agent_confirm_motion,
                Risk::Settings => true,
            };
            if needs {
                // What a person allowed is tied to the moment of the request.
                let program = self.file_revision();
                let since = self.gate(name, &a, approval_id, &policy).await?;
                return self.work_since(since, program).dispatch(name, a, origin).await;
            }
        }
        self.work_since(self.inner.ctl.mark(), self.file_revision()).dispatch(name, a, origin).await
    }

    /// An error when the positions of the machine are not in mm. Right after
    /// `$13=0` it waits for the new ones.
    async fn positions_in_mm(&self) -> Result<()> {
        let settled = |s: &MachineState| !s.units_changed || safety::reports_inches(s) || s.connection.state != ConnState::Connected;
        // A timeout is told below, from the state.
        let _ = self.inner.ctl.wait_for(NEW_POSITIONS_MAX, settled).await;
        let st = self.inner.ctl.state();
        if safety::reports_inches(&st) {
            bail!("the machine reports in inches, and xsender works in millimetres only, so nothing was sent; set $13=0 first");
        }
        if st.units_changed && st.connection.state == ConnState::Connected {
            bail!("the positions are not known in mm yet after the change of $13, so nothing was sent; read the work offsets again ($#) when the machine rests");
        }
        Ok(())
    }

    /// What the arguments of a request only name, so it can change after a
    /// person allowed it: the loaded program, the text of a macro.
    fn subject(&self, op: &str, a: &Value) -> Option<String> {
        match op {
            "job_run" | "job_outline" => Some(format!("program {}", self.file_revision())),
            "macro_run" => {
                let name = a.get("name")?.as_str()?;
                config::load_macros().into_iter().find(|m| m.name == name).map(|m| m.gcode)
            }
            _ => None,
        }
    }

    /// Whether something waits for a resume: a paused job, or a hold or a
    /// door without one.
    fn waits_to_go_on(st: &MachineState) -> bool {
        st.job.state == JobState::Paused || st.status.state.starts_with("Hold") || st.status.state.starts_with("Door")
    }

    /// Why nobody can allow or use this request any more, if so.
    fn over(&self, x: &Approval, policy: &MachinePolicy) -> Option<&'static str> {
        let now = self.inner.ctl.mark();
        let resumes = matches!(x.op.as_str(), "job_resume" | "cycle_start" | "toolchange_continue") || x.args["line"].as_str().is_some_and(|l| l.trim() == "~");
        if x.since.interruptions != now.interruptions {
            Some("was ended by a stop, a reset, an alarm or a lost link")
        } else if resumes && x.since.holds != now.holds {
            Some("was ended by a later hold")
        } else if resumes && !Self::waits_to_go_on(&self.inner.ctl.state()) {
            Some("was ended because the job already went on")
        } else if x.subject != self.subject(&x.op, &x.args) {
            Some("was for an earlier version of this program or macro")
        } else if x.created.elapsed().as_secs() > policy.approval_timeout_s {
            Some(EXPIRED)
        } else {
            None
        }
    }

    /// Drops every request that is over. A call that still waits for its answer
    /// ends.
    fn drop_old_approvals(&self) {
        let policy = self.policy();
        self.inner.approvals.lock().unwrap().retain(|x| self.over(x, &policy).is_none());
    }

    /// Waits for a person to allow the request; returns the moment it was asked.
    async fn gate(&self, op: &str, a: &Value, approval_id: Option<u64>, policy: &MachinePolicy) -> Result<Mark> {
        let subject = self.subject(op, a);
        // A request approved earlier: consume it if it matches.
        if let Some(id) = approval_id {
            let mut ap = self.inner.approvals.lock().unwrap();
            if let Some(pos) = ap.iter().position(|x| x.id == id) {
                if ap[pos].op == op && &ap[pos].args == a {
                    if let Some(why) = self.over(&ap[pos], policy) {
                        ap.remove(pos);
                        bail!("approval {id} {why}; ask again");
                    }
                    if ap[pos].approved {
                        return Ok(ap.remove(pos).since);
                    }
                } else {
                    bail!("approval {id} was for a different request");
                }
            } else {
                bail!("approval {id} not found (denied, already used, expired, or ended by a stop, a hold or a change of the program); ask again");
            }
        }
        let summary = self.describe(op, a);
        let (tx, rx) = oneshot::channel();
        let (id, since) = match approval_id {
            Some(id) => {
                let mut ap = self.inner.approvals.lock().unwrap();
                let x = ap.iter_mut().find(|x| x.id == id).ok_or_else(|| anyhow!("approval {id} not found; ask again"))?;
                x.waiter = Some(tx);
                (id, x.since)
            }
            None => {
                let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
                let since = self.inner.ctl.mark();
                self.inner.approvals.lock().unwrap().push(Approval {
                    id,
                    op: op.into(),
                    summary: summary.clone(),
                    args: a.clone(),
                    created: Instant::now(),
                    approved: false,
                    since,
                    subject: subject.clone(),
                    waiter: Some(tx),
                });
                self.inner.ctl.emit(Event::Approval { id, op: op.into(), summary: summary.clone(), state: "pending".into() });
                (id, since)
            }
        };
        let wait = Duration::from_secs(policy.approval_timeout_s.min(120));
        let answer = tokio::select! {
            biased;
            _ = self.inner.ctl.wait_for(Duration::from_secs(u64::from(u32::MAX)), |s| s.interruptions != since.interruptions) => {
                self.drop_old_approvals();
                self.inner.ctl.emit(Event::Approval { id, op: op.into(), summary: summary.clone(), state: "expired".into() });
                bail!("{}; ask again: {summary}", crate::controller::STOPPED);
            }
            answer = tokio::time::timeout(wait, rx) => answer,
        };
        // Nobody may have read the list since the request was over.
        {
            let mut ap = self.inner.approvals.lock().unwrap();
            if let Some(pos) = ap.iter().position(|x| x.id == id)
                && let Some(why) = self.over(&ap[pos], policy).filter(|w| *w != EXPIRED)
            {
                ap.remove(pos);
                bail!("this request {why}; ask again: {summary}");
            }
        }
        match answer {
            Ok(Ok(true)) => {
                self.inner.approvals.lock().unwrap().retain(|x| x.id != id);
                if self.subject(op, a) != subject {
                    bail!("the program or macro changed while this request waited; ask again: {summary}");
                }
                Ok(since)
            }
            // Dropped while it waited.
            Ok(Err(_)) => bail!("this request ended, because the program or macro changed, a hold came, the job went on, or it got too old; ask again: {summary}"),
            Ok(Ok(false)) => bail!("a person denied this request (approval {id}): {summary}"),
            Err(_) => {
                let expired = {
                    let mut ap = self.inner.approvals.lock().unwrap();
                    let old = ap.iter().find(|x| x.id == id).map(|x| x.created.elapsed().as_secs() > policy.approval_timeout_s).unwrap_or(true);
                    if old {
                        ap.retain(|x| x.id != id);
                    }
                    old
                };
                if expired {
                    self.inner.ctl.emit(Event::Approval { id, op: op.into(), summary: summary.clone(), state: "expired".into() });
                    bail!("approval {id} expired with no answer: {summary}");
                }
                bail!(
                    "APPROVAL_PENDING id={id}: a person must approve \"{summary}\" in the xsender window or with `xsender approve {id}`. \
                     Then call `{op}` again with the same arguments plus \"approval_id\": {id}."
                )
            }
        }
    }

    fn describe(&self, op: &str, a: &Value) -> String {
        let st = self.inner.ctl.state();
        let pos = st.status.wpos;
        match op {
            "job_run" => {
                let f = self.loaded_file();
                match f {
                    Some(f) => {
                        let b = f.info.bounds.map(|b| {
                            format!(
                                "X {}..{} Y {}..{} Z {}..{}",
                                fmt_num(b.min[0]), fmt_num(b.max[0]), fmt_num(b.min[1]), fmt_num(b.max[1]), fmt_num(b.min[2]), fmt_num(b.max[2])
                            )
                        });
                        format!(
                            "run '{}' from line {} – work envelope {} – about {:.0} min",
                            f.name,
                            a.get("start_line").and_then(|v| v.as_u64()).unwrap_or(1),
                            b.unwrap_or_else(|| "none".into()),
                            f.info.estimated_seconds / 60.0
                        )
                    }
                    None => "run job (no file loaded)".into(),
                }
            }
            _ => format!(
                "{op} {} (machine at work X{} Y{} Z{}, state {})",
                serde_json::to_string(a).unwrap_or_default(),
                fmt_num(pos[0]),
                fmt_num(pos[1]),
                fmt_num(pos[2]),
                st.status.state
            ),
        }
    }

    pub fn approvals(&self) -> Vec<ApprovalInfo> {
        self.drop_old_approvals();
        self.inner
            .approvals
            .lock()
            .unwrap()
            .iter()
            .map(|x| ApprovalInfo {
                id: x.id,
                op: x.op.clone(),
                summary: x.summary.clone(),
                args: x.args.clone(),
                age_s: x.created.elapsed().as_secs_f64(),
                state: if x.approved { "approved".into() } else { "pending".into() },
            })
            .collect()
    }

    fn decide(&self, id: u64, yes: bool) -> Result<Value> {
        self.drop_old_approvals();
        let mut ap = self.inner.approvals.lock().unwrap();
        let pos = ap.iter().position(|x| x.id == id).ok_or_else(|| anyhow!("no pending approval {id}"))?;
        let op = ap[pos].op.clone();
        let summary = ap[pos].summary.clone();
        if yes {
            ap[pos].approved = true;
            if let Some(w) = ap[pos].waiter.take() {
                let _ = w.send(true);
            }
        } else {
            let mut x = ap.remove(pos);
            if let Some(w) = x.waiter.take() {
                let _ = w.send(false);
            }
        }
        drop(ap);
        let state = if yes { "approved" } else { "denied" };
        self.inner.ctl.emit(Event::Approval { id, op, summary, state: state.into() });
        Ok(json!({ "id": id, "state": state }))
    }

    async fn send(&self, line: &str) -> Result<crate::controller::Reply> {
        self.send_for(line, T30).await
    }

    /// Sends one line of this work and waits up to `timeout` for its answer.
    async fn send_for(&self, line: &str, timeout: Duration) -> Result<crate::controller::Reply> {
        let r = self.inner.ctl.send_line_since(line, timeout, self.since).await;
        if reached_board(&r) && is_command(line) {
            self.inner.commands.fetch_add(1, Ordering::SeqCst);
        }
        r
    }

    /// Runs a person's code once, from where an earlier try ended. When the
    /// machine or the code changed since then, nobody can know what is right:
    /// says so once, and leaves the rest to the person.
    async fn run_once(&self, run: &mut CodeRun, code: &str) -> Result<Vec<String>> {
        if run.by_hand {
            return Ok(vec![]);
        }
        let commands = || self.inner.commands.load(Ordering::SeqCst);
        if run.sent == 0 {
            run.code = code.into();
            run.commands = commands();
        } else if run.code != code || run.commands != commands() {
            run.by_hand = true;
            bail!("a hold cut your code short, and then a command or a change of the code came. The rest of the code will not run. Set the spindle and the position by hand, then go on with the job");
        }
        let mut sent = vec![];
        for l in automation_lines(code).into_iter().skip(run.sent) {
            let r = self.send(&l).await;
            if reached_board(&r) {
                run.sent += 1;
                run.commands += u64::from(is_command(&l));
            }
            r?;
            sent.push(l);
        }
        Ok(sent)
    }

    /// Waits until queued motion is done and the machine is idle.
    async fn sync(&self) -> Result<()> {
        self.send_for("G4 P0", Duration::from_secs(120)).await?;
        // The dwell is acknowledged once motion is done; wait for a status report
        // sent after that so position and state are current.
        let seq = self.inner.ctl.state().status.seq;
        let _ = self.inner.ctl.realtime(rt::STATUS);
        self.inner.ctl.wait_for(Duration::from_secs(120), |s| s.status.seq > seq && (s.is_idle() || s.status.state == "Alarm")).await?;
        if self.inner.ctl.state().status.state == "Alarm" {
            bail!("machine went into alarm");
        }
        Ok(())
    }

    /// The program may change only while this is held.
    fn change_program(&self) -> Result<tokio::sync::MutexGuard<'_, ()>> {
        self.inner.program.try_lock().map_err(|_| anyhow!("a job is starting, or the program is changing; try again"))
    }

    fn require_connected(&self) -> Result<MachineState> {
        let st = self.inner.ctl.state();
        if st.connection.state != ConnState::Connected {
            bail!("not connected");
        }
        Ok(st)
    }

    fn require_spindle_off(&self, st: &MachineState, what: &str) -> Result<()> {
        if st.status.accessories.spindle_cw || st.status.accessories.spindle_ccw {
            bail!("refusing to {what} while the spindle is on; turn it off first (spindle state=off)");
        }
        Ok(())
    }

    fn limits(&self, st: &MachineState) -> Option<xsender_gcode::Bounds> {
        safety::jog_limits(st)
    }

    /// Machine Z for "safe height", if travel is known.
    fn safe_machine_z(&self, st: &MachineState) -> Option<f64> {
        let l = self.limits(st)?;
        if !st.status.homed {
            return None;
        }
        Some(l.max[2] - self.config().safe_height)
    }

    /// The mode words of the board, asked now, such as `G54 G21 G90 M3 S8000`: a
    /// program changes them, and the state keeps only the last answer. An error
    /// when the board does not say that it works in mm.
    async fn metric_modes(&self) -> Result<String> {
        let reply = self.send("$G").await?;
        let words = reply.lines.join(" ").replace([':', ']'], " ");
        match (has_word(&words, "G20"), has_word(&words, "G21")) {
            (false, true) => Ok(words),
            (true, false) => bail!(NotMetric("the machine is in inch mode, and xsender works in millimetres only, so nothing was sent; send G21 first")),
            _ => bail!(NotMetric("the machine did not say whether it works in mm or inches, so nothing was sent; try again when it rests")),
        }
    }

    /// Asks once for the modes, before the first line of some code that needs them
    /// (see [`Self::metric_modes`]). G20 is never sent, so later lines are in mm too.
    async fn metric_before(&self, line: &str, metric: &mut bool) -> Result<()> {
        if !*metric && safety::needs_units(line) {
            self.metric_modes().await?;
            *metric = true;
        }
        Ok(())
    }

    /// Lifts Z before a sideways move, or refuses when no safe height is known.
    async fn lift_to_safe(&self) -> Result<()> {
        let st = self.inner.ctl.state();
        let (z, now, line) = if let Some(z) = self.safe_machine_z(&st) {
            (z, st.status.mpos[2], "G53 G0 Z")
        } else if st.setting_f64(22) == Some(0.0) {
            // No homing switches: the machine height is never known, so the safe
            // height counts from the work zero.
            (self.config().safe_height, st.status.wpos[2], "G90 G0 Z")
        } else {
            bail!("the machine is not homed, or its travel is unknown, so xsender cannot lift the bit to a safe height before it moves sideways; home it first, or move it with the jog buttons");
        };
        if now < z {
            self.send(&format!("{line}{}", fmt_num(z))).await?;
        }
        Ok(())
    }

    async fn load_text(&self, name: String, path: Option<String>, text: &str) -> Result<FileInfo> {
        let st = self.inner.ctl.state();
        if st.job_active() {
            bail!("cannot load a file while a job is running");
        }
        let _program = self.change_program()?;
        let rapid = st.setting_f64(110).unwrap_or(3000.0).min(st.setting_f64(111).unwrap_or(3000.0));
        let an = xsender_gcode::analyze(text, &AnalyzeOptions { rapid_rate: rapid.max(100.0), keep_segments: true });
        if let Some(line) = an.info.inches_at {
            bail!("`{name}` is in inches (G20 in line {line}), and xsender works in millimetres only, so it was not loaded; export it in mm");
        }
        let info = an.info.clone();
        let lines = Arc::new(an.lines);
        let lf = LoadedFile { name: name.clone(), path: path.clone(), lines: lines.clone(), info: info.clone(), segments: Arc::new(an.segments) };
        *self.inner.file.lock().unwrap() = Some(lf);
        self.inner.file_rev.fetch_add(1, Ordering::Relaxed);
        if let Some(p) = path {
            let mut c = self.inner.cfg.lock().unwrap();
            c.recent_files.retain(|x| x != &p);
            c.recent_files.insert(0, p);
            c.recent_files.truncate(10);
            let _ = c.save();
        }
        let spec = JobSpec { name, lines: self.stream_lines(&lines), estimated_seconds: info.estimated_seconds };
        self.inner.ctl.load(spec).await?;
        Ok(info)
    }

    fn file_summary(&self) -> Value {
        match self.loaded_file() {
            Some(f) => json!({ "name": f.name, "path": f.path, "revision": self.file_revision(), "info": f.info }),
            None => Value::Null,
        }
    }

    fn preflight(&self) -> Result<Preflight> {
        let f = self.loaded_file().ok_or_else(|| anyhow!("no file loaded"))?;
        let st = self.inner.ctl.state();
        let z = self.inner.zeros.lock().unwrap().clone();
        let mut p = safety::preflight(&f.info, &st, &self.policy(), &z);
        // Rotary files.
        let rc = self.config().rotary;
        match xsender_gcode::rotary_kind(&f.info) {
            Some("four_axis") if rc.enabled && rotary::effective_port(&rc, &st) == crate::config::RotaryPort::YPort => {
                p.blocking.push(safety::issue(
                    "rotary_four_axis",
                    "The program moves A and Y together. With the rotary on the Y port the Y motor turns the rotary, so this program cannot run.",
                ));
            }
            Some(_) if !rc.enabled => {
                p.warnings.push(safety::issue("rotary_file", "The program turns the A axis (rotary). Turn rotary mode on if the rotary is fitted."));
            }
            _ => {}
        }
        p.ok = p.blocking.is_empty();
        Ok(p)
    }

    /// Sends a person's automation code line by line; returns the lines sent.
    async fn send_automation(&self, code: &str) -> Result<Vec<String>> {
        let lines = automation_lines(code);
        let mut metric = false;
        for l in &lines {
            self.metric_before(l, &mut metric).await?;
            self.send(l).await?;
        }
        Ok(lines)
    }

    async fn dispatch(&self, name: &str, a: Value, origin: Origin) -> Result<Value> {
        let ctl = &self.inner.ctl;
        match name {
            "ports_list" => Ok(json!(transport::list_ports())),
            "connect" => {
                let x: ConnectArgs = args(a)?;
                let target = if let Some(t) = x.tcp {
                    Target::Tcp { address: t }
                } else if let Some(p) = x.port {
                    Target::Serial { port: p, baud: x.baud.unwrap_or(115200) }
                } else {
                    self.config().last_target.ok_or_else(|| anyhow!("give `port` or `tcp` (no previous connection saved)"))?
                };
                *self.inner.fw.lock().unwrap() = Default::default();
                let cfg = self.config();
                // Start the trace first so the greeting and first replies are in it.
                if cfg.trace_log {
                    let secs = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                    ctl.trace(Some(config::home_dir().join("logs").join(format!("trace-{secs}.log")))).await?;
                } else {
                    ctl.trace(None).await?;
                }
                ctl.connect(target.clone()).await?;
                ctl.set_firmware_if_unknown(cfg.fallback_firmware).await?;
                {
                    let mut c = self.inner.cfg.lock().unwrap();
                    c.last_target = Some(target);
                    let _ = c.save();
                }
                self.inner.zeros.lock().unwrap().linked_again();
                let backup = self.after_connect_settings();
                let st = ctl.state();
                Ok(json!({ "backup": backup, "connected": true, "firmware": st.connection.firmware, "version": st.connection.version, "state": st.status.state, "alarm": st.alarm }))
            }
            "disconnect" => {
                ctl.disconnect().await?;
                Ok(json!({ "connected": false }))
            }
            "status" => {
                let st = ctl.state();
                Ok(json!({
                    "machine": st,
                    "file": self.file_summary(),
                    "zeroed_since_home": self.inner.zeros.lock().unwrap().zeroed_since_home,
                    "approvals": self.approvals(),
                    "policy": self.policy(),
                }))
            }
            "home" => {
                let x: AxesArgs = args(a)?;
                let st = self.require_connected()?;
                self.require_spindle_off(&st, "home")?;
                let mut all_axes = true;
                let cmd = match x.axes.as_deref().map(|s| s.to_uppercase()) {
                    Some(ax) if !ax.is_empty() && ax != "XYZ" => {
                        all_axes = "XYZ".chars().all(|c| ax.contains(c));
                        let mut last = None;
                        for c in ax.chars().filter(|c| "XYZA".contains(*c)) {
                            last = Some(self.send_for(&format!("$H{c}"), Duration::from_secs(180)).await?);
                        }
                        let _ = last;
                        String::new()
                    }
                    _ => "$H".into(),
                };
                if !cmd.is_empty() {
                    self.send_for(&cmd, Duration::from_secs(180)).await?;
                }
                // A report from after the homing: a board that is silent meanwhile
                // still shows the alarm from before it.
                let seq = ctl.state().status.seq;
                let st = ctl.wait_for(T30, |s| s.status.seq > seq && s.status.state != "Home").await?;
                if st.status.state == "Alarm" {
                    bail!("homing failed: {:?}", st.alarm);
                }
                {
                    let mut zeros = self.inner.zeros.lock().unwrap();
                    if all_axes { zeros.homed() } else { zeros.zeroed_since_home = [false; 3] }
                }
                self.unlocked().await;
                Ok(json!({ "homed": true, "mpos": st.status.mpos }))
            }
            "unlock" => self.unlock().await,
            "soft_reset" => {
                ctl.realtime(rt::RESET)?;
                Ok(json!({ "sent": "soft reset" }))
            }
            "feed_hold" => {
                ctl.realtime(rt::HOLD)?;
                if ctl.state().job.state == JobState::Running {
                    ctl.pause().await?;
                }
                Ok(json!({ "sent": "feed hold" }))
            }
            "cycle_start" => {
                let st = ctl.state();
                if st.stopping {
                    bail!("{}", crate::controller::STOPPING);
                }
                match st.job.state {
                    // The same way as Resume, with the person's resume code.
                    JobState::Paused => {
                        self.job_resume().await?;
                    }
                    _ => ctl.release(self.since).await?,
                }
                Ok(json!({ "sent": "cycle start" }))
            }
            "sleep" => {
                self.require_connected()?;
                match self.send("$SLP").await {
                    Ok(_) => Ok(json!({ "sent": "$SLP", "ok": true })),
                    Err(e) => Ok(json!({ "sent": "$SLP", "ok": false, "reply": format!("{e:#}") })),
                }
            }
            "console_send" => {
                let x: LineArgs = args(a)?;
                self.require_connected()?;
                let line = x.line.trim().to_string();
                if matches!(line.as_str(), "!" | "~" | "?") {
                    match line.as_str() {
                        "~" if ctl.state().job.state == JobState::Paused && (self.owed() || self.inner.waiting_work.try_lock().is_err()) => {
                            bail!("a probe in the waiting job is not over, or its modes and place are not back yet; use Resume, which waits for it and puts them back first")
                        }
                        "~" => ctl.release(self.since).await?,
                        other => ctl.realtime(other.as_bytes()[0])?,
                    }
                    return Ok(json!({ "sent_realtime": line }));
                }
                if safety::classify_line(&line) == Risk::Motion {
                    let st = ctl.state();
                    if safety::board_text(&line).starts_with("$H") {
                        self.require_spindle_off(&st, "home")?;
                    }
                }
                let t = Duration::from_secs_f64(x.timeout_s.unwrap_or(30.0).clamp(0.1, 3600.0));
                // Rotary on the Y port: A moves go to the Y motor.
                let line = if self.rotary_y_active() {
                    rotary::a_to_y(&line)
                } else {
                    line
                };
                self.metric_before(&line, &mut false).await?;
                let r = self.send_for(&line, t).await?;
                if line.to_uppercase().starts_with("G10") || line.to_uppercase().starts_with("G92") {
                    self.mark_zeroed(&line);
                }
                self.after_command(&line).await;
                Ok(json!({ "reply": r.lines }))
            }
            "console_log" => {
                let x: LimitArgs = args(a)?;
                let n = x.limit.unwrap_or(100).min(2000);
                let c = self.inner.console.lock().unwrap();
                let v: Vec<&ConsoleLine> = c.iter().rev().take(n).collect::<Vec<_>>().into_iter().rev().collect();
                Ok(json!(v))
            }
            "jog" => {
                let x: JogArgs = args(a)?;
                let st = self.require_connected()?;
                let delta = [x.x.unwrap_or(0.0), x.y.unwrap_or(0.0), x.z.unwrap_or(0.0)];
                let da = x.a.unwrap_or(0.0);
                if delta.iter().all(|d| *d == 0.0) && da == 0.0 {
                    bail!("give at least one of x, y, z, a");
                }
                let policy = self.policy();
                if origin == Origin::Agent {
                    self.require_spindle_off(&st, "jog")?;
                    let len = (delta[0].powi(2) + delta[1].powi(2) + delta[2].powi(2)).sqrt();
                    if len > policy.agent_max_jog_mm {
                        bail!("jog of {len:.1} mm is longer than this machine allows agents ({} mm); use goto or several jogs", policy.agent_max_jog_mm);
                    }
                }
                let cfg = self.config();
                let limits = if cfg.jog.clamp_to_limits { self.limits(&st) } else { None };
                let d = safety::clamp_jog(st.status.mpos, delta, limits);
                let clamped = d != delta;
                let feed = self.cap_feed(&st, x.feed.unwrap_or_else(|| self.active_preset(&cfg).feed), [d[0] != 0.0, d[1] != 0.0, d[2] != 0.0, da != 0.0]);
                let mut cmd = String::from("$J=G21 G91");
                for (i, l) in ['X', 'Y', 'Z'].iter().enumerate() {
                    if d[i] != 0.0 {
                        cmd.push_str(&format!(" {l}{}", fmt_num(d[i])));
                    }
                }
                if da != 0.0 && self.rotary_y_active() {
                    // Rotary on the Y port: the Y motor turns the rotary (degrees).
                    if d[1] != 0.0 {
                        bail!("the rotary is on the Y port: jog Y or A, not both");
                    }
                    cmd.push_str(&format!(" Y{}", fmt_num(da)));
                } else if da != 0.0 {
                    cmd.push_str(&format!(" A{}", fmt_num(da)));
                }
                if d.iter().all(|v| v.abs() < 1e-9) && da == 0.0 {
                    return Ok(json!({ "moved": false, "reason": "already at the travel limit" }));
                }
                cmd.push_str(&format!(" F{}", fmt_num(feed)));
                self.send(&cmd).await?;
                if x.wait.unwrap_or(true) {
                    ctl.wait_for(Duration::from_millis(600), |s| s.status.state == "Jog").await.ok();
                    ctl.wait_for(Duration::from_secs(300), |s| s.status.state != "Jog").await?;
                }
                Ok(self.jog_reply(clamped, d, da, feed))
            }
            "jog_continuous" => {
                let x: JogContinuousArgs = args(a)?;
                let st = self.require_connected()?;
                let mut dir = [x.x.unwrap_or(0.0), x.y.unwrap_or(0.0), x.z.unwrap_or(0.0), x.a.unwrap_or(0.0)].map(f64::signum).map(|v| if v.is_nan() { 0.0 } else { v });
                for (i, v) in [x.x, x.y, x.z, x.a].iter().enumerate() {
                    if v.unwrap_or(0.0) == 0.0 {
                        dir[i] = 0.0;
                    }
                }
                if let Some(ax) = &x.axis {
                    let i = match ax.to_lowercase().as_str() { "x" => 0, "y" => 1, "z" => 2, "a" => 3, _ => bail!("axis must be x, y, z or a") };
                    dir[i] = x.direction.unwrap_or(1.0).signum();
                }
                if dir.iter().all(|d| *d == 0.0) {
                    bail!("give an axis and direction, or x/y/z/a signs");
                }
                let delta = [dir[0] * 10000.0, dir[1] * 10000.0, dir[2] * 10000.0];
                let limits = self.limits(&st);
                let d = if limits.is_some() { safety::clamp_jog(st.status.mpos, delta, limits) } else { [dir[0] * 1000.0, dir[1] * 1000.0, dir[2] * 1000.0] };
                if d.iter().all(|v| v.abs() < 1e-6) && dir[3] == 0.0 {
                    return Ok(json!({ "moved": false, "reason": "at travel limit" }));
                }
                let cfg = self.config();
                let feed = self.cap_feed(&st, x.feed.unwrap_or_else(|| self.active_preset(&cfg).feed), [d[0].abs() > 1e-6, d[1].abs() > 1e-6, d[2].abs() > 1e-6, dir[3] != 0.0]);
                *self.inner.jog_deadline.lock().unwrap() = Some(Instant::now() + Duration::from_millis(500));
                let mut cmd = String::from("$J=G21 G91");
                for (i, l) in ['X', 'Y', 'Z'].iter().enumerate() {
                    if d[i].abs() > 1e-6 {
                        cmd.push_str(&format!(" {l}{}", fmt_num(d[i])));
                    }
                }
                if dir[3] != 0.0 && self.rotary_y_active() {
                    if d[1] != 0.0 {
                        bail!("the rotary is on the Y port: jog Y or A, not both");
                    }
                    cmd.push_str(&format!(" Y{}", fmt_num(dir[3] * 100000.0)));
                } else if dir[3] != 0.0 {
                    cmd.push_str(&format!(" A{}", fmt_num(dir[3] * 100000.0)));
                }
                cmd.push_str(&format!(" F{}", fmt_num(feed)));
                self.send(&cmd).await?;
                Ok(json!({ "jogging": true, "command": cmd, "watchdog_ms": 500 }))
            }
            "jog_keepalive" => {
                let mut dl = self.inner.jog_deadline.lock().unwrap();
                if dl.is_some() {
                    *dl = Some(Instant::now() + Duration::from_millis(500));
                }
                Ok(json!({ "ok": true }))
            }
            "jog_stop" => {
                *self.inner.jog_deadline.lock().unwrap() = None;
                ctl.realtime(rt::JOG_CANCEL)?;
                Ok(json!({ "sent": "jog cancel" }))
            }
            "goto" => self.goto(a, origin).await,
            "goto_zero" => {
                let x: AxesArgs = args(a)?;
                let axes = x.axes.unwrap_or_else(|| "XY".into()).to_uppercase();
                let mut g = json!({});
                for c in axes.chars() {
                    match c { 'X' => g["x"] = json!(0.0), 'Y' => g["y"] = json!(0.0), 'Z' => g["z"] = json!(0.0), _ => {} }
                }
                self.goto(g, origin).await
            }
            "goto_corner" => {
                let x: CornerArgs = args(a)?;
                let st = self.require_connected()?;
                let l = self.limits(&st).ok_or_else(|| anyhow!("machine travel is unknown: home first and set $130/$131"))?;
                // 2 mm inside the travel so the move never trips a soft limit.
                let inset = 2.0;
                let (xl, xr) = (l.min[0] + inset, l.max[0] - inset);
                let (yf, yb) = (l.min[1] + inset, l.max[1] - inset);
                let (cx, cy) = match x.corner.as_str() {
                    "back_left" => (xl, yb),
                    "back_right" => (xr, yb),
                    "front_left" => (xl, yf),
                    "front_right" => (xr, yf),
                    c => bail!("unknown corner `{c}`: back_left, back_right, front_left, front_right"),
                };
                self.goto(json!({ "x": cx, "y": cy, "machine": true }), origin).await
            }
            "park" => {
                let p = self.config().park.ok_or_else(|| anyhow!("no park position saved (use park_set)"))?;
                self.goto(json!({"x": p[0], "y": p[1], "z": p[2], "machine": true}), origin).await
            }
            "park_set" => {
                let st = self.require_connected()?;
                let mut c = self.inner.cfg.lock().unwrap();
                c.park = Some(st.status.mpos);
                c.save()?;
                Ok(json!({ "park": st.status.mpos }))
            }
            "zero" => {
                let x: AxesArgs = args(a)?;
                self.require_connected()?;
                let axes = x.axes.unwrap_or_else(|| "XYZ".into()).to_uppercase();
                let words: String = axes.chars().filter(|c| "XYZA".contains(*c)).map(|c| format!(" {c}0")).collect();
                if words.is_empty() {
                    bail!("no valid axes in `{axes}`");
                }
                let line = format!("G10 L20 P0{words}");
                self.send(&line).await?;
                self.mark_zeroed(&line);
                let _ = self.send("$#").await;
                let st = ctl.wait_for(Duration::from_secs(2), |_| true).await?;
                Ok(json!({ "zeroed": axes, "wpos": st.status.wpos, "wco": st.status.wco }))
            }
            "set_position" => {
                let x: SetPosArgs = args(a)?;
                self.require_connected()?;
                let mut line = "G10 L20 P0".to_string();
                if let Some(v) = x.x { line.push_str(&format!(" X{}", fmt_num(v))); }
                if let Some(v) = x.y { line.push_str(&format!(" Y{}", fmt_num(v))); }
                if let Some(v) = x.z { line.push_str(&format!(" Z{}", fmt_num(v))); }
                if line.len() == 10 {
                    bail!("give at least one of x, y, z");
                }
                self.metric_modes().await?;
                self.send(&line).await?;
                self.mark_zeroed(&line);
                let _ = self.send("$#").await;
                Ok(json!({ "set": line }))
            }
            "wcs_select" => {
                let x: WcsArgs = args(a)?;
                if !(1..=6).contains(&x.wcs) {
                    bail!("wcs must be 1-6");
                }
                self.send(&format!("G{}", 53 + x.wcs as u32)).await?;
                let _ = self.send("$G").await;
                Ok(json!({ "wcs": format!("G{}", 53 + x.wcs as u32) }))
            }
            "offsets" => {
                self.require_connected()?;
                self.send("$#").await?;
                Ok(json!(ctl.state().offsets))
            }
            "override" => {
                let x: OverrideArgs = args(a)?;
                self.require_connected()?;
                let target = x.target.to_lowercase();
                if let Some(v) = x.value {
                    let cur = ctl.state().status.overrides;
                    let (now, reset, p10, m10, p1, m1) = match target.as_str() {
                        "feed" => (cur.feed, rt::FEED_100, rt::FEED_PLUS_10, rt::FEED_MINUS_10, rt::FEED_PLUS_1, rt::FEED_MINUS_1),
                        "spindle" => (cur.spindle, rt::SPINDLE_100, rt::SPINDLE_PLUS_10, rt::SPINDLE_MINUS_10, rt::SPINDLE_PLUS_1, rt::SPINDLE_MINUS_1),
                        "rapid" => {
                            let b = match v { 0..=37 => rt::RAPID_25, 38..=75 => rt::RAPID_50, _ => rt::RAPID_100 };
                            ctl.realtime(b)?;
                            return Ok(json!({ "rapid": v }));
                        }
                        _ => bail!("target must be feed, rapid or spindle"),
                    };
                    let v = v.clamp(10, 200) as i64;
                    let _ = now;
                    ctl.realtime(reset)?;
                    let mut diff = v - 100;
                    while diff >= 10 { ctl.realtime(p10)?; diff -= 10; }
                    while diff <= -10 { ctl.realtime(m10)?; diff += 10; }
                    while diff > 0 { ctl.realtime(p1)?; diff -= 1; }
                    while diff < 0 { ctl.realtime(m1)?; diff += 1; }
                    return Ok(json!({ target: v }));
                }
                let act = x.action.unwrap_or_else(|| "reset".into()).to_lowercase();
                let b = match (target.as_str(), act.as_str()) {
                    ("feed", "reset") => rt::FEED_100,
                    ("feed", "plus10") => rt::FEED_PLUS_10,
                    ("feed", "minus10") => rt::FEED_MINUS_10,
                    ("feed", "plus1") => rt::FEED_PLUS_1,
                    ("feed", "minus1") => rt::FEED_MINUS_1,
                    ("spindle", "reset") => rt::SPINDLE_100,
                    ("spindle", "plus10") => rt::SPINDLE_PLUS_10,
                    ("spindle", "minus10") => rt::SPINDLE_MINUS_10,
                    ("spindle", "plus1") => rt::SPINDLE_PLUS_1,
                    ("spindle", "minus1") => rt::SPINDLE_MINUS_1,
                    ("rapid", "reset" | "100") => rt::RAPID_100,
                    ("rapid", "50") => rt::RAPID_50,
                    ("rapid", "25") => rt::RAPID_25,
                    _ => bail!("unknown override {target} {act}"),
                };
                ctl.realtime(b)?;
                Ok(json!({ "sent": crate::controller::rt_name(b) }))
            }
            "spindle" => {
                let x: SpindleArgs = args(a)?;
                self.require_connected()?;
                let line = match x.state.to_lowercase().as_str() {
                    "off" => "M5".to_string(),
                    "cw" => format!("M3 S{}", fmt_num(x.rpm.ok_or_else(|| anyhow!("rpm is required"))?)),
                    "ccw" => format!("M4 S{}", fmt_num(x.rpm.ok_or_else(|| anyhow!("rpm is required"))?)),
                    _ => bail!("state must be cw, ccw or off"),
                };
                self.send(&line).await?;
                let mut sent = vec![line.clone()];
                let cfg = self.config();
                let laser = ctl.state().setting_f64(32).unwrap_or(0.0) == 1.0;
                if line != "M5" && cfg.spindle_dwell && !laser && cfg.spindle_delay_s > 0.0 {
                    let d = format!("G4 P{}", fmt_num(cfg.spindle_delay_s));
                    self.send(&d).await?;
                    sent.push(d);
                }
                Ok(json!({ "sent": line, "lines": sent }))
            }
            "spindles_list" => {
                let r = self.send("$spindles").await?;
                // grblHAL: "0 - name" lines; the current one may carry a "*".
                let list: Vec<Value> = r
                    .lines
                    .iter()
                    .filter_map(|l| {
                        let (n, rest) = l.split_once(" - ")?;
                        let cur = n.contains('*') || rest.contains('*') || rest.contains("active");
                        let n: u32 = n.trim_matches(|c: char| !c.is_ascii_digit()).parse().ok()?;
                        let name = rest.split(',').next().unwrap_or(rest).trim().trim_end_matches('*').trim();
                        Some(json!({ "number": n, "name": name, "current": cur }))
                    })
                    .collect();
                Ok(json!(list))
            }
            "spindle_select" => {
                let x: NumberArgs = args(a)?;
                self.require_connected()?;
                let line = format!("M104 Q{}", x.number);
                self.send(&line).await?;
                Ok(json!({ "sent": line }))
            }
            "coolant" => {
                let x: CoolantArgs = args(a)?;
                self.require_connected()?;
                let mut sent = vec![];
                if x.flood == Some(false) || x.mist == Some(false) {
                    self.send("M9").await?;
                    sent.push("M9");
                }
                if x.flood == Some(true) { self.send("M8").await?; sent.push("M8"); }
                if x.mist == Some(true) { self.send("M7").await?; sent.push("M7"); }
                Ok(json!({ "sent": sent }))
            }
            "laser_test" => {
                let x: LaserTestArgs = args(a)?;
                let st = self.require_connected()?;
                if st.setting_f64(32).unwrap_or(0.0) == 0.0 {
                    bail!("laser mode ($32) is off; turn it on with laser_mode first");
                }
                let secs = x.seconds.clamp(0.0, 10.0);
                self.send(&format!("G1 F1 M3 S{}", fmt_num(x.power))).await?;
                self.send(&format!("G4 P{}", fmt_num(secs))).await?;
                self.send("M5 S0").await?;
                self.sync().await?;
                Ok(json!({ "fired_seconds": secs, "power": x.power }))
            }
            "laser_mode" => {
                let x: EnabledArgs = args(a)?;
                self.require_connected()?;
                self.metric_modes().await?; // The laser offset below is in mm.
                let was = ctl.state().setting_f64(32).unwrap_or(0.0) == 1.0;
                let line = format!("$32={}", if x.enabled { 1 } else { 0 });
                self.send(&line).await?;
                // Keep separate speed ranges: save the old mode's $30/$31, load the new one's.
                if was != x.enabled {
                    let st = ctl.state();
                    let cur = [st.setting_f64(31).unwrap_or(0.0), st.setting_f64(30).unwrap_or(0.0)];
                    let new = {
                        let mut cfg = self.inner.cfg.lock().unwrap();
                        if was { cfg.laser_range = cur } else { cfg.spindle_range = cur }
                        cfg.save()?;
                        if x.enabled { cfg.laser_range } else { cfg.spindle_range }
                    };
                    self.send(&format!("$31={}", fmt_num(new[0]))).await?;
                    self.send(&format!("$30={}", fmt_num(new[1]))).await?;
                }
                let off = self.config().laser_offset;
                if off != [0.0, 0.0] {
                    // Shift the work zero so the laser lands where the spindle was zeroed.
                    let s = if x.enabled { 1.0 } else { -1.0 };
                    self.send(&format!("G10 L20 P0 X{} Y{}", fmt_num(ctl.state().status.wpos[0] - s * off[0]), fmt_num(ctl.state().status.wpos[1] - s * off[1]))).await?;
                }
                let _ = self.send("$$").await;
                Ok(json!({ "laser_mode": x.enabled }))
            }
            "file_load" => {
                let x: PathArgs = args(a)?;
                let text = std::fs::read_to_string(&x.path).with_context(|| format!("read {}", x.path))?;
                let name = std::path::Path::new(&x.path).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| x.path.clone());
                let info = self.load_text(name.clone(), Some(x.path.clone()), &text).await?;
                let mut out = json!({ "name": name, "info": info });
                // Optional: check every new file in the controller's check mode.
                let st = ctl.state();
                if self.config().check_on_load && st.connection.state == ConnState::Connected && st.is_idle() {
                    out["check_mode"] = self.check_mode_run().await?;
                }
                Ok(out)
            }
            "file_load_text" => {
                let x: TextFileArgs = args(a)?;
                let info = self.load_text(x.name.clone(), None, &x.gcode).await?;
                Ok(json!({ "name": x.name, "info": info }))
            }
            "file_info" => {
                let f = self.loaded_file().ok_or_else(|| anyhow!("no file loaded"))?;
                Ok(json!({ "name": f.name, "path": f.path, "info": f.info }))
            }
            "file_text" => {
                let f = self.loaded_file().ok_or_else(|| anyhow!("no file loaded"))?;
                Ok(json!({ "name": f.name, "revision": self.file_revision(), "text": f.lines.join("\n") }))
            }
            "file_lines" => {
                let x: FileLinesArgs = args(a)?;
                let f = self.loaded_file().ok_or_else(|| anyhow!("no file loaded"))?;
                let from = x.from.unwrap_or(1).max(1);
                let count = x.count.unwrap_or(50).min(2000);
                let lines: Vec<Value> = f.lines.iter().enumerate().skip(from - 1).take(count).map(|(i, l)| json!({ "line": i + 1, "text": l })).collect();
                Ok(json!({ "total": f.lines.len(), "lines": lines }))
            }
            "file_save" => {
                let x: FileSaveArgs = args(a)?;
                let f = self.loaded_file();
                let path = x.path.or_else(|| f.as_ref().and_then(|f| f.path.clone())).ok_or_else(|| anyhow!("give a path"))?;
                let text = match x.gcode {
                    Some(g) => g,
                    None => f.as_ref().map(|f| f.lines.join("\n")).ok_or_else(|| anyhow!("no program to save"))?,
                };
                std::fs::write(&path, &text).with_context(|| format!("write {path}"))?;
                let name = std::path::Path::new(&path).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                let info = self.load_text(name, Some(path.clone()), &text).await?;
                Ok(json!({ "saved": path, "info": info }))
            }
            "file_unload" => {
                let _program = self.change_program()?;
                *self.inner.file.lock().unwrap() = None;
                self.inner.file_rev.fetch_add(1, Ordering::Relaxed);
                ctl.unload().await?;
                Ok(json!({ "unloaded": true }))
            }
            "recent_files" => Ok(json!(self.config().recent_files)),
            "watch_files" => {
                let dir = self.config().watch_dir;
                if dir.trim().is_empty() {
                    return Ok(json!({ "dir": null, "files": [] }));
                }
                Ok(json!({ "dir": dir, "files": watch_files(std::path::Path::new(&dir))? }))
            }
            "job_dry_run" => {
                let x: DryRunArgs = args(a)?;
                let p = self.preflight()?;
                let mut out = json!(p);
                if x.check {
                    let r = self.check_mode_run().await?;
                    out["check_mode"] = r;
                }
                Ok(out)
            }
            "job_run" => self.job_run(a, origin).await,
            "job_pause" => self.job_pause().await,
            "job_resume" => self.job_resume().await,
            "file_reload" => {
                let f = self.loaded_file().ok_or_else(|| anyhow!("no file loaded"))?;
                let path = f.path.clone().ok_or_else(|| anyhow!("this program was not loaded from a file"))?;
                Box::pin(self.dispatch("file_load", json!({ "path": path }), origin)).await
            }
            "job_stop" => {
                ctl.stop().await?;
                Ok(json!({ "stopping": true }))
            }
            "job_status" => Ok(json!(ctl.state().job)),
            "job_outline" => {
                let x: OutlineArgs = args(a)?;
                let st = self.require_connected()?;
                if origin == Origin::Agent {
                    self.require_spindle_off(&st, "trace the outline")?;
                }
                let f = self.loaded_file().ok_or_else(|| anyhow!("no file loaded"))?;
                let cfg = self.config();
                let safe = f.info.bounds.map(|b| b.max[2]).unwrap_or(0.0).max(cfg.safe_height);
                let laser = st.settings.get(&32).is_some_and(|v| v.trim() == "1");
                let power = if laser { cfg.laser_outline_power.clamp(0.0, 100.0) } else { 0.0 };
                if power > 0.0 && origin == Origin::Agent {
                    bail!("a person must start a laser outline with the laser on (it fires the laser)");
                }
                // A laser only fires on feed moves, so a lit outline never uses rapids.
                let feed = x.feed.unwrap_or(cfg.outline_feed);
                let feed = if power > 0.0 && feed <= 0.0 { 1000.0 } else { feed };
                let mut lines = generators::outline(&f.segments, x.style.unwrap_or(OutlineStyle::Square), safe, feed);
                if lines.is_empty() {
                    bail!("the file has no moves");
                }
                if power > 0.0 {
                    let max_s = st.settings.get(&30).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(1000.0);
                    lines.insert(3, format!("M4 S{}", fmt_num((max_s * power / 100.0).round())));
                    lines.push("M5 S0".into());
                }
                // Check the outline corners fit.
                let p = self.preflight()?;
                if p.blocking.iter().any(|b| b.id.starts_with("out_of_bounds")) {
                    bail!("outline would leave machine travel: {}", serde_json::to_string(&p.blocking)?);
                }
                for l in &lines {
                    self.send(l).await?;
                }
                self.sync().await?;
                Ok(json!({ "traced": lines.iter().filter(|l| l.contains(" X")).count(), "laser_power": power, "gcode": lines }))
            }
            "probe" => {
                let x: ProbeArgs = args(a)?;
                let st = self.require_connected()?;
                self.require_spindle_off(&st, "probe")?;
                if st.status.state != "Idle" {
                    bail!("machine must be Idle to probe (now {})", st.status.state);
                }
                self.tc_step_allowed("probe", self.tc_config().strategy)?;
                let pc = probe_config(self.config().probe, &x)?;
                // Owner decision 2026-12-13: a probe works in any pause of a job,
                // and the job goes on as before: in its modes, from its place.
                let _work = if st.job_active() {
                    if x.kind != ProbeKind::Z {
                        bail!("only Z may be probed while a job waits: a new X or Y zero would move the rest of the job; stop the job first");
                    }
                    let work = self.waiting_work()?;
                    self.keep_job_modes(Some((st.status.mpos[2], pc.fast_feed))).await?;
                    Some(work)
                } else {
                    None
                };
                let res = self.run_probe(x.kind, x.corner.unwrap_or_default(), &pc).await;
                let back = self.put_job_back().await;
                res.and_then(|v| back.map(|_| v))
            }
            "probe_plan" => {
                let x: ProbeArgs = args(a)?;
                let pc = probe_config(self.config().probe, &x)?;
                let steps = generators::probe_steps(x.kind, x.corner.unwrap_or_default(), &pc);
                Ok(json!({
                    "plate": pc.plate,
                    "lines": generators::probe_plan_lines(&steps),
                    "path": generators::probe_plan_path(&steps),
                }))
            }
            "probe_test" => {
                let st = self.require_connected()?;
                let mut t = json!({ "triggered": st.status.pins.contains('P'), "pins": st.status.pins });
                if !crate::profiles::shows_probe_pin(st.connection.machine.as_deref()) {
                    t["board_reports_probe"] = json!(false);
                    t["note"] = json!(PROBE_PIN_HIDDEN);
                }
                Ok(t)
            }
            "macro_list" => Ok(json!(config::load_macros())),
            "macro_save" => {
                let x: MacroSaveArgs = args(a)?;
                if x.name.trim().is_empty() {
                    bail!("give the macro a name");
                }
                // Check the macro language now, not at run time.
                let vars = self.macro_vars(&ctl.state());
                let mut g = self.inner.globals.lock().unwrap().clone();
                if let Err(e) = crate::macros::expand(&x.gcode, &vars, &mut g) {
                    if !e.to_string().contains("unknown name") {
                        bail!("macro has a mistake: {e}");
                    }
                }
                let mut m = config::load_macros();
                let old = x.old_name.clone().unwrap_or_else(|| x.name.clone());
                if old != x.name && m.iter().any(|o| o.name == x.name) {
                    bail!("a macro named `{}` already exists", x.name);
                }
                let new = Macro { name: x.name.clone(), description: x.description.unwrap_or_default(), gcode: x.gcode };
                // Keep the macro's place when it is edited.
                match m.iter().position(|o| o.name == old) {
                    Some(i) => m[i] = new,
                    None => m.push(new),
                }
                config::save_macros(&m)?;
                Ok(json!({ "saved": x.name }))
            }
            "macro_move" => {
                let x: MacroMoveArgs = args(a)?;
                let mut m = config::load_macros();
                let i = m.iter().position(|o| o.name == x.name).ok_or_else(|| anyhow!("no macro named `{}`", x.name))?;
                let item = m.remove(i);
                m.insert(x.index.min(m.len()), item);
                config::save_macros(&m)?;
                Ok(json!(m.iter().map(|o| o.name.clone()).collect::<Vec<_>>()))
            }
            "macro_globals" => Ok(json!(*self.inner.globals.lock().unwrap())),
            "toolchange_status" => Ok(self.tc_status()),
            "rotary_status" => Ok(self.rotary_status()),
            "rotary_mode" => {
                let x: RotaryModeArgs = args(a)?;
                self.rotary_mode(x.on).await
            }
            "rotary_settings" => {
                let x: RotarySettingsArgs = args(a)?;
                self.rotary_settings(x.resolution, x.max_rate).await
            }
            "rotary_surfacing_generate" => {
                let x: RotarySurfacingArgs = args(a)?;
                let g = rotary::rotary_surfacing(&x.params)?;
                let info = if x.load.unwrap_or(true) { Some(self.load_text("rotary-surfacing.nc".into(), None, &g).await?) } else { None };
                Ok(json!({ "gcode": g, "loaded": info.is_some(), "info": info }))
            }
            "rotary_track_holes_generate" => {
                let x: TrackHolesArgs = args(a)?;
                let g = rotary::track_holes(&x.params)?;
                let info = if x.load.unwrap_or(true) { Some(self.load_text("track-holes.nc".into(), None, &g).await?) } else { None };
                Ok(json!({ "gcode": g, "loaded": info.is_some(), "info": info, "holes": x.params.layout.holes().len() }))
            }
            "machine_profiles" => Ok(self.machine_profiles()),
            "machine_profile_set" => {
                let x: ProfileSetArgs = args(a)?;
                self.machine_profile_set(&x.id, x.apply_settings).await
            }
            "rotary_find_center" => {
                let x: RotaryCenterArgs = args(a)?;
                self.rotary_find_center(x.offset, x.reach, x.below).await
            }
            "rotary_probe_z" => {
                let x: RotaryProbeArgs = args(a)?;
                self.rotary_probe_z(x.offset).await
            }
            "toolchange_step" => {
                let x: TcStepArgs = args(a)?;
                self.require_connected()?;
                self.tc_step(&x.step).await
            }
            "toolchange_continue" => {
                let x: TcContinueArgs = args(a)?;
                self.tc_continue(x.force.unwrap_or(false)).await
            }
            "tool_length_probe" => {
                let st = self.require_connected()?;
                if !st.is_idle() {
                    bail!("the machine must be idle (now {})", st.status.state);
                }
                self.tc_step("probe_length").await
            }
            "toolchange_ack" => {
                let st = self.require_connected()?;
                if st.status.state != "Tool" {
                    bail!("the controller is not waiting for a tool change (state {})", st.status.state);
                }
                ctl.realtime(0xA3)?;
                Ok(json!({ "acknowledged": true }))
            }
            "mdi_list" => Ok(json!(self.config().mdi)),
            "mdi_save" => {
                let x: MdiArgs = args(a)?;
                let mut c = self.inner.cfg.lock().unwrap();
                match c.mdi.iter_mut().find(|m| m.name == x.name) {
                    Some(m) => m.command = x.command.clone(),
                    None => c.mdi.push(config::MdiCommand { name: x.name.clone(), command: x.command.clone() }),
                }
                c.save()?;
                Ok(json!(c.mdi))
            }
            "mdi_delete" => {
                let x: NameArgs = args(a)?;
                let mut c = self.inner.cfg.lock().unwrap();
                c.mdi.retain(|m| m.name != x.name);
                c.save()?;
                Ok(json!(c.mdi))
            }
            "console_clear" => {
                self.inner.console.lock().unwrap().clear();
                Ok(json!({ "cleared": true }))
            }
            "macro_delete" => {
                let x: NameArgs = args(a)?;
                let mut m = config::load_macros();
                let n = m.len();
                m.retain(|x2| x2.name != x.name);
                if m.len() == n {
                    bail!("no macro named `{}`", x.name);
                }
                config::save_macros(&m)?;
                Ok(json!({ "deleted": x.name }))
            }
            "macro_run" => {
                let x: NameArgs = args(a)?;
                self.require_connected()?;
                let m = config::load_macros().into_iter().find(|m| m.name == x.name).ok_or_else(|| anyhow!("no macro named `{}`", x.name))?;
                let st = ctl.state();
                let vars = self.macro_vars(&st);
                let steps = {
                    let mut g = self.inner.globals.lock().unwrap();
                    crate::macros::expand(&m.gcode, &vars, &mut g)?
                };
                let mut sent = vec![];
                let mut metric = false;
                for s in steps {
                    match s {
                        crate::macros::Step::Wait => self.sync().await?,
                        crate::macros::Step::Send(c) => {
                            self.metric_before(&c, &mut metric).await?;
                            self.send(&c).await?;
                            self.after_command(&c).await;
                            sent.push(c);
                        }
                    }
                }
                self.sync().await?;
                Ok(json!({ "ran": m.name, "sent": sent }))
            }
            "macro_export" => {
                let x: PathArgs = args(a)?;
                std::fs::write(&x.path, serde_json::to_string_pretty(&config::load_macros())?)?;
                Ok(json!({ "exported": x.path }))
            }
            "macro_import" => {
                let x: PathArgs = args(a)?;
                let new: Vec<Macro> = serde_json::from_str(&std::fs::read_to_string(&x.path)?)?;
                let mut m = config::load_macros();
                for n in &new {
                    m.retain(|o| o.name != n.name);
                    m.push(n.clone());
                }
                config::save_macros(&m)?;
                Ok(json!({ "imported": new.len() }))
            }
            "settings_list" => {
                let x: FilterArgs = args(a)?;
                let st = self.require_connected()?;
                // During a job or a hold the controller cannot answer `$$`; show the last values read.
                if !st.job_active() && !st.on_hold() {
                    self.send("$$").await?;
                }
                self.ensure_fwinfo().await;
                let fw = self.inner.fw.lock().unwrap().clone();
                let st = ctl.state();
                let snap = config::load_snapshot(&self.machine_key()).unwrap_or_default();
                let f = x.filter.map(|s| s.to_lowercase());
                let v: Vec<Value> = st
                    .settings
                    .iter()
                    .filter_map(|(k, v)| {
                        let h = codes::setting(*k);
                        let fs = fw.settings.get(k);
                        let row = json!({
                            "key": k,
                            "value": v,
                            "name": fs.map(|f| f.name.clone()).or(h.as_ref().map(|h| h.name.to_string())),
                            "unit": fs.map(|f| f.unit.clone()).or(h.as_ref().map(|h| h.unit.to_string())),
                            "help": h.as_ref().map(|h| h.help),
                            "group": fs.and_then(|f| fw.groups.get(&f.group).cloned()).unwrap_or_else(|| codes::setting_group(*k).to_string()),
                            "kind": fs.map(|f| f.kind).unwrap_or_else(|| codes::setting_kind(*k)),
                            "snapshot": snap.get(k),
                            "changed": snap.get(k).is_some_and(|s| !same_value(s, v)),
                            "options": fs.map(|f| f.options()).unwrap_or_default(),
                            "min": fs.and_then(|f| f.min.clone()),
                            "max": fs.and_then(|f| f.max.clone()),
                        });
                        match &f {
                            Some(f) if !row.to_string().to_lowercase().contains(f.as_str()) => None,
                            _ => Some(row),
                        }
                    })
                    .collect();
                Ok(json!(v))
            }
            "settings_set" => {
                let x: SettingsSetArgs = args(a)?;
                self.require_connected()?;
                let line = format!("${}={}", x.key, x.value.trim());
                self.send(&line).await?;
                let _ = self.send("$$").await;
                Ok(json!({ "set": line }))
            }
            "settings_set_many" => {
                let x: SettingsManyArgs = args(a)?;
                self.require_connected()?;
                let mut applied = vec![];
                let mut errors = vec![];
                for (k, v) in &x.values {
                    let line = format!("${k}={}", v.trim());
                    match self.send(&line).await {
                        Ok(_) => applied.push(line),
                        Err(e) => errors.push(format!("${k}: {e}")),
                    }
                }
                let _ = self.send("$$").await;
                Ok(json!({ "applied": applied, "errors": errors }))
            }
            "settings_snapshot" => {
                let st = self.require_connected()?;
                self.send("$$").await?;
                let st2 = ctl.state();
                config::save_snapshot(&self.machine_key(), &st2.settings)?;
                let _ = st;
                Ok(json!({ "saved": st2.settings.len() }))
            }
            "settings_reset" => {
                let x: KeyArgs = args(a)?;
                self.require_connected()?;
                let snap = config::load_snapshot(&self.machine_key()).ok_or_else(|| anyhow!("no snapshot for this machine yet"))?;
                let v = snap.get(&x.key).ok_or_else(|| anyhow!("${} is not in the snapshot", x.key))?;
                let line = format!("${}={v}", x.key);
                self.send(&line).await?;
                let _ = self.send("$$").await;
                Ok(json!({ "set": line }))
            }
            "backups_list" => {
                let dir = config::home_dir().join("backups");
                let mut v: Vec<String> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path().to_string_lossy().to_string()).collect();
                v.sort();
                Ok(json!(v))
            }
            "config_export" => {
                let x: PathArgs = args(a)?;
                std::fs::write(&x.path, toml::to_string_pretty(&self.config())?)?;
                Ok(json!({ "exported": x.path }))
            }
            "config_import" => {
                let x: PathArgs = args(a)?;
                let t = std::fs::read_to_string(&x.path)?;
                let new: Config = toml::from_str(&t).map_err(|e| anyhow!("not an xsender settings file: {e}"))?;
                let mut c = self.inner.cfg.lock().unwrap();
                // Machine safety rules stay as they are: they are not preferences.
                let machines = c.machines.clone();
                *c = new;
                c.machines = machines;
                c.save()?;
                Ok(json!(*c))
            }
            "config_reset" => {
                let mut c = self.inner.cfg.lock().unwrap();
                // The old preferences are saved first: no copy, no reset.
                c.save_reset_export(&config::home_dir(), now_ms())?;
                // Saved before it is kept: a settings file that cannot be
                // written leaves the daemon's preferences as they were.
                let reset = c.with_preferences_reset();
                reset.save()?;
                *c = reset;
                Ok(json!(*c))
            }
            "settings_export" => {
                let x: PathArgs = args(a)?;
                self.require_connected()?;
                self.send("$$").await?;
                let st = ctl.state();
                let text: String = st.settings.iter().map(|(k, v)| format!("${k}={v}\n")).collect();
                std::fs::write(&x.path, text)?;
                Ok(json!({ "exported": st.settings.len(), "path": x.path }))
            }
            "settings_import" => {
                let x: PathArgs = args(a)?;
                self.require_connected()?;
                let text = std::fs::read_to_string(&x.path)?;
                let mut n = 0;
                let mut errors = vec![];
                for l in text.lines() {
                    let l = l.trim();
                    if let protocol::Incoming::Setting(k, v) = protocol::parse_line(l) {
                        match self.send(&format!("${k}={v}")).await {
                            Ok(_) => n += 1,
                            Err(e) => errors.push(format!("${k}: {e}")),
                        }
                    }
                }
                let _ = self.send("$$").await;
                Ok(json!({ "applied": n, "errors": errors }))
            }
            "settings_restore_defaults" => {
                self.require_connected()?;
                self.send("$RST=$").await?;
                tokio::time::sleep(Duration::from_millis(500)).await;
                let _ = self.send("$$").await;
                Ok(json!({ "restored": true }))
            }
            "config_get" => Ok(json!(self.config())),
            "shortcuts_export" => {
                let x: ExportArgs = args(a)?;
                let c = self.config();
                let body = match x.format.as_deref().unwrap_or("json") {
                    "json" => serde_json::to_string_pretty(&json!({ "shortcuts": c.shortcuts, "disabled": c.shortcuts_disabled }))?,
                    "html" => {
                        let esc = |t: &str| t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
                        let mut h = String::from("<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>xsender shortcuts</title><style>body{font:13px sans-serif}td,th{padding:3px 10px;border-bottom:1px solid #ccc;text-align:left}</style></head><body><h1>xsender keyboard shortcuts</h1><table><tr><th>Action</th><th>Keys</th></tr>");
                        for (k, v) in &c.shortcuts {
                            if !v.is_empty() && !c.shortcuts_disabled.contains(k) {
                                h.push_str(&format!("<tr><td>{}</td><td>{}</td></tr>", esc(&k.replace('_', " ")), esc(v)));
                            }
                        }
                        h.push_str("</table></body></html>");
                        h
                    }
                    f => bail!("unknown format `{f}`: json or html"),
                };
                std::fs::write(&x.path, body).with_context(|| format!("write {}", x.path))?;
                Ok(json!({ "path": x.path, "count": c.shortcuts.len() }))
            }
            "shortcuts_import" => {
                let x: PathArgs = args(a)?;
                let v: Value = serde_json::from_str(&std::fs::read_to_string(&x.path).with_context(|| format!("read {}", x.path))?)?;
                let map: std::collections::BTreeMap<String, String> = serde_json::from_value(v["shortcuts"].clone()).map_err(|e| anyhow!("no shortcuts in file: {e}"))?;
                let disabled: Vec<String> = serde_json::from_value(v["disabled"].clone()).unwrap_or_default();
                let mut c = self.inner.cfg.lock().unwrap();
                let n = map.len();
                c.shortcuts.extend(map);
                c.shortcuts_disabled = disabled;
                c.save()?;
                Ok(json!({ "imported": n }))
            }
            "config_set" => {
                let x: PatchArgs = args(a)?;
                let mut c = self.inner.cfg.lock().unwrap();
                let mut v = serde_json::to_value(&*c)?;
                merge(&mut v, &x.patch);
                let new: Config = serde_json::from_value(v).map_err(|e| anyhow!("invalid settings: {e}"))?;
                *c = new;
                c.save()?;
                crate::controller::set_lost_after(Duration::from_secs_f64(c.status_timeout_s));
                Ok(json!(*c))
            }
            "policy_get" => Ok(json!({ "machine": self.machine_key(), "policy": self.policy() })),
            "policy_set" => {
                let x: PolicySetArgs = args(a)?;
                let key = x.machine.unwrap_or_else(|| self.machine_key());
                if key.is_empty() {
                    bail!("not connected: give `machine`");
                }
                let mut c = self.inner.cfg.lock().unwrap();
                c.machines.insert(key.clone(), x.policy.clone());
                c.save()?;
                Ok(json!({ "machine": key, "policy": x.policy }))
            }
            "approvals_list" => Ok(json!(self.approvals())),
            "approve" => {
                let x: IdArgs = args(a)?;
                self.decide(x.id, true)
            }
            "deny" => {
                let x: IdArgs = args(a)?;
                self.decide(x.id, false)
            }
            "surfacing_generate" => {
                let mut x: SurfacingArgs = args(a)?;
                if x.from_current.unwrap_or(false) {
                    let st = self.require_connected()?;
                    x.params.origin = [st.status.wpos[0], st.status.wpos[1]];
                }
                let g = generators::surfacing(&x.params)?;
                let info = if x.load.unwrap_or(true) { Some(self.load_text("surfacing.nc".into(), None, &g).await?) } else { None };
                Ok(json!({ "gcode": g, "loaded": info.is_some(), "info": info }))
            }
            "calibrate_steps" => {
                let x: CalibrateArgs = args(a)?;
                let st = self.require_connected()?;
                let axis = match x.axis.to_lowercase().as_str() { "x" => 0, "y" => 1, "z" => 2, _ => bail!("axis must be x, y or z") };
                if x.measured_mm <= 0.0 || x.commanded_mm <= 0.0 {
                    bail!("distances must be positive");
                }
                let cur = st.setting_f64(100 + axis as u32).ok_or_else(|| anyhow!("steps/mm not known"))?;
                let new = cur * x.commanded_mm / x.measured_mm;
                if x.apply {
                    self.send(&format!("${}={:.3}", 100 + axis, new)).await?;
                    let _ = self.send("$$").await;
                }
                Ok(steps_answer(axis, cur, new, x.apply))
            }
            "squaring_calc" => {
                let x: SquaringArgs = args(a)?;
                let ideal = (x.width.powi(2) + x.height.powi(2)).sqrt();
                let diff = x.diagonal_a - x.diagonal_b;
                // Small-angle skew estimate from the diagonal difference.
                let skew_rad = diff / (2.0 * x.width * x.height / ideal);
                let skew_deg = skew_rad.to_degrees();
                let offset_mm = skew_rad * x.height;
                Ok(json!({
                    "ideal_diagonal": ideal,
                    "difference_mm": diff,
                    "skew_degrees": skew_deg,
                    "y_gantry_offset_mm_over_height": offset_mm,
                    "square": diff.abs() < 0.5,
                    "advice": if diff.abs() < 0.5 { "Within 0.5 mm: square enough for most work." } else if diff > 0.0 { "Diagonal A is longer: advance the right side of the gantry by the offset shown, or adjust dual-motor homing offset." } else { "Diagonal B is longer: advance the left side of the gantry by the offset shown." },
                }))
            }
            "alarm_help" | "error_help" => {
                let x: CodeArgs = args(a)?;
                if ctl.state().connection.state == crate::state::ConnState::Connected {
                    self.ensure_fwinfo().await;
                }
                let fw = self.inner.fw.lock().unwrap().clone();
                let (texts, one, all): (&std::collections::BTreeMap<u32, String>, fn(u32) -> codes::CodeHelp, fn() -> Vec<codes::CodeHelp>) =
                    if name == "alarm_help" { (&fw.alarms, codes::alarm, codes::all_alarms) } else { (&fw.errors, codes::error, codes::all_errors) };
                let row = |h: codes::CodeHelp| json!({ "code": h.code, "title": h.title, "help": h.help, "firmware_text": texts.get(&h.code) });
                Ok(match x.code { Some(c) => row(one(c)), None => json!(all().into_iter().map(row).collect::<Vec<_>>()) })
            }
            "firmware_info" => {
                self.require_connected()?;
                self.ensure_fwinfo().await;
                let st = ctl.state();
                let fw = self.inner.fw.lock().unwrap().clone();
                Ok(json!({
                    "firmware": st.connection.firmware,
                    "assumed": st.connection.firmware_assumed,
                    "version": st.connection.version,
                    "options": st.connection.options,
                    "axes": st.connection.axes,
                    "rx_buffer": st.connection.rx_buffer,
                    "planner_blocks": st.connection.planner_blocks,
                    "setting_groups": fw.groups,
                    "described_settings": fw.settings.len(),
                    "alarm_texts": fw.alarms.len(),
                    "error_texts": fw.errors.len(),
                }))
            }
            "steppers_lock" => {
                let x: EnabledArgs = args(a)?;
                let st = self.require_connected()?;
                if x.enabled {
                    let cur = st.settings.get(&1).cloned().unwrap_or_else(|| "25".into());
                    if cur != "255" {
                        *self.inner.idle_delay_restore.lock().unwrap() = Some(cur);
                    }
                    self.send("$1=255").await?;
                } else {
                    let back = self.inner.idle_delay_restore.lock().unwrap().take().unwrap_or_else(|| "25".into());
                    self.send(&format!("$1={back}")).await?;
                }
                self.send("$$").await?;
                Ok(json!({ "locked": x.enabled, "step_idle_delay": ctl.state().settings.get(&1) }))
            }
            "status_full" => {
                let st = self.require_connected()?;
                let seq = st.status.seq;
                let b = if st.connection.firmware == Some(crate::protocol::Firmware::GrblHal) { rt::STATUS_FULL } else { rt::STATUS };
                ctl.realtime(b)?;
                let st = ctl.wait_for(Duration::from_secs(3), |s| s.status.seq > seq).await?;
                Ok(json!(st.status))
            }
            "reboot" => {
                let st = self.require_connected()?;
                if st.connection.firmware != Some(crate::protocol::Firmware::GrblHal) {
                    bail!("reboot needs grblHAL ($REBOOT); use soft_reset on grbl");
                }
                if st.job_active() {
                    bail!("stop the job before rebooting the controller");
                }
                match self.send("$REBOOT").await {
                    Ok(r) => Ok(json!({ "sent": "$REBOOT", "ok": true, "reply": r.lines })),
                    Err(e) => Ok(json!({ "sent": "$REBOOT", "ok": false, "reply": format!("{e:#}") })),
                }
            }
            "stats" => {
                let h = config::read_history();
                let jobs: Vec<&HistoryEntry> = h.iter().filter(|e| e.kind == "job").collect();
                let total: f64 = jobs.iter().map(|e| e.seconds).sum();
                let longest = jobs.iter().map(|e| e.seconds).fold(0.0, f64::max);
                let mut per: std::collections::BTreeMap<String, (usize, f64)> = Default::default();
                for j in &jobs {
                    let e = per.entry(j.machine.clone()).or_default();
                    e.0 += 1;
                    e.1 += j.seconds;
                }
                let completed = jobs.iter().filter(|e| e.state == "completed").count();
                Ok(json!({
                    "jobs": jobs.len(),
                    "completed": completed,
                    "cancelled_or_failed": jobs.len() - completed,
                    "cutting_seconds": total,
                    "average_seconds": if jobs.is_empty() { 0.0 } else { total / jobs.len() as f64 },
                    "longest_seconds": longest,
                    "alarms": h.iter().filter(|e| e.kind == "alarm").count(),
                    "per_machine": per.into_iter().map(|(k, (n, s))| json!({ "machine": k, "jobs": n, "seconds": s })).collect::<Vec<_>>(),
                }))
            }
            "history" => {
                let x: LimitArgs = args(a)?;
                let h = config::read_history();
                let n = x.limit.unwrap_or(50);
                Ok(json!(h.into_iter().rev().take(n).collect::<Vec<_>>()))
            }
            "history_clear" => {
                let x: KindArgs = args(a)?;
                match x.kind.as_deref() {
                    None => config::clear_history()?,
                    // "job" keeps alarms and errors; "alarm" clears alarms and errors.
                    Some(k) => {
                        let keep: Vec<HistoryEntry> = config::read_history().into_iter().filter(|e| if k == "job" { e.kind != "job" } else { e.kind == "job" }).collect();
                        config::clear_history()?;
                        for e in &keep {
                            config::append_history(e);
                        }
                    }
                }
                Ok(json!({ "cleared": x.kind.unwrap_or_else(|| "all".into()) }))
            }
            "maintenance_list" => {
                let m = config::load_maintenance();
                let v: Vec<Value> = m.iter().map(|t| json!({ "task": t, "due": t.hours_since_reset >= t.interval_hours })).collect();
                Ok(json!(v))
            }
            "maintenance_set" => {
                let x: MaintenanceArgs = args(a)?;
                config::save_maintenance(&x.tasks)?;
                Ok(json!({ "saved": x.tasks.len() }))
            }
            "maintenance_reset" => {
                let x: NameArgs = args(a)?;
                let mut m = config::load_maintenance();
                let t = m.iter_mut().find(|t| t.name == x.name).ok_or_else(|| anyhow!("no task `{}`", x.name))?;
                t.hours_since_reset = 0.0;
                config::save_maintenance(&m)?;
                Ok(json!({ "reset": x.name }))
            }
            "machine_summary" => {
                let st = self.require_connected()?;
                let f = |k: u32| st.setting_f64(k);
                let on = |k: u32| f(k).map(|v| v != 0.0);
                let axes = st.axis_letters();
                let dir = f(23).unwrap_or(0.0) as u32;
                // Homing direction bits: set = toward the negative end.
                let corner = format!("{} {}", if dir & 2 != 0 { "front" } else { "back" }, if dir & 1 != 0 { "left" } else { "right" });
                Ok(json!({
                    "axes": axes,
                    "travel_mm": [f(130), f(131), f(132)],
                    "soft_limits": on(20),
                    "hard_limits": on(21),
                    "homing": on(22),
                    "home_corner": corner,
                    "max_rate_mm_min": [f(110), f(111), f(112)],
                    "steps_per_mm": [f(100), f(101), f(102)],
                }))
            }
            "diagnostics" => {
                let x: PathArgs = args(a)?;
                let st = ctl.state();
                let alarms: Vec<HistoryEntry> = config::read_history().into_iter().filter(|e| e.kind != "job").rev().take(50).collect();
                let console: Vec<ConsoleLine> = self.inner.console.lock().unwrap().iter().rev().take(500).cloned().collect();
                let bundle = json!({
                    "xsender_version": env!("CARGO_PKG_VERSION"),
                    "os": std::env::consts::OS,
                    "machine": st,
                    "file": self.file_summary(),
                    "recent_alarms": alarms,
                    "console": console,
                    "config": self.config(),
                });
                if !x.path.to_lowercase().ends_with(".zip") {
                    std::fs::write(&x.path, serde_json::to_string_pretty(&bundle)?)?;
                    return Ok(json!({ "written": x.path }));
                }
                // ZIP: a plain-text report plus the raw parts.
                let c = &st.connection;
                let mut report = vec![
                    format!("xsender diagnostics, version {}", env!("CARGO_PKG_VERSION")),
                    format!("Written: {}", config::utc_stamp(now_ms() / 1000)),
                    format!("Computer: {} {}", std::env::consts::OS, std::env::consts::ARCH),
                    format!("Connection: {:?} {:?}", c.state, c.target),
                    format!("Firmware: {:?} {}", c.firmware, c.version.clone().unwrap_or_default()),
                    format!("State: {}  Work position: {:?}  Machine position: {:?}", st.status.state, st.status.wpos, st.status.mpos),
                    String::new(),
                    "Recent alarms and errors:".into(),
                ];
                report.extend(alarms.iter().map(|e| format!("  {}  {}", config::utc_stamp(e.at), e.name)));
                if alarms.is_empty() {
                    report.push("  none".into());
                }
                let settings: String = st.settings.iter().map(|(k, v)| format!("${k}={v}\n")).collect();
                let mut files = vec![
                    ("report.txt".to_string(), (report.join("\n") + "\n").into_bytes()),
                    ("settings.txt".to_string(), settings.into_bytes()),
                    ("machine.json".to_string(), serde_json::to_vec_pretty(&st)?),
                    ("alarms.json".to_string(), serde_json::to_vec_pretty(&alarms)?),
                    ("console.txt".to_string(), console.iter().rev().map(|l| format!("{} {}\n", if l.dir == "out" { ">" } else { "<" }, l.text)).collect::<String>().into_bytes()),
                    ("preferences.json".to_string(), serde_json::to_vec_pretty(&self.config())?),
                ];
                if let Some(f) = self.loaded_file() {
                    files.push((format!("program/{}", f.name.replace(['/', '\\'], "_")), (f.lines.join("\n") + "\n").into_bytes()));
                }
                std::fs::write(&x.path, crate::ziplite::zip(&files))?;
                Ok(json!({ "written": x.path, "files": files.iter().map(|f| f.0.clone()).collect::<Vec<_>>() }))
            }
            other => bail!("operation `{other}` is in the catalogue but not implemented"),
        }
    }

    fn active_preset(&self, cfg: &Config) -> config::JogPreset {
        match cfg.jog.active.as_str() {
            "rapid" => cfg.jog.rapid.clone(),
            "precise" => cfg.jog.precise.clone(),
            _ => cfg.jog.normal.clone(),
        }
    }

    /// Resumes a paused job. The person's resume code goes first, when the
    /// machine rests or the pause code ran. During a hold with neither there is
    /// nothing to undo, and with code under way only the hold ends. Also behind
    /// `cycle_start`, so it is not a nested `dispatch` (see [`Self::goto`]).
    async fn job_resume(&self) -> Result<Value> {
        let code = self.config().automations.on_resume;
        let st = self.inner.ctl.state();
        let Ok(mut pause_code) = self.inner.pause_code.try_lock() else {
            if !st.on_hold() {
                bail!("the pause code is not finished yet; wait, or stop the job");
            }
            return self.end_hold_only("The hold is over and the code at pause or resume goes on. Resume again when it is done.").await;
        };
        if matches!(st.job.pause_reason, Some(crate::state::PauseReason::ToolChange { .. })) {
            if st.on_hold() {
                return self.end_hold_only(HOLD_ENDED_AT_TOOL_CHANGE).await;
            }
            // The spindle is off and the tool is away: only the helper goes back.
            if toolchange::puts_modes_back(self.tc_config().strategy) {
                drop(pause_code);
                return self.tc_continue(false).await;
            }
        }
        let work = match self.waiting_work() {
            Ok(w) => w,
            Err(e) if !st.on_hold() => return Err(e),
            Err(_) => return self.end_hold_only("The hold is over and the probe goes on. Resume again when it is done.").await,
        };
        if self.owed() && st.on_hold() {
            return self.end_hold_only(OWED_AFTER_HOLD).await;
        }
        let mut sent = Vec::new();
        let user_pause = st.job.state == JobState::Paused && matches!(st.job.pause_reason, Some(crate::state::PauseReason::User));
        let cut_short = pause_code.resume.sent > 0;
        if user_pause && (cut_short || !code.trim().is_empty() && (pause_code.ran || !st.on_hold())) {
            let st = if st.on_hold() {
                self.inner.ctl.release(self.since).await?;
                self.inner.ctl.wait_for(T30, |s| s.is_idle()).await.context("waiting for the hold to end")?
            } else {
                st
            };
            if !st.is_idle() {
                bail!("the resume code needs a stopped machine (now {}); wait for the pause to finish", st.status.state);
            }
            self.put_tool_back().await?;
            sent = self.run_once(&mut pause_code.resume, &code).await?;
            // G4 P0 is answered only when every move before it is done.
            self.send_for("G4 P0", Duration::from_secs(120)).await?;
        }
        // Last, so that the resume code cannot change them again.
        self.put_job_back().await?;
        self.inner.ctl.resume_since(self.since).await?;
        *pause_code = PauseCode::default();
        drop(work);
        Ok(json!({ "resumed": true, "automation": !sent.is_empty(), "sent": sent }))
    }

    /// The `job_run` operation. Out of `dispatch` to keep its stack frame small (H56).
    async fn job_run(&self, a: Value, origin: Origin) -> Result<Value> {
        let ctl = &self.inner.ctl;
        let x: RunArgs = args(a)?;
        if origin == Origin::Agent && x.force {
            bail!("agents cannot force a run past the pre-run check");
        }
        let st = self.require_connected()?;
        let _program = self.inner.program.lock().await;
        if self.program != self.file_revision() {
            bail!("the program changed after this run was asked for; check it and run again");
        }
        *self.inner.pause_code.lock().await = PauseCode::default();
        let f = self.loaded_file().ok_or_else(|| anyhow!("no file loaded"))?;
        let p = self.preflight()?;
        if !p.ok && !x.force {
            return Err(anyhow!("pre-run check blocked the run: {}", serde_json::to_string(&p.blocking)?));
        }
        let cfg = self.config();
        let start = x.start_line.unwrap_or(1).max(1);
        if start > f.lines.len() {
            bail!("start_line {start} is past the end ({} lines)", f.lines.len());
        }
        let mut preamble = vec![];
        if start > 1 {
            let (m, pos) = xsender_gcode::state_before_line(&f.lines, start);
            preamble.extend(m.to_gcode());
            let top = f.info.bounds.map(|b| b.max[2]).unwrap_or(5.0).max(cfg.safe_height);
            preamble.push("G21".into());
            preamble.push(format!("G90 G0 Z{}", fmt_num(top)));
            preamble.push(format!("G0 X{} Y{}", fmt_num(pos[0]), fmt_num(pos[1])));
            match m.spindle {
                xsender_gcode::SpindleDir::Cw => preamble.push(format!("M3 S{}", fmt_num(m.speed))),
                xsender_gcode::SpindleDir::Ccw => preamble.push(format!("M4 S{}", fmt_num(m.speed))),
                _ => {}
            }
            if m.flood { preamble.push("M8".into()); }
            if m.mist { preamble.push("M7".into()); }
            if m.spindle != xsender_gcode::SpindleDir::Off && cfg.spindle_delay_s > 0.0 {
                preamble.push(format!("G4 P{}", fmt_num(cfg.spindle_delay_s)));
            }
            let feed = if m.feed > 0.0 { m.feed } else { 200.0 };
            preamble.push(format!("G1 Z{} F{}", fmt_num(pos[2]), fmt_num(feed)));
            preamble.extend(m.to_gcode().into_iter().filter(|l| l.starts_with('G') && (l == "G91" || l == "G90")));
        }
        if st.status.state != "Idle" {
            bail!("machine must be Idle (now {})", st.status.state);
        }
        // Before anything goes out.
        safety::check_program_text(&f.lines, start)?;
        self.metric_modes().await?;
        for l in cfg.automations.on_start.lines() {
            let l = xsender_gcode::clean_line(l);
            if !l.is_empty() {
                self.send(&l).await?;
            }
        }
        let laser = ctl.state().setting_f64(32).unwrap_or(0.0) == 1.0;
        let spindle_dwell = (cfg.spindle_dwell && !laser && cfg.spindle_delay_s > 0.0).then_some(cfg.spindle_delay_s);
        ctl.run_since(RunOptions { start_line: start, preamble, check_mode: false, tool_change: cfg.toolchange.controller_mode(), spindle_dwell }, self.since).await?;
        // A new job owes nothing to an old one.
        *self.inner.owed.lock().unwrap() = None;
        Ok(json!({ "running": true, "file": f.name, "start_line": start, "warnings": p.warnings }))
    }

    /// The `job_pause` operation. Out of `dispatch` for the same reason.
    async fn job_pause(&self) -> Result<Value> {
        let ctl = &self.inner.ctl;
        let code = self.config().automations.on_pause;
        if code.trim().is_empty() || ctl.state().job.state != JobState::Running {
            ctl.pause().await?;
            return Ok(json!({ "paused": true, "automation": false }));
        }
        // Like gSender: stop feeding, let the buffered lines finish,
        // then run the person's pause code (e.g. lift Z, spindle off).
        let mut pause_code = self.inner.pause_code.lock().await;
        *pause_code = PauseCode::default();
        ctl.pause_soft().await?;
        // A stop brings the machine to rest too: the code must not move it then.
        let st = ctl
            .wait_for(Duration::from_secs(120), |s| s.job.state != JobState::Paused || s.on_hold() || (s.is_idle() && s.job.acked >= s.job.sent))
            .await
            .context("waiting for the machine to stop before the pause code")?;
        if st.job.state != JobState::Paused {
            bail!("the job is not paused any more; the pause code was not sent");
        }
        if st.on_hold() {
            bail!("the machine is on hold, so the pause code was not sent; Resume ends the hold");
        }
        pause_code.ran = true;
        let sent = self.send_automation(&code).await?;
        Ok(json!({ "paused": true, "automation": true, "sent": sent }))
    }

    /// The `unlock` operation. Out of `dispatch` for the same reason.
    async fn unlock(&self) -> Result<Value> {
        let ctl = &self.inner.ctl;
        let st = self.require_connected()?;
        // Hard limit, soft limit and homing-fail alarms want a reset first
        // ("Reset to continue"); the controller ignores $X until then.
        let mut reset = false;
        if st.status.state == "Alarm" && st.alarm.as_ref().is_some_and(|a| matches!(a.code, 1 | 2 | 10)) {
            ctl.realtime(rt::RESET)?;
            let seq = ctl.state().status.seq;
            let _ = ctl.wait_for(Duration::from_secs(5), |s| s.status.seq > seq + 1).await;
            reset = true;
        }
        // Its own reset ended all work so far; the unlock comes after it.
        let r = self.work_after(&ctl.state()).send("$X").await?;
        self.unlocked().await;
        Ok(json!({ "reply": r.lines, "reset_first": reset }))
    }

    /// Ends a hold, resumes nothing, and tells the person why.
    async fn end_hold_only(&self, why: &str) -> Result<Value> {
        self.inner.ctl.release(self.since).await?;
        self.inner.ctl.emit(Event::Message { text: why.into() });
        Ok(json!({ "resumed": false, "hold_ended": true, "note": why }))
    }

    /// The `goto` operation. Its own function, not a nested `dispatch` call:
    /// `goto_zero`, `goto_corner` and `park` call it directly. In debug builds
    /// one `dispatch` step takes about 600 KB of stack, so a nested one
    /// overflowed the 2 MB test and worker threads.
    async fn goto(&self, a: Value, origin: Origin) -> Result<Value> {
        let mut x: GotoArgs = args(a)?;
        let st = self.require_connected()?;
        if x.relative {
            if x.machine {
                bail!("relative and machine cannot be combined");
            }
            x.x = x.x.map(|v| st.status.wpos[0] + v);
            x.y = x.y.map(|v| st.status.wpos[1] + v);
            x.z = x.z.map(|v| st.status.wpos[2] + v);
        }
        if origin == Origin::Agent {
            self.require_spindle_off(&st, "move")?;
        }
        if x.x.is_none() && x.y.is_none() && x.z.is_none() {
            bail!("give at least one of x, y, z");
        }
        // Check the target against travel.
        if let Some(l) = self.limits(&st) {
            let base = if x.machine { [0.0; 3] } else { st.status.wco };
            for (i, v) in [x.x, x.y, x.z].iter().enumerate() {
                if let Some(v) = v {
                    let m = v + base[i];
                    if m < l.min[i] - 1e-3 || m > l.max[i] + 1e-3 {
                        bail!("target {} = {} is outside machine travel ({}..{} machine)", ['X', 'Y', 'Z'][i], v, l.min[i], l.max[i]);
                    }
                }
            }
        }
        self.metric_modes().await?;
        let pre = if x.machine { "G53 " } else { "G90 " };
        let mv = match x.feed { Some(f) => format!("G1 F{}", fmt_num(self.cap_feed(&st, f, [x.x.is_some(), x.y.is_some(), x.z.is_some(), false]))), None => "G0".into() };
        if x.x.is_some() || x.y.is_some() {
            self.lift_to_safe().await?;
            let mut l = format!("{pre}{mv}");
            if let Some(v) = x.x { l.push_str(&format!(" X{}", fmt_num(v))); }
            if let Some(v) = x.y { l.push_str(&format!(" Y{}", fmt_num(v))); }
            self.send(&l).await?;
        }
        if let Some(z) = x.z {
            self.send(&format!("{pre}{mv} Z{}", fmt_num(z))).await?;
        }
        self.sync().await?;
        let st = self.inner.ctl.state();
        Ok(json!({ "wpos": st.status.wpos, "mpos": st.status.mpos }))
    }

    /// The `jog` answer. Kept out of `dispatch`: in debug builds every
    /// temporary there takes stack space, and the tests' threads overflowed.
    #[inline(never)]
    fn jog_reply(&self, clamped: bool, d: [f64; 3], da: f64, feed: f64) -> Value {
        let st = self.inner.ctl.state();
        // The rotary angle too: with the rotary on the Y port it reads from Y.
        let a_now = if self.rotary_y_active() { Some(st.status.wpos[1]) } else { st.status.a };
        json!({ "moved": true, "clamped_to_limits": clamped, "delta": d, "delta_a": da, "wpos": st.status.wpos, "mpos": st.status.mpos, "a": a_now, "feed": feed })
    }

    /// Caps a feed at the slowest max rate ($110-$113) of the axes that move
    /// (`moving`: X, Y, Z, A). An axis that stays still does not slow the
    /// move: an X jog on a router with a slow Z still gets the X speed. With
    /// the rotary on the Y port, A moves are Y moves ($111). A board that does
    /// not report an A rate gets the slowest linear rate for A, to be safe.
    fn cap_feed(&self, st: &MachineState, f: f64, moving: [bool; 4]) -> f64 {
        let rate = |k: u32| st.setting_f64(k).filter(|v| *v > 0.0);
        let slowest_linear = [110, 111, 112].into_iter().filter_map(rate).fold(f64::MAX, f64::min);
        let a_rate = rate(if self.rotary_y_active() { 111 } else { 113 }).unwrap_or(slowest_linear);
        let max = [rate(110), rate(111), rate(112), Some(a_rate)]
            .into_iter()
            .zip(moving)
            .filter(|(_, m)| *m)
            .filter_map(|(r, _)| r)
            .fold(f64::MAX, f64::min);
        if max < f64::MAX { f.min(max).max(1.0) } else { f.max(1.0) }
    }

    fn mark_zeroed(&self, line: &str) {
        let b = xsender_gcode::parse_line(line);
        let mut z = self.inner.zeros.lock().unwrap();
        for (i, l) in ['X', 'Y', 'Z'].iter().enumerate() {
            if b.get(*l).is_some() {
                z.zeroed_since_home[i] = true;
            }
        }
    }

    /// Names a macro can use in `[ ]`.
    fn macro_vars(&self, st: &MachineState) -> std::collections::BTreeMap<String, crate::macros::Val> {
        use crate::macros::Val;
        let mut v = std::collections::BTreeMap::new();
        let n = |v: &mut std::collections::BTreeMap<String, Val>, k: &str, x: f64| {
            v.insert(k.to_string(), Val::Num(x));
        };
        for (i, ax) in ["x", "y", "z"].iter().enumerate() {
            n(&mut v, &format!("pos{ax}"), st.status.wpos[i]);
            n(&mut v, &format!("mpos{ax}"), st.status.mpos[i]);
        }
        if let Some(a) = st.status.a {
            n(&mut v, "posa", a);
        }
        n(&mut v, "tool", st.status.tool.unwrap_or(0) as f64);
        n(&mut v, "feedrate", st.status.feed);
        n(&mut v, "spindle", st.status.spindle_rpm);
        if let Some(b) = self.loaded_file().and_then(|f| f.info.bounds) {
            for (i, ax) in ["x", "y", "z"].iter().enumerate() {
                n(&mut v, &format!("{ax}min"), b.min[i]);
                n(&mut v, &format!("{ax}max"), b.max[i]);
            }
        }
        let modal = st.modal.clone().unwrap_or_default();
        let pick = |opts: &[&str]| modal.split_whitespace().find(|w| opts.contains(w)).unwrap_or("").to_string();
        for (k, opts) in [
            ("modal.units", &["G20", "G21"][..]),
            ("modal.distance", &["G90", "G91"][..]),
            ("modal.wcs", &["G54", "G55", "G56", "G57", "G58", "G59", "G59.1", "G59.2", "G59.3"][..]),
            ("modal.plane", &["G17", "G18", "G19"][..]),
            ("modal.spindle", &["M3", "M4", "M5"][..]),
            ("modal.coolant", &["M7", "M8", "M9"][..]),
        ] {
            v.insert(k.to_string(), Val::Text(pick(opts)));
        }
        v
    }

    /// The shift the board adds on top of G54..G59 on each axis: its G92
    /// offset plus its tool length offset, read from the answer to a new
    /// `$#`, never from an older copy. Another program (the TTC450's own
    /// controller) can have changed them.
    pub(crate) async fn board_shift(&self) -> Result<[f64; 3]> {
        let r = self.send("$#").await?;
        let (mut g92, mut tlo) = (None, None);
        for l in &r.lines {
            if let protocol::Incoming::Bracket { key, value } = protocol::parse_line(l) {
                match key.as_str() {
                    "G92" => g92 = protocol::parse_coords(&value),
                    "TLO" => tlo = protocol::parse_tlo(&value),
                    _ => {}
                }
            }
        }
        let g92 = g92.context("the board did not report its G92 offset ($#)")?;
        // Grbl 0.9 and some boards send no TLO line: then there is no tool length offset.
        let tlo = tlo.unwrap_or([0.0; 3]);
        Ok([0, 1, 2].map(|i| g92[i] + tlo[i]))
    }

    /// Sets coordinate system `wcs` (1 = G54) on `axis` so machine position
    /// `machine` reads `work`, with the board's `shift` (from `board_shift`)
    /// taken off. Returns the offset written.
    pub(crate) async fn set_work_axis(&self, wcs: u32, axis: usize, machine: f64, work: f64, shift: [f64; 3]) -> Result<f64> {
        let origin = generators::wcs_offset(machine, work, shift[axis]);
        let l = ['X', 'Y', 'Z'][axis];
        self.send(&format!("G10 L2 P{wcs} {l}{}", fmt_num(origin))).await?;
        self.inner.zeros.lock().unwrap().zeroed_since_home[axis] = true;
        Ok(origin)
    }

    async fn run_probe(&self, kind: ProbeKind, corner: Corner, pc: &config::ProbeConfig) -> Result<Value> {
        let steps = generators::probe_steps(kind, corner, pc);
        let wcs = self
            .inner
            .ctl
            .state()
            .modal
            .and_then(|m| m.split_whitespace().find(|w| is_wcs(w) && w.len() == 3).map(|w| w[1..].parse::<u32>().unwrap_or(54)))
            .unwrap_or(54)
            - 53;
        // Read before the bit moves: the board can be busy later.
        let shift = self.board_shift().await?;
        let mut last = [0.0f64; 3];
        let mut result = serde_json::Map::new();
        let res: Result<()> = async {
            for s in &steps {
                match s {
                    ProbeStep::Send(l) => {
                        self.send(l).await?;
                    }
                    ProbeStep::Sync => self.sync().await?,
                    ProbeStep::Touch { line, axis, slow } => {
                        let r = self.send_for(line, Duration::from_secs(120)).await?;
                        let prb = r
                            .lines
                            .iter()
                            .find_map(|l| l.strip_prefix("[PRB:").and_then(|v| protocol::parse_probe(v.trim_end_matches(']'))));
                        let (p, ok) = match prb {
                            Some(x) => x,
                            None => {
                                self.inner.ctl.wait_for(Duration::from_secs(5), |s| s.probe.is_some()).await?;
                                let pr = self.inner.ctl.state().probe.unwrap();
                                (pr.mpos, pr.ok)
                            }
                        };
                        if !ok || self.inner.ctl.state().status.state == "Alarm" {
                            bail!("probe did not touch the plate on {} (check the plate and clip, move closer)", ['X', 'Y', 'Z'][*axis]);
                        }
                        if *slow {
                            last[*axis] = p[*axis];
                        }
                    }
                    ProbeStep::SetFromTouch { axis, value } => {
                        let l = ['X', 'Y', 'Z'][*axis];
                        let origin = self.set_work_axis(wcs, *axis, last[*axis], *value, shift).await?;
                        result.insert(l.to_ascii_lowercase().to_string(), json!({ "touch_mpos": last[*axis], "work_offset": origin }));
                    }
                }
            }
            Ok(())
        }
        .await;
        self.end_relative_mode().await;
        res?;
        self.sync().await?;
        let _ = self.send("$#").await;
        Ok(json!({ "probed": format!("{kind:?}").to_lowercase(), "wcs": format!("G{}", 53 + wcs), "axes": result, "wpos": self.inner.ctl.state().status.wpos }))
    }

    /// Puts the board back in absolute mode after relative moves. During a hold
    /// it takes no line, so this is then done as soon as the hold is over. After
    /// an alarm it is done at the unlock. A stop or a reset does it by itself.
    async fn end_relative_mode(&self) {
        if self.send("G90").await.is_ok() {
            return;
        }
        self.inner.relative.store(true, Ordering::SeqCst);
        let me = self.clone();
        tokio::spawn(async move {
            let over = |s: &MachineState| me.since.is_some_and(|m| m.interruptions != s.interruptions) || s.job.state == JobState::Running;
            // A hold just sent is not in the reports yet: the first tries can meet it.
            for _ in 0..20 {
                let Ok(st) = me.inner.ctl.wait_for(HOLD_MAX, |s| over(s) || !s.on_hold()).await else { break };
                if over(&st) {
                    return;
                }
                // Putting back the modes of a waiting job sets its distance mode.
                if me.owed() {
                    me.inner.relative.store(false, Ordering::SeqCst);
                    return;
                }
                if me.send("G90").await.is_ok() {
                    me.inner.relative.store(false, Ordering::SeqCst);
                    return;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            if !over(&me.inner.ctl.state()) {
                me.inner.ctl.emit(Event::Message { text: "The machine can still be in relative mode (G91). Send G90 before the next move.".into() });
            }
        });
    }

    /// A person's own line can unlock the board or change its settings too.
    async fn after_command(&self, line: &str) {
        let line = safety::board_text(line);
        // Classic Grbl says `ok` after a failed homing too. A state with a newer
        // report knows how it ended.
        let seq = self.inner.ctl.state().status.seq;
        if line == "$H" && self.inner.ctl.wait_for(T30, |s| s.status.seq > seq).await.is_ok_and(|s| s.status.homed) {
            self.inner.zeros.lock().unwrap().connection_lost_during_job = false;
        }
        if matches!(line.as_str(), "$X" | "$H") {
            self.unlocked().await;
        }
        if safety::changes_reports(&line)
            && let Err(e) = self.send("$$").await
        {
            self.inner.ctl.emit(Event::Message { text: format!("The settings were not read again after `{line}`: {e:#}") });
        }
    }

    /// The board takes G-code again after an alarm, which keeps the modes.
    async fn unlocked(&self) {
        if self.inner.relative.swap(false, Ordering::SeqCst) {
            self.work_after(&self.inner.ctl.state()).end_relative_mode().await;
        }
    }

    /// Streams the loaded file through controller check mode ($C).
    async fn check_mode_run(&self) -> Result<Value> {
        let ctl = &self.inner.ctl;
        let st = self.require_connected()?;
        if st.status.state != "Idle" {
            bail!("machine must be Idle for a check-mode run");
        }
        let cfg = self.config();
        ctl.run_since(RunOptions { start_line: 1, preamble: vec![], check_mode: true, tool_change: cfg.toolchange.controller_mode(), spindle_dwell: None }, self.since).await?;
        let s = ctl
            .wait_for(Duration::from_secs(3600), |s| matches!(s.job.state, JobState::Completed | JobState::Failed | JobState::Stopped))
            .await?;
        // Leaving check mode soft-resets grbl; wait until it is back.
        let _ = ctl.wait_for(Duration::from_secs(10), |s| s.is_idle()).await;
        let errors = s.job.errors.clone();
        let _program = self.inner.program.lock().await;
        let _ = ctl.load(JobSpec {
            name: s.job.name.clone().unwrap_or_default(),
            lines: self.loaded_file().map(|f| self.stream_lines(&f.lines)).unwrap_or_default(),
            estimated_seconds: s.job.estimated_seconds,
        }).await;
        Ok(json!({ "state": s.job.state, "errors": errors, "message": s.job.message, "alarm": s.alarm, "lines_checked": s.job.acked }))
    }
}

fn merge(a: &mut Value, b: &Value) {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                merge(a.entry(k.clone()).or_insert(Value::Null), v);
            }
        }
        (a, b) => *a = b.clone(),
    }
}

/// The answer of `calibrate_steps`: the steps per mm of `axis` (0, 1 or 2
/// for X, Y or Z, as parsed in its arm) now and worked out, and whether it
/// was written. The axis letter is in the answer so a caller that has moved
/// on to another axis can tell the answer apart; older callers ignore it.
fn steps_answer(axis: usize, current: f64, new: f64, applied: bool) -> Value {
    let letter = ["X", "Y", "Z"][axis];
    json!({ "axis": letter, "current": current, "new": (new * 1000.0).round() / 1000.0, "applied": applied })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The answer names its axis, so a window that has moved on to another
    /// axis can tell it apart (and Undo writes the right setting).
    #[test]
    fn steps_answer_names_its_axis() {
        assert_eq!(steps_answer(1, 800.0, 808.123_4, true), json!({ "axis": "Y", "current": 800.0, "new": 808.123, "applied": true }));
        assert_eq!(steps_answer(0, 250.0, 251.256, false)["axis"], json!("X"));
        assert_eq!(steps_answer(2, 400.0, 400.0, false)["axis"], json!("Z"));
    }

    #[test]
    fn a_job_is_lost_only_when_it_failed_with_the_link_gone() {
        let lost = |job, link| {
            let mut st = MachineState::default();
            st.job.state = job;
            st.connection.state = link;
            lost_in_a_job(&st)
        };
        assert!(lost(JobState::Failed, ConnState::Disconnected));
        assert!(!lost(JobState::Stopped, ConnState::Disconnected), "a disconnect saw it stop");
        assert!(!lost(JobState::Failed, ConnState::Connected), "an alarm ended it, and the link is there");
    }
}
