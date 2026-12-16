//! Safety guards that live in the core, so every front end gets them.
//!
//! * [`machine_limits`] – machine travel from firmware settings.
//! * [`jog_limits`] – that travel, when it can be placed: the box jogs and moves keep to.
//! * [`preflight`] – checks a loaded program against the machine before a run.
//! * [`clamp_jog`] – keeps jogs inside travel.
//! * [`classify_line`] – tells whether a manual line can move the machine.
//!
//! See `docs/hazards.md` for the hazard list each guard answers.

use crate::config::MachinePolicy;
use crate::state::{ConnState, MachineState};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use xsender_gcode::{Bounds, FileInfo};

/// Machine travel box in machine coordinates, when the firmware tells us.
///
/// Grbl convention: after homing, machine zero sits at the homing switches minus
/// pull-off; axes homing toward + travel into negative coordinates.
pub fn machine_limits(st: &MachineState) -> Option<Bounds> {
    let mut b = Bounds::zero();
    let dir_mask = st.setting_f64(23).unwrap_or(0.0) as u32;
    for i in 0..3 {
        let travel = st.setting_f64(130 + i as u32)?;
        if travel <= 0.0 {
            return None;
        }
        if dir_mask & (1 << i) != 0 {
            b.min[i] = 0.0;
            b.max[i] = travel;
        } else {
            b.min[i] = -travel;
            b.max[i] = 0.0;
        }
    }
    Some(b)
}

/// The travel box that jogs, go-to and corner moves keep to: the machine
/// travel ([`machine_limits`]), but only once it can be placed. With homing
/// on (`$22` not 0) machine zero is where homing put it, so before homing
/// the box is unknown (`None`) and nothing is clamped. Without homing
/// switches the travel counts as it is.
pub fn jog_limits(st: &MachineState) -> Option<Bounds> {
    let homing = st.setting_f64(22).map(|v| v != 0.0).unwrap_or(false);
    if homing && !st.status.homed {
        return None;
    }
    machine_limits(st)
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct Issue {
    /// Stable id, e.g. `out_of_bounds_x`.
    pub id: String,
    pub message: String,
}

pub fn issue(id: &str, message: impl Into<String>) -> Issue {
    Issue { id: id.into(), message: message.into() }
}

/// The dry-run / pre-run report.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Preflight {
    /// True when nothing blocks the run.
    pub ok: bool,
    /// Problems that stop the run.
    pub blocking: Vec<Issue>,
    /// Things a person should look at.
    pub warnings: Vec<Issue>,
    /// Toolpath extent in work coordinates (mm).
    pub envelope_work: Option<Bounds>,
    /// Toolpath extent in machine coordinates, using the current work offset.
    pub envelope_machine: Option<Bounds>,
    /// Machine travel from firmware ($130-$132, $23).
    pub machine_limits: Option<Bounds>,
    /// Current work offset (WCO) used for the conversion.
    pub work_offset: [f64; 3],
    pub estimated_seconds: f64,
    pub tools: Vec<u32>,
    pub tool_changes: usize,
    pub spindle_used: bool,
}

/// Tracks whether each axis was zeroed after the last homing.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ZeroTracker {
    pub zeroed_since_home: [bool; 3],
    /// The link broke in a job, and the machine was not homed since.
    pub connection_lost_during_job: bool,
}

impl ZeroTracker {
    /// A new link: what was zeroed is not known, a lost link is not forgotten.
    pub fn linked_again(&mut self) {
        self.zeroed_since_home = [false; 3];
    }
    /// All axes are homed.
    pub fn homed(&mut self) {
        *self = ZeroTracker::default();
    }
}

