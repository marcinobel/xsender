//! Plain-language help for Grbl / grblHAL alarm, error and setting codes.
//! Written for xsender from the public Grbl 1.1 / grblHAL protocol documentation.

use schemars::JsonSchema;
use serde::Serialize;

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct CodeHelp {
    pub code: u32,
    pub title: &'static str,
    pub help: &'static str,
}

const ALARMS: &[(u32, &str, &str)] = &[
    (1, "Hard limit triggered", "A limit switch was hit while moving. Position is lost: re-home before continuing. Check the job fits the machine and the work zero is right."),
    (2, "Soft limit", "A move would go outside the machine travel set in $130-$132. Nothing moved. Check the work zero and the file size, then unlock."),
    (3, "Reset while in motion", "The controller was reset during a move, so position may be lost. Re-home to be safe."),
    (4, "Probe fail: already triggered", "The probe was already touching before probing started. Check the probe wiring and clip, then retry."),
    (5, "Probe fail: no contact", "The probe did not touch within the search distance. Move closer to the plate or increase the probe distance."),
    (6, "Homing fail: reset", "Homing was interrupted by a reset."),
    (7, "Homing fail: door", "The safety door opened during homing."),
    (8, "Homing fail: pull-off", "Homing could not clear the switch on pull-off. Increase pull-off distance ($27) or check the switch."),
    (9, "Homing fail: switch not found", "Homing did not find the limit switch within the search distance. Check switch wiring, $23 direction, and max travel ($130-$132)."),
    (10, "Homing fail: second switch", "Dual-axis homing: the second switch was not found (grblHAL)."),
    (11, "Homing required", "Homing is required before motion (grblHAL). Run Home."),
    (12, "Limit switch engaged at startup", "A limit switch is active at power-on (grblHAL). Move off the switch, then unlock."),
    (13, "Probe protection triggered", "The probe was triggered during a normal move (grblHAL). Something touched the probe."),
    (14, "Spindle at speed timeout", "The spindle did not reach the set speed in time (grblHAL)."),
    (15, "Homing fail: auto-squaring", "Auto-squaring could not complete (grblHAL)."),
    (16, "Power on self-test failed", "A self-test failed at startup (grblHAL)."),
    (17, "Motor fault", "A stepper driver reported a fault (grblHAL)."),
    (18, "Homing fail", "Homing failed (grblHAL)."),
    (19, "ModBus exception", "A ModBus device (often a VFD spindle) did not answer (grblHAL)."),
    (20, "Expander exception", "An I/O expander failed (grblHAL)."),
];

