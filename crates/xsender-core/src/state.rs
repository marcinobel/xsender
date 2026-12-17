//! Snapshot of everything xsender knows about the machine. Serialized as-is for
//! the CLI (`xsender status`), the MCP `status` tool and the UI.

use crate::protocol::{Firmware, V3};
use crate::transport::Target;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum ConnState {
    #[default]
    Disconnected,
    Connecting,
    Connected,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct Connection {
    pub state: ConnState,
    pub target: Option<Target>,
    pub firmware: Option<Firmware>,
    pub version: Option<String>,
    /// Controller receive buffer size in bytes (from `[OPT:]`).
    pub rx_buffer: Option<usize>,
    pub planner_blocks: Option<u32>,
    pub options: Option<String>,
    /// Axis letters reported by grblHAL `[AXS:]`.
    pub axes: Option<String>,
    pub last_error: Option<String>,
    /// True when the controller never identified itself and the firmware type
    /// is the configured fallback.
    #[serde(default)]
    pub firmware_assumed: bool,
    /// The machine the board names in `$I` (TwoTrees: `[MSG:mechine:LKS_TTC-450Ultra]`).
    #[serde(default)]
    pub machine: Option<String>,
    /// The board maker's own firmware version (TwoTrees: `[FW_Version:1.0.41,20250722]`).
    #[serde(default)]
    pub vendor_firmware: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Overrides {
    pub feed: u32,
    pub rapid: u32,
    pub spindle: u32,
}

impl Default for Overrides {
    fn default() -> Self {
        Overrides { feed: 100, rapid: 100, spindle: 100 }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct Accessories {
    pub spindle_cw: bool,
    pub spindle_ccw: bool,
    pub flood: bool,
    pub mist: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct Status {
    /// Idle, Run, Hold, Jog, Alarm, Door, Check, Home, Sleep, Tool
    pub state: String,
    pub substate: Option<i32>,
    pub mpos: V3,
    pub wpos: V3,
    pub wco: V3,
    pub a: Option<f64>,
    pub feed: f64,
    pub spindle_rpm: f64,
    pub overrides: Overrides,
    /// (planner blocks free, rx bytes free)
    pub buffer: Option<(u32, u32)>,
    pub pins: String,
    pub accessories: Accessories,
    pub homed: bool,
    pub tool: Option<u32>,
    /// Counts status reports received (lets callers wait for a fresh one).
    pub seq: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct AlarmInfo {
    pub code: u32,
    pub title: String,
    pub help: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ProbeResult {
    /// Machine coordinates of the touch.
    pub mpos: V3,
    pub ok: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    #[default]
    None,
    Loaded,
    Running,
    Paused,
    Stopping,
    Completed,
    Stopped,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PauseReason {
    User,
    ToolChange { tool: u32, line: usize },
    Error { code: u32, line: usize, text: String },
    ProgramPause { line: usize },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct JobStatus {
    pub state: JobState,
    pub name: Option<String>,
    pub total_lines: usize,
    /// Lines sent to the controller.
    pub sent: usize,
    /// Lines the controller has accepted (`ok`).
    pub acked: usize,
    /// 1-based file line of the last accepted command.
    pub current_line: usize,
    pub start_line: usize,
    pub check_mode: bool,
    pub elapsed_seconds: f64,
    pub estimated_seconds: f64,
    pub remaining_seconds: Option<f64>,
    pub pause_reason: Option<PauseReason>,
    pub errors: Vec<String>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct MachineState {
    pub connection: Connection,
    pub status: Status,
    pub alarm: Option<AlarmInfo>,
    /// Last `$G` parser state, e.g. `G0 G54 G17 G21 G90 G94 M5 M9 T0 F0 S0`.
    pub modal: Option<String>,
    /// Coordinate system offsets from `$#`: G54..G59.3, G28, G30, G92, TLO.
    pub offsets: BTreeMap<String, V3>,
    pub probe: Option<ProbeResult>,
    /// Firmware `$n=value` settings.
    pub settings: BTreeMap<u32, String>,
    pub job: JobStatus,
    /// `$13` changed: the positions here can still be in the units from before,
    /// until the board has told its position and its offsets again.
    #[serde(default)]
    pub units_changed: bool,
    /// A stop waits for the machine to come to rest; nothing new starts.
    #[serde(default)]
    pub stopping: bool,
    /// How often something ended the work in hand: a stop, a reset, an alarm, a
    /// board restart or a lost link. Work that began at a lower count is over.
    #[serde(default)]
    pub interruptions: u64,
    /// How many full homings (all axes) have ended well since the daemon
    /// started: a `$H` the board answered `ok` without an alarm, or a homing
    /// the board ran by itself that took its homed flag (`H:1`) from off to
    /// on. A single-axis homing (`$HX`) never counts. It only grows, also
    /// over a new link, so a front end can tell that a homing happened
    /// between two looks.
    #[serde(default)]
    pub full_homings: u64,
    /// Alarms after which the position may be wrong until a full homing
    /// (`codes::loses_position`), counted as their `ALARM:` line comes – also
    /// when the board unlocks itself right after and never reports the
    /// Alarm state (the TTC450 after a stop during homing). Only grows, also
    /// over a new link, like `full_homings`.
    #[serde(default)]
    pub position_alarms: PositionAlarms,
}

/// How many alarms that may lose the position came, and the last one's code.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PositionAlarms {
    pub count: u64,
    pub last: Option<u32>,
}

/// G54..G59.3 (not G50/G51 scaling or G53 machine moves).
pub fn is_wcs(w: &str) -> bool {
    matches!(w, "G54" | "G55" | "G56" | "G57" | "G58" | "G59" | "G59.1" | "G59.2" | "G59.3")
}

impl MachineState {
    /// The board's axis letters: grblHAL says so (`[AXS:]`); a classic Grbl
    /// board with a 4th axis shows it as a 4th position in its status
    /// reports. One answer for every part of xsender.
    pub fn axis_letters(&self) -> String {
        match &self.connection.axes {
            Some(a) => a.clone(),
            None if self.status.a.is_some() => "XYZA".into(),
            None => "XYZ".into(),
        }
    }
    /// Active work offset (G54..G59.3) from the last `$G`.
    pub fn active_wcs(&self) -> Option<String> {
        self.modal.as_deref()?.split_whitespace().find(|w| is_wcs(w)).map(String::from)
    }
    pub fn setting_f64(&self, n: u32) -> Option<f64> {
        self.settings.get(&n).and_then(|v| v.trim().parse().ok())
    }
    /// The last report shows a hold: the board reads no lines.
    pub fn on_hold(&self) -> bool {
        matches!(self.status.state.as_str(), "Hold" | "Door")
    }
    pub fn is_idle(&self) -> bool {
        self.status.state == "Idle"
    }
    pub fn job_active(&self) -> bool {
        matches!(self.job.state, JobState::Running | JobState::Paused | JobState::Stopping)
    }
}