pub fn preflight(info: &FileInfo, st: &MachineState, policy: &MachinePolicy, zeros: &ZeroTracker) -> Preflight {
    let mut blocking = vec![];
    let mut warnings = vec![];
    if st.connection.state != ConnState::Connected {
        blocking.push(issue("not_connected", "Not connected to a machine."));
    }
    if st.status.state == "Alarm" {
        blocking.push(issue("alarm", "Machine is in alarm. Home or unlock first."));
    }
    if st.job_active() {
        blocking.push(issue("job_active", "A job is already running."));
    }
    let homing_enabled = st.setting_f64(22).map(|v| v != 0.0).unwrap_or(false);
    if !st.status.homed {
        if policy.require_homing {
            blocking.push(issue("not_homed", "Machine is not homed and this machine requires homing before a run."));
        } else if homing_enabled {
            warnings.push(issue("not_homed", "Machine is not homed: machine position, and so the limits check, may be wrong."));
        } else {
            warnings.push(issue("homing_disabled", "Homing is off ($22=0): xsender cannot check the job against machine travel."));
        }
    }
    // Without homing switches, zeroing every axis again is all a person can do.
    let found_again = !homing_enabled && zeros.zeroed_since_home == [true; 3];
    if zeros.connection_lost_during_job && !found_again {
        warnings.push(issue("connection_lost", "The connection dropped during the last job. Re-home and check the work zero before running."));
    }
    let wco = st.status.wco;
    let env_work = info.bounds;
    let env_machine = env_work.map(|b| b.offset(wco));
    let limits = if st.status.homed || !homing_enabled { machine_limits(st) } else { None };
    if let (Some(m), Some(l)) = (env_machine, limits) {
        let tol = 1e-3;
        for (i, ax) in ['X', 'Y', 'Z'].iter().enumerate() {
            let lo = m.min[i] < l.min[i] - tol;
            let hi = m.max[i] > l.max[i] + tol;
            if lo || hi {
                let msg = format!(
                    "{ax} goes outside machine travel: job {ax} {:.3}..{:.3} (machine) but travel is {:.3}..{:.3}. Check the {ax} work zero and the file.",
                    m.min[i], m.max[i], l.min[i], l.max[i]
                );
                let id = format!("out_of_bounds_{}", ax.to_ascii_lowercase());
                if policy.block_out_of_bounds {
                    blocking.push(issue(&id, msg));
                } else {
                    warnings.push(issue(&id, msg));
                }
            }
        }
    } else if env_machine.is_some() && st.status.homed {
        warnings.push(issue("limits_unknown", "Machine travel ($130-$132) is unknown, so the job size was not checked."));
    }
    if st.setting_f64(20).map(|v| v == 0.0).unwrap_or(false) {
        warnings.push(issue("soft_limits_off", "Soft limits are off ($20=0): the controller will not stop a move past travel."));
    }
    if st.status.homed {
        for (i, ax) in ['X', 'Y', 'Z'].iter().enumerate() {
            if !zeros.zeroed_since_home[i] && wco[i] == 0.0 {
                warnings.push(issue(
                    &format!("zero_not_set_{}", ax.to_ascii_lowercase()),
                    format!("{ax} work zero equals machine zero and was not set since homing. Set the {ax} zero on your stock."),
                ));
            }
        }
    }
    if let Some(cb) = info.cut_bounds {
        if cb.max[2] < 0.0 && info.bounds.map(|b| b.max[2] < 0.0).unwrap_or(false) {
            warnings.push(issue("no_safe_height", "Every move is below Z0: the program never lifts above the stock."));
        }
        if !info.spindle_used {
            warnings.push(issue("spindle_never_on", "The program cuts but never turns the spindle on (M3/M4)."));
        }
    }
    if !info.machine_moves.is_empty() {
        let lines: Vec<String> = info.machine_moves.iter().take(5).map(|n| format!("{} ({})", n.line, n.text)).collect();
        warnings.push(issue("machine_coordinate_moves", format!("The program has machine-coordinate moves that were not checked: lines {}", lines.join(", "))));
    }
    if !info.unsupported.is_empty() {
        let lines: Vec<String> = info.unsupported.iter().take(5).map(|n| format!("{} ({})", n.line, n.text)).collect();
        warnings.push(issue("unsupported_codes", format!("Codes the controller may reject: lines {}", lines.join(", "))));
    }
    if !info.invalid_lines.is_empty() {
        let lines: Vec<String> = info.invalid_lines.iter().take(5).map(|n| format!("{} ({})", n.line, n.text)).collect();
        warnings.push(issue("invalid_lines", format!("Lines that are not valid G-code: {}", lines.join(", "))));
    }
    if st.status.accessories.spindle_cw || st.status.accessories.spindle_ccw {
        warnings.push(issue("spindle_running", "The spindle is already running."));
    }
    Preflight {
        ok: blocking.is_empty(),
        blocking,
        warnings,
        envelope_work: env_work,
        envelope_machine: env_machine,
        machine_limits: limits,
        work_offset: wco,
        estimated_seconds: info.estimated_seconds,
        tools: info.tools.clone(),
        tool_changes: info.tool_changes.len(),
        spindle_used: info.spindle_used,
    }
}