const ERRORS: &[(u32, &str, &str)] = &[
    (1, "Expected command letter", "A G-code word has no letter. The line is malformed."),
    (2, "Bad number format", "A number is missing or malformed."),
    (3, "Invalid $ statement", "The $ system command is not recognised."),
    (4, "Negative value", "A value that must be positive is negative."),
    (5, "Homing disabled", "Homing is not enabled ($22=0). Enable it in firmware settings to use Home."),
    (6, "Step pulse too short", "Step pulse time must be at least 3 microseconds ($0)."),
    (7, "Settings read fail", "Settings memory could not be read; defaults were restored."),
    (8, "Not idle", "This $ command works only when the machine is idle."),
    (9, "Locked by alarm or jog", "Commands are locked while in alarm. Home or unlock ($X) first."),
    (10, "Soft limits need homing", "Soft limits cannot be enabled without homing."),
    (11, "Line too long", "The line is longer than the controller accepts."),
    (12, "Step rate too high", "A setting would exceed the maximum step rate."),
    (13, "Safety door open", "The safety door is open."),
    (14, "Build info / startup line too long", "The text exceeds the limit."),
    (15, "Jog travel exceeded", "The jog target is outside machine travel."),
    (16, "Invalid jog command", "A jog command must use $J= with G0-free words and a feed rate."),
    (17, "Laser mode needs PWM", "Laser mode requires PWM output."),
    (18, "Reset asserted", "The controller is in reset (grblHAL)."),
    (19, "Non-positive value", "The value must be above zero (grblHAL)."),
    (20, "Unsupported command", "The G-code command is not supported or not valid in this context."),
    (21, "Modal group violation", "Two commands from the same group are on one line."),
    (22, "Undefined feed rate", "A feed move has no feed rate (F) set."),
    (23, "Integer required", "The command needs a whole number."),
    (24, "Several axis commands", "Two commands that both use axis words are on one line."),
    (25, "Repeated word", "The same word appears twice on one line."),
    (26, "No axis words", "The command needs X, Y or Z words."),
    (27, "Invalid line number", "The N line number is out of range."),
    (28, "Missing value", "A required value is missing."),
    (29, "G59.x not supported", "This work coordinate system is not supported."),
    (30, "G53 needs G0 or G1", "Machine-coordinate moves must be G0 or G1."),
    (31, "Unused axis words", "Axis words are present but nothing uses them."),
    (32, "Arc needs in-plane axis", "An arc needs at least one axis in the selected plane."),
    (33, "Invalid motion target", "The move target is invalid (e.g. arc radius error)."),
    (34, "Arc radius error", "The arc radius does not fit the end points."),
    (35, "Arc needs offset", "An arc needs I, J, K or R words in the selected plane."),
    (36, "Unused words", "The line has words that are not used."),
    (37, "Tool length offset axis", "G43.1 tool length offset must be on the configured axis."),
    (38, "Tool number too high", "The tool number is above the maximum."),
    (39, "Value out of range", "A parameter value is out of range (grblHAL)."),
    (40, "Not allowed in check mode", "This command is not allowed in check mode (grblHAL)."),
    (41, "Probe not allowed", "Probing is not allowed in the current state (grblHAL)."),
    (42, "Not allowed while homing", "This action is not allowed during homing (grblHAL)."),
    (43, "Tool change pending", "A tool change is waiting (grblHAL)."),
    (44, "Spindle not at speed", "Spindle has not reached speed (grblHAL)."),
    (45, "G43.1 axis not allowed", "Tool length offset axis is invalid (grblHAL)."),
    (46, "Setting disabled", "The setting is not available (grblHAL)."),
    (47, "Bad state", "The command is not valid now (grblHAL)."),
    (60, "SD card mount failed", "The SD card could not be mounted (grblHAL)."),
    (61, "SD card read failed", "The file could not be read (grblHAL)."),
    (62, "SD card directory not found", "Directory not found (grblHAL)."),
    (63, "SD card directory listing failed", "Listing failed (grblHAL)."),
    (64, "SD card file empty", "The file is empty (grblHAL)."),
    (70, "Bluetooth init failed", "Bluetooth failed (grblHAL)."),
];

/// Common Grbl/grblHAL settings: (number, name, unit, help).
const SETTINGS: &[(u32, &str, &str, &str)] = &[
    (0, "Step pulse time", "µs", "Length of each step pulse."),
    (1, "Step idle delay", "ms", "How long motors stay powered after motion. 255 keeps them on."),
    (2, "Step pulse invert", "mask", "Inverts step signals per axis."),
    (3, "Direction invert", "mask", "Reverses motor direction per axis."),
    (4, "Step enable invert", "bool/mask", "Inverts the stepper enable pin."),
    (5, "Limit pins invert", "bool/mask", "Inverts limit switch inputs."),
    (6, "Probe pin invert", "bool", "Inverts the probe input."),
    (10, "Status report options", "mask", "What the status report includes."),
    (11, "Junction deviation", "mm", "Cornering speed tuning."),
    (12, "Arc tolerance", "mm", "How finely arcs are split."),
    (13, "Report in inches", "bool", "Report positions in inches. xsender works in mm only: keep it 0."),
    (20, "Soft limits enable", "bool", "Reject moves outside machine travel. Needs homing."),
    (21, "Hard limits enable", "bool", "Stop immediately when a limit switch triggers."),
    (22, "Homing cycle enable", "bool/mask", "Enables the homing cycle."),
    (23, "Homing direction invert", "mask", "Which axes home toward the negative end."),
    (24, "Homing locate feed rate", "mm/min", "Slow speed for the final switch touch."),
    (25, "Homing search seek rate", "mm/min", "Fast speed when searching for switches."),
    (26, "Homing switch debounce", "ms", "Debounce delay for switches."),
    (27, "Homing pull-off", "mm", "Distance to back off the switches after homing."),
    (28, "G73 retract distance", "mm", "Peck drilling retract (grblHAL)."),
    (30, "Max spindle speed", "RPM", "Spindle speed at full PWM."),
    (31, "Min spindle speed", "RPM", "Spindle speed at minimum PWM."),
    (32, "Laser mode", "bool/mode", "Laser mode: no stops between moves when power changes."),
    (100, "X steps/mm", "steps/mm", "Motor steps per millimetre on X."),
    (101, "Y steps/mm", "steps/mm", "Motor steps per millimetre on Y."),
    (102, "Z steps/mm", "steps/mm", "Motor steps per millimetre on Z."),
    (103, "A steps/deg", "steps/deg", "Motor steps per degree on A."),
    (110, "X max rate", "mm/min", "Fastest X speed."),
    (111, "Y max rate", "mm/min", "Fastest Y speed."),
    (112, "Z max rate", "mm/min", "Fastest Z speed."),
    (113, "A max rate", "deg/min", "Fastest A speed."),
    (120, "X acceleration", "mm/s²", "X acceleration."),
    (121, "Y acceleration", "mm/s²", "Y acceleration."),
    (122, "Z acceleration", "mm/s²", "Z acceleration."),
    (123, "A acceleration", "deg/s²", "A acceleration."),
    (130, "X max travel", "mm", "Length of X travel; used by soft limits and homing search."),
    (131, "Y max travel", "mm", "Length of Y travel."),
    (132, "Z max travel", "mm", "Length of Z travel."),
    (133, "A max travel", "deg", "A travel."),
    (340, "Spindle on delay", "s", "Wait after spindle on (grblHAL)."),
    (341, "Tool change mode", "enum", "0 normal, 1 manual touch off, 2 manual at G59.3, 3 auto at G59.3, 4 ignore M6 (grblHAL)."),
    (342, "Tool change probing distance", "mm", "(grblHAL)"),
    (343, "Tool change locate feed rate", "mm/min", "(grblHAL)"),
    (344, "Tool change search seek rate", "mm/min", "(grblHAL)"),
];