/// Clamps a relative jog so the target stays inside machine travel.
/// Returns the clamped delta. `None` limits means no clamping.
pub fn clamp_jog(mpos: [f64; 3], delta: [f64; 3], limits: Option<Bounds>) -> [f64; 3] {
    let Some(l) = limits else { return delta };
    let mut d = delta;
    for i in 0..3 {
        let t = mpos[i] + d[i];
        // Small inset so the jog never touches the switch.
        let lo = l.min[i] + 0.5;
        let hi = l.max[i] - 0.5;
        if d[i] > 0.0 && t > hi {
            d[i] = (hi - mpos[i]).max(0.0);
        } else if d[i] < 0.0 && t < lo {
            d[i] = (lo - mpos[i]).min(0.0);
        }
    }
    d
}

/// How risky a manual command line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    /// Reads state or changes nothing physical.
    Safe,
    /// Moves an axis, or starts the spindle, laser or coolant.
    Motion,
    /// Changes firmware settings or memory.
    Settings,
}

/// The first character that must not go out in a line, in words. The board takes
/// `!`, `~`, control characters and every byte above 0x7E out of any line and
/// acts on them at once, and a line break starts a second line that nobody checked.
pub fn hidden_command(line: &str) -> Option<String> {
    let bad = line.trim().chars().find(|c| matches!(c, '!' | '~') || !(' '..='~').contains(c) && *c != '\t')?;
    Some(if matches!(bad, '\n' | '\r') { "a line break".into() } else { format!("the character {bad:?}") })
}

/// Refuses a program with a [`hidden_command`] in a line from `start` (1-based) on.
pub fn check_program_text(lines: &[String], start: usize) -> anyhow::Result<()> {
    for (i, raw) in lines.iter().enumerate().skip(start - 1) {
        if let Some(bad) = hidden_command(&xsender_gcode::clean_line(raw)) {
            anyhow::bail!("the job did not start, because {bad} in line {} would act as a command of its own; remove it", i + 1);
        }
    }
    Ok(())
}

/// The line as the board reads it: capital letters, no spaces, no `/`, no
/// comments. A comment ends at the first `)`, whatever came before it.
pub fn board_text(line: &str) -> String {
    let mut out = String::new();
    let mut comment = None;
    for c in line.trim().chars() {
        match comment {
            Some('(') if c == ')' => comment = None,
            Some(_) => {}
            None if matches!(c, '(' | ';') => comment = Some(c),
            None if c.is_whitespace() || c == '/' => {}
            None => out.push(c.to_ascii_uppercase()),
        }
    }
    out
}

/// `$13`: the board reports in inches.
pub const REPORT_INCHES: u32 = 13;

/// The positions and speeds in the reports of this board are inches (`$13`
/// is on), so they must not be used as mm.
pub fn reports_inches(st: &MachineState) -> bool {
    st.setting_f64(REPORT_INCHES).is_some_and(|v| v != 0.0)
}

/// No sign that the positions of this state are anything but mm.
pub fn positions_in_mm(st: &MachineState) -> bool {
    !reports_inches(st) && !st.units_changed
}

/// Number and value of a setting line such as `$13=0`. Boards read the number
/// as a decimal, so `$013=0` is the same setting.
fn setting_written(text: &str) -> Option<(u32, &str)> {
    let (number, value) = text.strip_prefix('$')?.split_once('=')?;
    number.parse::<f64>().ok().map(|n| (n as u32, value))
}

/// The line can change how the board reports: `$13=` or `$RST=`.
pub fn changes_reports(line: &str) -> bool {
    let text = board_text(line);
    text.starts_with("$RST=") || setting_written(&text).is_some_and(|(number, _)| number == REPORT_INCHES)
}

/// The line has a length or a feed and leaves their units to the mode of the board.
pub fn needs_units(line: &str) -> bool {
    let text = board_text(line);
    let code = if text.starts_with('$') { text.strip_prefix("$J=").unwrap_or("") } else { &text };
    // Only the letter counts: grblHAL also takes a parameter as the value (`X#5221`).
    code.contains(['X', 'Y', 'Z', 'I', 'J', 'K', 'R', 'F']) && !xsender_gcode::parse_line(code).has_code('G', 21.0)
}

/// The line would switch the board to inches: G20, also in a jog or a start
/// line (`$N0=`), or reports in inches (`$13`).
pub fn asks_for_inches(line: &str) -> bool {
    let text = board_text(line);
    if let Some((REPORT_INCHES, value)) = setting_written(&text) {
        return value.parse::<f64>() != Ok(0.0);
    }
    let code = if text.starts_with('$') { text.split_once('=').map_or("", |(_, code)| code) } else { &text };
    xsender_gcode::parse_line(code).has_code('G', 20.0)
}