pub fn alarm(code: u32) -> CodeHelp {
    ALARMS
        .iter()
        .find(|a| a.0 == code)
        .map(|a| CodeHelp { code, title: a.1, help: a.2 })
        .unwrap_or(CodeHelp { code, title: "Unknown alarm", help: "See your controller documentation." })
}

/// Alarms after which the machine position may be wrong until a full
/// homing (owner decision 2026-12-16, hazard H70): the limits (1, 2), a
/// reset in motion (3), failed homing (6–10) and homing required (11).
pub fn loses_position(code: u32) -> bool {
    matches!(code, 1..=3 | 6..=11)
}

pub fn error(code: u32) -> CodeHelp {
    ERRORS
        .iter()
        .find(|a| a.0 == code)
        .map(|a| CodeHelp { code, title: a.1, help: a.2 })
        .unwrap_or(CodeHelp { code, title: "Unknown error", help: "See your controller documentation." })
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct SettingHelp {
    pub name: &'static str,
    pub unit: &'static str,
    pub help: &'static str,
}

pub fn setting(n: u32) -> Option<SettingHelp> {
    SETTINGS.iter().find(|s| s.0 == n).map(|s| SettingHelp { name: s.1, unit: s.2, help: s.3 })
}

pub fn all_alarms() -> Vec<CodeHelp> {
    ALARMS.iter().map(|a| CodeHelp { code: a.0, title: a.1, help: a.2 }).collect()
}

pub fn all_errors() -> Vec<CodeHelp> {
    ERRORS.iter().map(|a| CodeHelp { code: a.0, title: a.1, help: a.2 }).collect()
}

/// Settings group for boards that do not report groups (classic grbl);
/// the names follow grblHAL's own groups.
pub fn setting_group(k: u32) -> &'static str {
    match k {
        0 | 1 | 4 | 37 => "Stepper",
        2 | 3 => "Stepper",
        5 | 6 | 14 | 17 | 18 | 19 => "Control signals",
        10..=13 | 15 | 16 | 28 | 39..=41 => "General",
        20 | 21 => "Limits",
        22..=27 | 43..=47 => "Homing",
        30..=36 | 340..=399 => "Spindle",
        38 | 116 => "General",
        42 => "Parking/Safety door",
        100..=169 => match k % 10 {
            0 => "X-axis",
            1 => "Y-axis",
            2 => "Z-axis",
            3 => "A-axis",
            4 => "B-axis",
            _ => "C-axis",
        },
        70..=79 | 300..=309 | 535 => "Networking",
        _ => "Other",
    }
}

/// Input type for boards that do not report types (classic grbl).
pub fn setting_kind(k: u32) -> crate::fwinfo::SettingKind {
    use crate::fwinfo::SettingKind::*;
    match k {
        4 | 5 | 6 | 13 | 20 | 21 | 22 | 32 => Bool,
        2 | 3 | 23 => AxisMask,
        10 => Bitfield,
        0 | 1 | 26 => Integer,
        _ => Decimal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_alarms_that_lose_the_position() {
        let losing: Vec<u32> = (0..=20).filter(|c| loses_position(*c)).collect();
        assert_eq!(losing, vec![1, 2, 3, 6, 7, 8, 9, 10, 11]);
    }
}