/// Lines of older work that may still go out after a stop: questions and
/// settings. Anything else could move, unlock or wake the machine.
pub fn is_question_or_setting(line: &str) -> bool {
    let l = board_text(line);
    let Some(rest) = l.strip_prefix('$') else { return false };
    matches!(rest, "" | "$" | "#" | "G" | "I" | "I+") || rest.starts_with(|c: char| c.is_ascii_digit() || c == 'E' || c == 'N') || rest.starts_with("RST=")
}

pub fn classify_line(line: &str) -> Risk {
    let l = board_text(line);
    if l == "~" {
        return Risk::Motion;
    }
    if l.starts_with('$') {
        // `$TPW` probes the tool, `$F=` runs a file from the card (grblHAL).
        if (l.starts_with("$H") && !l.starts_with("$HELP")) || ["$J=", "$TP", "$F="].iter().any(|m| l.starts_with(m)) {
            return Risk::Motion;
        }
        if l.starts_with("$RST") || l.contains('=') && l[1..].chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
            return Risk::Settings;
        }
        if l == "$X" || l.starts_with("$SLP") || l.starts_with("$C") || l == "$$" || l == "$#" || l == "$G" || l == "$I" || l.starts_with("$E") || l == "$" || l.starts_with("$HELP") {
            return Risk::Safe;
        }
        return Risk::Settings;
    }
    let b = xsender_gcode::parse_line(&l);
    let motion_g = [0.0, 1.0, 2.0, 3.0, 28.0, 30.0, 38.2, 38.3, 38.4, 38.5, 53.0];
    let has_axis = ['X', 'Y', 'Z', 'A', 'B', 'C'].iter().any(|a| b.get(*a).is_some());
    let g10 = b.has_code('G', 10.0);
    let moves = !g10 && (has_axis || b.words.iter().any(|w| w.letter == 'G' && motion_g.iter().any(|g| w.is('G', *g))));
    let powers = b.words.iter().any(|w| w.letter == 'M' && [3.0, 4.0, 7.0, 8.0].iter().any(|m| w.is('M', *m)));
    if moves || powers {
        Risk::Motion
    } else {
        Risk::Safe
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine(homed: bool) -> MachineState {
        let mut st = MachineState::default();
        st.connection.state = ConnState::Connected;
        st.status.state = "Idle".into();
        st.status.homed = homed;
        for (k, v) in [(20, "1"), (22, "1"), (23, "0"), (130, "300"), (131, "300"), (132, "100")] {
            st.settings.insert(k, v.into());
        }
        st
    }

    fn info(src: &str) -> FileInfo {
        xsender_gcode::analyze(src, &Default::default()).info
    }

    #[test]
    fn jog_limits_match_the_service_rule() {
        let travel = |st: &MachineState| jog_limits(st).map(|l| (l.min, l.max));
        let full = Some(([-300.0, -300.0, -100.0], [0.0; 3]));
        // Homing on: the travel counts only once homed.
        assert_eq!(travel(&machine(true)), full);
        assert_eq!(travel(&machine(false)), None, "homing on, not homed");
        // Without homing switches ($22=0, or not told) the travel counts as it is.
        let mut st = machine(false);
        st.settings.insert(22, "0".into());
        assert_eq!(travel(&st), full, "$22=0");
        st.settings.remove(&22);
        assert_eq!(travel(&st), full, "$22 not told");
        // grblHAL's $22 is a bit mask: any bit means homing is on.
        st.settings.insert(22, "5".into());
        assert_eq!(travel(&st), None, "$22=5, not homed");
        // Travel not told: nothing to keep to, homed or not.
        let mut st = machine(true);
        st.settings.remove(&131);
        assert_eq!(travel(&st), None, "no $131");
    }

    #[test]
    fn limits_from_settings() {
        let l = machine_limits(&machine(true)).unwrap();
        assert_eq!(l.min, [-300.0, -300.0, -100.0]);
        assert_eq!(l.max, [0.0; 3]);
    }

    /// A machine without homing switches can only be zeroed again by hand.
    #[test]
    fn the_lost_link_warning_ends_without_homing_once_all_axes_are_zeroed() {
        let warned = |homing: &str, zeroed: [bool; 3]| {
            let mut st = machine(false);
            st.settings.insert(22, homing.into());
            let zeros = ZeroTracker { zeroed_since_home: zeroed, connection_lost_during_job: true };
            preflight(&info("G0 X1\n"), &st, &MachinePolicy::default(), &zeros).warnings.iter().any(|w| w.id == "connection_lost")
        };
        assert_eq!([warned("0", [true, true, false]), warned("0", [true; 3]), warned("1", [true; 3])], [true, false, true]);
    }

    #[test]
    fn blocks_out_of_bounds() {
        let mut st = machine(true);
        st.status.wco = [-100.0, -100.0, -50.0];
        let i = info("M3 S1000\nG0 X0 Y0 Z5\nG1 Z-1 F100\nG1 X250\n");
        let p = preflight(&i, &st, &MachinePolicy::default(), &ZeroTracker { zeroed_since_home: [true; 3], ..Default::default() });
        assert!(!p.ok);
        assert!(p.blocking.iter().any(|x| x.id == "out_of_bounds_x"), "{:?}", p.blocking);
        // Fits when the zero is further left.
        st.status.wco = [-280.0, -100.0, -50.0];
        let p = preflight(&i, &st, &MachinePolicy::default(), &ZeroTracker { zeroed_since_home: [true; 3], ..Default::default() });
        assert!(p.ok, "{:?}", p.blocking);
        assert!(p.warnings.is_empty(), "{:?}", p.warnings);
    }

    #[test]
    fn warns_on_unset_zero_and_spindle() {
        let st = machine(true);
        let i = info("G0 X1 Y1 Z-1\nG1 X-2 F100\n");
        let p = preflight(&i, &st, &MachinePolicy::default(), &ZeroTracker::default());
        let ids: Vec<&str> = p.warnings.iter().map(|w| w.id.as_str()).collect();
        assert!(ids.contains(&"zero_not_set_x"));
        assert!(ids.contains(&"spindle_never_on"));
        assert!(ids.contains(&"no_safe_height"));
    }

    #[test]
    fn jog_clamp() {
        let l = machine_limits(&machine(true));
        let d = clamp_jog([-10.0, -10.0, -10.0], [50.0, -500.0, 0.0], l);
        assert_eq!(d, [9.5, -289.5, 0.0]);
    }

    #[test]
    fn classify() {
        assert_eq!(classify_line("G0 X10"), Risk::Motion);
        assert_eq!(classify_line("$H"), Risk::Motion);
        assert_eq!(classify_line("$J=G91 X1 F100"), Risk::Motion);
        assert_eq!(classify_line("M3 S1000"), Risk::Motion);
        assert_eq!(classify_line("G10 L20 P1 X0"), Risk::Safe);
        assert_eq!(classify_line("$110=500"), Risk::Settings);
        assert_eq!(classify_line("$RST=*"), Risk::Settings);
        assert_eq!(classify_line("$$"), Risk::Safe);
        assert_eq!(classify_line("$X"), Risk::Safe);
        assert_eq!(classify_line("G21"), Risk::Safe);
        assert_eq!(classify_line("M5"), Risk::Safe);
    }

    /// What the board makes of the line counts: it drops spaces and `/`, and ends
    /// a comment at the first `)`.
    #[test]
    fn classify_reads_a_line_as_the_board_does() {
        for (line, risk) in [
            ("(a(b)G1X50F100(", Risk::Motion),
            ("/$H", Risk::Motion),
            ("(x)$H", Risk::Motion),
            ("$ H", Risk::Motion),
            ("$ J = G91 X1 F100", Risk::Motion),
            ("/ G 0 X1", Risk::Motion),
            ("$TPW", Risk::Motion),
            ("$F=part.nc", Risk::Motion),
            ("/$130=900", Risk::Settings),
            ("(G0 X1)", Risk::Safe),
            ("; G0 X1", Risk::Safe),
            ("$ $", Risk::Safe),
        ] {
            assert_eq!(classify_line(line), risk, "{line}");
        }
    }

    #[test]
    fn only_questions_and_settings_go_out_after_a_stop() {
        for l in ["$$", "$#", "$G", "$I", "$110=500", "$RST=$", "$ES"] {
            assert!(is_question_or_setting(l), "{l}");
        }
        for l in ["$H", "$ H", "$ J=G91X1F100", "$TPW", "$F=part.nc", "$X", "$C", "$SLP", "G0 X1", "M5"] {
            assert!(!is_question_or_setting(l), "{l}");
        }
    }
}
