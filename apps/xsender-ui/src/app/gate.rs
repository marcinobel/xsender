//! Permission helpers: one place that decides whether an action is allowed
//! right now, and why not. Every button and shortcut that moves the machine or
//! changes zero asks here, so the rules and the disabled reasons stay the same
//! everywhere.

use crate::theme::Tone;
use serde_json::Value;
use xsender_core::state::{ConnState, JobState, MachineState, PauseReason};

/// Whether an action is allowed; when not, the reason shown on the disabled
/// control.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gate(Option<String>);

impl Gate {
    pub fn open() -> Gate {
        Gate(None)
    }

    pub fn closed(reason: impl Into<String>) -> Gate {
        Gate(Some(reason.into()))
    }

    pub fn allowed(&self) -> bool {
        self.0.is_none()
    }

    /// Why the action is not allowed; empty when it is.
    pub fn reason(&self) -> &str {
        self.0.as_deref().unwrap_or("")
    }

    /// Adds the reason as the disabled tooltip (and the focus tooltip).
    pub fn explain(&self, r: egui::Response) -> egui::Response {
        match &self.0 {
            Some(why) => crate::ui_kit::tip(r, why.as_str()),
            None => r,
        }
    }
}

/// A stop waits for the machine to come to rest; the daemon refuses every new
/// move until its reset, also while the state already reads Idle.
const STOPPING: &str = "The machine is stopping";

/// A board that reports in inches (`$13=1`) is not moved by the daemon
/// (hazard H34); every motion gate gives this reason and the alert banner
/// has the way out.
pub const REPORTS_INCHES: &str = "The machine reports in inches – send $13=0 first";
/// Why nothing moves after `$13` changed, until the board has told its
/// position and offsets again (hazard H34).
pub const POSITIONS_NOT_IN_MM: &str = "Waiting for the machine to report its position in mm";

fn connected(m: &MachineState) -> bool {
    m.connection.state == ConnState::Connected
}

/// Closes an otherwise open motion gate while the positions are not known
/// in mm: a board in inches, or `$13` just changed and the board has not
/// told its position again. The daemon refuses every move then (hazard
/// H34). Only motion gates use this; what moves nothing (a setting) does
/// not (`machine_free_any_units`).
fn unless_inches(g: Gate, m: &MachineState) -> Gate {
    if !g.allowed() || xsender_core::safety::positions_in_mm(m) {
        g
    } else if xsender_core::safety::reports_inches(m) {
        Gate::closed(REPORTS_INCHES)
    } else {
        Gate::closed(POSITIONS_NOT_IN_MM)
    }
}

/// A job is being sent: running, paused or stopping.
pub fn job_active(m: &MachineState) -> bool {
    matches!(m.job.state, JobState::Running | JobState::Paused | JobState::Stopping)
}

/// The job is paused at a tool change (M6).
pub fn tool_change_pause(m: &MachineState) -> bool {
    m.job.state == JobState::Paused && matches!(m.job.pause_reason, Some(PauseReason::ToolChange { .. }))
}

/// Why the controller itself is not ready, or `None` when it is idle.
fn controller_busy(m: &MachineState) -> Option<String> {
    if !connected(m) {
        return Some("Connect a machine first".into());
    }
    if m.stopping {
        return Some(STOPPING.into());
    }
    Some(match m.status.state.as_str() {
        "Idle" => return None,
        // The banner says what clears this alarm (unlock and jog away after
        // a limit, home after a reset); one generic next step here would
        // contradict it (UX-L7).
        "Alarm" => "The machine is in alarm – see the alarm banner".into(),
        "Run" | "Jog" | "Home" => "Wait until the machine stops moving".into(),
        "Hold" => "The machine is on hold – resume or stop first".into(),
        "Door" => "The safety door is open".into(),
        "" => "The machine state is not known yet".into(),
        st => format!("The machine is in {st} state"),
    })
}

/// The machine may start a new motion of its own: connected, idle, no job
/// is being sent (not even a paused one), and its positions are in mm.
pub fn machine_free(m: &MachineState) -> Gate {
    unless_inches(machine_free_any_units(m), m)
}

/// `machine_free` for what moves nothing (a setting such as `$13=0`, the
/// way out of inches): the units do not matter.
pub fn machine_free_any_units(m: &MachineState) -> Gate {
    if !connected(m) {
        return Gate::closed("Connect a machine first");
    }
    // The job is the clearer reason when one is being sent.
    match m.job.state {
        JobState::Running => Gate::closed("A job is running"),
        JobState::Paused => Gate::closed("A job is paused – stop it first"),
        JobState::Stopping => Gate::closed("The job is stopping"),
        _ => controller_busy(m).map_or_else(Gate::open, Gate::closed),
    }
}

/// The controller is connected and idle; nothing else is checked. The
/// tool-change helper's steps move the machine, so they wait for this.
pub fn controller_idle(m: &MachineState) -> Gate {
    controller_busy(m).map_or_else(Gate::open, Gate::closed)
}

/// The safety door's sub-state (`Door:0` is closed and ready to resume),
/// from the parsed field or from the state text.
fn door_substate(m: &MachineState) -> Option<i32> {
    m.status.substate.or_else(|| m.status.state.split(':').nth(1).and_then(|s| s.trim().parse().ok()))
}

/// The board says the safety door is closed: `Door:0` (ready to resume) or
/// `Door:3` (closed, restoring after the park).
pub fn door_closed(m: &MachineState) -> bool {
    m.status.state.starts_with("Door") && matches!(door_substate(m), Some(0 | 3))
}

/// A paused job or a hold may go on: connected, not in alarm, the safety
/// door closed, and the job not already stopping.
pub fn can_resume(m: &MachineState) -> Gate {
    if !connected(m) {
        return Gate::closed("Connect a machine first");
    }
    let st = m.status.state.as_str();
    if st.starts_with("Alarm") {
        return Gate::closed("The machine is in alarm – the job cannot go on; stop it");
    }
    if st.starts_with("Door") && door_substate(m) != Some(0) {
        return Gate::closed("Close the safety door first");
    }
    if m.job.state == JobState::Stopping {
        return Gate::closed("The job is stopping");
    }
    if m.stopping {
        return Gate::closed(STOPPING);
    }
    Gate::open()
}

/// Controller commands that move nothing – firmware settings, sleep,
/// reboot: connected, no job is being sent and nothing moves. Alarm and an
/// open door are fine, because these are how they get fixed.
pub fn machine_quiet(m: &MachineState) -> Gate {
    if !connected(m) {
        return Gate::closed("Connect a machine first");
    }
    match m.job.state {
        JobState::Running => return Gate::closed("A job is running"),
        JobState::Paused => return Gate::closed("A job is paused – stop it first"),
        JobState::Stopping => return Gate::closed("The job is stopping"),
        _ if m.stopping => return Gate::closed(STOPPING),
        _ => {}
    }
    let st = m.status.state.as_str();
    match st.split(':').next().unwrap_or("") {
        "Run" | "Jog" | "Home" => Gate::closed("Wait until the machine stops moving"),
        "Hold" => Gate::closed("The machine is on hold – resume or stop first"),
        "" => Gate::closed("The machine state is not known yet"),
        _ => Gate::open(),
    }
}

/// Zero or a work position may change: the machine is free, or the job waits
/// at a tool change (re-zeroing Z is part of the change).
pub fn can_set_zero(m: &MachineState) -> Gate {
    if let Some(why) = controller_busy(m) {
        return Gate::closed(why);
    }
    if tool_change_pause(m) || !job_active(m) {
        return Gate::open();
    }
    Gate::closed("Stop the job before changing zero")
}

/// Why only Z may change at a tool change.
pub const ONLY_Z_AT_TOOL_CHANGE: &str = "Only Z can change at a tool change";
/// See [`ONLY_Z_AT_TOOL_CHANGE`]: a new X or Y zero would move the rest of the job.
pub const ONLY_Z_WHILE_A_JOB_WAITS: &str = "Only Z can change while a job waits";

/// Owner decision 2026-12-13: refuse now, convert later (issue #8).
pub const RELATIVE_JOB_WAITS: &str = "The job waits in relative moves (G91): it would go on from wherever the probe leaves the tool. Stop the job first.";

/// Whether the board's last `$G` says relative moves (G91).
pub fn relative_moves(m: &MachineState) -> bool {
    m.modal.as_deref().is_some_and(|s| s.split_whitespace().any(|w| w == "G91"))
}

/// Zero or a work position may change on `axis` ("X", "Y", "Z" or "A"): as
/// `can_set_zero`, and at a tool change only Z – X and Y keep the job's
/// zero, so a slip onto Set Y 0 cannot shift the rest of the job.
pub fn can_set_zero_axis(m: &MachineState, axis: &str) -> Gate {
    let g = can_set_zero(m);
    if g.allowed() && tool_change_pause(m) && axis != "Z" {
        return Gate::closed(ONLY_Z_AT_TOOL_CHANGE);
    }
    g
}

/// Probing may start: a free machine, or a job waiting at a tool change
/// with the controller idle (setting Z for the new tool is part of the
/// change). The window adds what only it knows (see `App::probe_gate`).
pub fn can_probe(m: &MachineState) -> Gate {
    // The daemon puts the modes of the job back (owner decision 2026-12-13).
    if tool_change_pause(m) || (m.job.state == JobState::Paused && connected(m)) {
        return controller_idle(m);
    }
    machine_free(m)
}

/// Something moves under the controller's own power (a job line or a
/// jog). A feed hold is the right answer then, whatever the job state.
pub fn moving(m: &MachineState) -> bool {
    connected(m) && matches!(m.status.state.split(':').next().unwrap_or(""), "Run" | "Jog")
}

/// Alarms that homing clears and where the window offers Home: homing
/// required (11), a reset in motion (3) and the homing failures (6–10).
/// After a limit alarm (1, 2) the next step is to unlock and jog away.
pub fn home_clears(code: u32) -> bool {
    matches!(code, 3 | 6..=11)
}

/// Homing ($22) is switched on in the firmware.
pub fn homing_enabled(m: &MachineState) -> bool {
    m.setting_f64(22).is_some_and(|v| v != 0.0)
}

/// Home may run now: a free machine, or an alarm that homing clears (see
/// `home_clears`) while no job is being sent. Every full Home (the top
/// bar, the alarm banner, the program card, Home all on Control and the
/// Home key) asks here, so the next step after an alarm is the same
/// everywhere. Homing one axis (Home X, Y, Z and the DRO menu) keeps the
/// free-machine rule: it is not the way out of an alarm.
pub fn can_home(m: &MachineState) -> Gate {
    if connected(m) && m.status.state.starts_with("Alarm") {
        if job_active(m) {
            return Gate::closed("Stop the job first");
        }
        let code = m.alarm.as_ref().map(|a| a.code);
        let g = match code {
            Some(c) if home_clears(c) && (c == 11 || homing_enabled(m)) => Gate::open(),
            Some(c) if home_clears(c) => Gate::closed("Homing is off on this machine ($22) – unlock instead"),
            // No alarm code (yet): as before, homing is offered when the
            // machine homes.
            None if homing_enabled(m) => Gate::open(),
            _ => Gate::closed("Unlock first – see the alarm banner"),
        };
        return unless_inches(g, m);
    }
    machine_free(m)
}

/// Jogging is allowed: connected, idle or already jogging, and no job is
/// moving. A paused job allows jogging only at a tool change or a program
/// pause (M0/M1), where the controller is idle.
pub fn can_jog(m: &MachineState) -> Gate {
    if !connected(m) {
        return Gate::closed("Connect a machine first");
    }
    // Jogging again while a jog runs is how continuous jog moves on.
    let busy = if m.status.state == "Jog" && !m.stopping { None } else { controller_busy(m) };
    if let Some(why) = busy {
        return Gate::closed(why);
    }
    let g = match (&m.job.state, &m.job.pause_reason) {
        (JobState::Running, _) => Gate::closed("A job is running"),
        (JobState::Stopping, _) => Gate::closed("The job is stopping"),
        (JobState::Paused, Some(PauseReason::ToolChange { .. } | PauseReason::ProgramPause { .. })) => Gate::open(),
        (JobState::Paused, _) => Gate::closed("A job is paused – resume or stop it first"),
        _ => Gate::open(),
    };
    unless_inches(g, m)
}

/// The tool-change helper's steps are done (from `toolchange_status`), so the
/// job may go on.
pub fn tc_ready(tc: &Value) -> Gate {
    let names = |k: &str| -> Vec<String> { serde_json::from_value(tc[k].clone()).unwrap_or_default() };
    let (steps, done) = (names("steps"), names("done"));
    // "choose" is never marked done: the helper replaces it with the real
    // steps once the person picks. While it is listed, nothing is measured.
    if steps.iter().any(|s| s == "choose") {
        return Gate::closed("Choose how to measure the first tool");
    }
    let left = steps.iter().filter(|s| *s != "choose" && !done.contains(s)).count();
    match left {
        0 => Gate::open(),
        1 => Gate::closed("Finish the last tool-change step first"),
        n => Gate::closed(format!("Finish the {n} tool-change steps first")),
    }
}

/// Whether a new run may start. `dry` is the last fit check
/// (`job_dry_run`); its first blocking problem is the reason.
pub fn run_blocked(m: &MachineState, dry: Option<&Value>) -> Gate {
    let free = machine_free(m);
    if !free.allowed() {
        return free;
    }
    let Some(d) = dry.filter(|d| d.is_object()) else { return Gate::open() };
    if d["ok"].as_bool().unwrap_or(true) {
        return Gate::open();
    }
    let first = d["blocking"].as_array().and_then(|a| a.first()).and_then(|i| i["message"].as_str());
    Gate::closed(first.unwrap_or("The fit check found a problem"))
}

/// One derived state for the state pill, the state rail, the window title and
/// the progress chip, so a paused job never reads "Idle".
pub fn display_state(m: &MachineState) -> (String, Tone) {
    let (word, tone) = state_word(m);
    if m.job.state == JobState::Running && word == "Running" {
        let total = m.job.total_lines.max(1);
        let pct = (m.job.current_line.min(total) * 100) / total;
        return (format!("Running {pct} %"), tone);
    }
    (word, tone)
}

/// `display_state` without the job's percent ("Running", not "Running 54
/// %"): the state pill's accessible name and live text, and its label when
/// the progress chip shows the percent next to it.
pub fn state_word(m: &MachineState) -> (String, Tone) {
    if !connected(m) {
        return ("Disconnected".into(), Tone::Neutral);
    }
    let st = m.status.state.as_str();
    if st == "Alarm" {
        return match &m.alarm {
            Some(a) => (format!("Alarm {} · {}", a.code, a.title), Tone::Danger),
            None => ("Alarm".into(), Tone::Danger),
        };
    }
    if st.starts_with("Door") {
        // `Door:0` (and 3, restoring after the park) is closed; the others
        // mean the door is open or opening (E8a: words, not "Door:1").
        let word = if door_closed(m) { "Door closed" } else { "Door open" };
        return (word.into(), Tone::Warn);
    }
    match m.job.state {
        JobState::Paused => {
            let label = match &m.job.pause_reason {
                Some(PauseReason::ToolChange { tool, .. }) => format!("Paused · tool change T{tool}"),
                Some(PauseReason::Error { code, .. }) => format!("Paused · error {code}"),
                Some(PauseReason::ProgramPause { .. }) => "Paused · program pause".into(),
                Some(PauseReason::User) | None => "Paused".into(),
            };
            return (label, Tone::Warn);
        }
        JobState::Stopping => return ("Stopping".into(), Tone::Warn),
        JobState::Running if st == "Hold" => return ("Hold".into(), Tone::Warn),
        JobState::Running => return ("Running".into(), Tone::Primary),
        _ => {}
    }
    match st {
        // The daemon will not move it, so it must not look ready (A7).
        "Idle" if xsender_core::safety::reports_inches(m) => ("Inches – will not move".into(), Tone::Warn),
        // Neutral: colour only where it means something (owner decision
        // Q3, ISA-101); green stays for a run and a finished job.
        "Idle" => ("Idle".into(), Tone::Neutral),
        // The pill says what the state means (C6); the alert banner has
        // the way out.
        "Check" => ("Check mode – nothing moves".into(), Tone::Warn),
        // Without homing switches unlocking is the way on (R5).
        "Sleep" if m.setting_f64(22) == Some(0.0) => ("Sleep – reset, then unlock".into(), Tone::Warn),
        "Sleep" => ("Sleep – reset, then home".into(), Tone::Warn),
        "Run" => ("Running".into(), Tone::Primary),
        "Jog" => ("Jogging".into(), Tone::Primary),
        "Home" => ("Homing".into(), Tone::Primary),
        "Hold" => ("Hold".into(), Tone::Warn),
        "" => ("Connecting".into(), Tone::Neutral),
        other => (other.to_string(), Tone::Warn),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use xsender_core::state::AlarmInfo;

    fn m(state: &str, job: JobState, pause: Option<PauseReason>) -> MachineState {
        let mut m = MachineState::default();
        m.connection.state = ConnState::Connected;
        m.status.state = state.into();
        m.job.state = job;
        m.job.pause_reason = pause;
        m.job.total_lines = 200;
        m.job.current_line = 124;
        m
    }

    #[test]
    fn table_of_states_gives_zero_free_and_label() {
        use JobState::*;
        let tc = || Some(PauseReason::ToolChange { tool: 2, line: 40 });
        let err = || Some(PauseReason::Error { code: 20, line: 9, text: "bad".into() });
        // (controller, job, pause reason) -> (can_set_zero, machine_free, label, tone)
        type Row<'a> = (&'a str, JobState, Option<PauseReason>, bool, bool, &'a str, Tone);
        let rows: Vec<Row> = vec![
            // Plan E9 (owner decision Q3): "Grey pill and rail for Idle".
            ("Idle", None, Option::None, true, true, "Idle", Tone::Neutral),
            ("Idle", Loaded, Option::None, true, true, "Idle", Tone::Neutral),
            ("Idle", Completed, Option::None, true, true, "Idle", Tone::Neutral),
            ("Run", Running, Option::None, false, false, "Running 62 %", Tone::Primary),
            ("Hold", Running, Option::None, false, false, "Hold", Tone::Warn),
            ("Idle", Paused, Some(PauseReason::User), false, false, "Paused", Tone::Warn),
            ("Hold", Paused, Some(PauseReason::User), false, false, "Paused", Tone::Warn),
            ("Idle", Paused, tc(), true, false, "Paused · tool change T2", Tone::Warn),
            ("Hold", Paused, tc(), false, false, "Paused · tool change T2", Tone::Warn),
            ("Idle", Paused, err(), false, false, "Paused · error 20", Tone::Warn),
            ("Idle", Paused, Some(PauseReason::ProgramPause { line: 3 }), false, false, "Paused · program pause", Tone::Warn),
            ("Idle", Stopping, Option::None, false, false, "Stopping", Tone::Warn),
            ("Jog", None, Option::None, false, false, "Jogging", Tone::Primary),
            ("Home", None, Option::None, false, false, "Homing", Tone::Primary),
            ("Alarm", None, Option::None, false, false, "Alarm", Tone::Danger),
            ("Door", Running, Option::None, false, false, "Door open", Tone::Warn),
        ];
        for (st, job, pause, zero, free, label, tone) in rows {
            let mm = m(st, job, pause.clone());
            let ctx = format!("{st} / {job:?} / {pause:?}");
            assert_eq!(can_set_zero(&mm).allowed(), zero, "can_set_zero for {ctx}");
            assert_eq!(machine_free(&mm).allowed(), free, "machine_free for {ctx}");
            assert_eq!(display_state(&mm), (label.to_string(), tone), "display_state for {ctx}");
            // Every closed gate says why.
            for g in [can_set_zero(&mm), machine_free(&mm), can_jog(&mm)] {
                assert_eq!(g.allowed(), g.reason().is_empty(), "reason for {ctx}: {g:?}");
            }
        }
    }

    #[test]
    fn disconnected_blocks_everything() {
        let mut mm = m("Idle", JobState::None, None);
        mm.connection.state = ConnState::Disconnected;
        assert_eq!(machine_free(&mm).reason(), "Connect a machine first");
        assert!(!can_set_zero(&mm).allowed());
        assert!(!can_jog(&mm).allowed());
        assert_eq!(display_state(&mm), ("Disconnected".into(), Tone::Neutral));
    }

    #[test]
    fn alarm_label_has_code_and_title() {
        let mut mm = m("Alarm", JobState::None, None);
        mm.alarm = Some(AlarmInfo { code: 1, title: "Hard limit".into(), help: String::new() });
        assert_eq!(display_state(&mm).0, "Alarm 1 · Hard limit");
        assert!(machine_free(&mm).reason().contains("alarm"));
    }

    #[test]
    fn jogging_rules() {
        assert!(can_jog(&m("Idle", JobState::Loaded, None)).allowed());
        assert!(can_jog(&m("Jog", JobState::None, None)).allowed());
        assert!(!can_jog(&m("Run", JobState::Running, None)).allowed());
        assert!(can_jog(&m("Idle", JobState::Paused, Some(PauseReason::ToolChange { tool: 1, line: 1 }))).allowed());
        assert!(!can_jog(&m("Idle", JobState::Paused, Some(PauseReason::User))).allowed());
        assert!(!can_jog(&m("Hold", JobState::None, None)).allowed());
    }

    #[test]
    fn only_z_may_change_at_a_tool_change() {
        let tc = m("Idle", JobState::Paused, Some(PauseReason::ToolChange { tool: 2, line: 40 }));
        assert!(can_set_zero_axis(&tc, "Z").allowed());
        for ax in ["X", "Y", "A"] {
            assert_eq!(can_set_zero_axis(&tc, ax).reason(), ONLY_Z_AT_TOOL_CHANGE, "{ax}");
        }
        // Without a job every axis may change; a running job closes all.
        let idle = m("Idle", JobState::Loaded, None);
        assert!(["X", "Y", "Z", "A"].iter().all(|a| can_set_zero_axis(&idle, a).allowed()));
        let run = m("Run", JobState::Running, None);
        assert!(!can_set_zero_axis(&run, "Z").allowed());
    }

    #[test]
    fn home_is_offered_only_for_alarms_homing_clears() {
        let alarm = |code: u32, homing: bool| {
            let mut a = m("Alarm", JobState::None, None);
            a.alarm = Some(AlarmInfo { code, title: String::new(), help: String::new() });
            a.settings.insert(22, if homing { "1" } else { "0" }.into());
            a
        };
        for c in [3, 6, 7, 8, 9, 10, 11] {
            assert!(can_home(&alarm(c, true)).allowed(), "alarm {c}");
        }
        for c in [1, 2, 4, 5, 12, 13] {
            assert_eq!(can_home(&alarm(c, true)).reason(), "Unlock first – see the alarm banner", "alarm {c}");
        }
        assert!(can_home(&alarm(3, false)).reason().contains("$22"));
        assert!(can_home(&alarm(11, false)).allowed(), "alarm 11 means homing is on");
        let mut busy = alarm(11, true);
        busy.job.state = JobState::Paused;
        assert_eq!(can_home(&busy).reason(), "Stop the job first");
        assert!(can_home(&m("Idle", JobState::None, None)).allowed());
        assert!(!can_home(&m("Run", JobState::Running, None)).allowed());
    }

    #[test]
    fn moving_means_run_or_jog() {
        assert!(moving(&m("Jog", JobState::Paused, Some(PauseReason::ToolChange { tool: 1, line: 1 }))));
        assert!(moving(&m("Run", JobState::Running, None)));
        assert!(!moving(&m("Idle", JobState::Paused, None)));
        assert!(!moving(&m("Hold:0", JobState::Running, None)));
    }

    #[test]
    fn tool_change_ready_counts_open_steps() {
        assert!(tc_ready(&json!({})).allowed());
        // A pending first-tool choice is an open step (it is never "done").
        assert_eq!(tc_ready(&json!({ "steps": ["choose"], "done": [] })).reason(), "Choose how to measure the first tool");
        assert!(!tc_ready(&json!({ "steps": ["choose", "change"], "done": ["change"] })).allowed());
        assert_eq!(tc_ready(&json!({ "steps": ["change", "set_z"], "done": ["change"] })).reason(), "Finish the last tool-change step first");
        assert_eq!(tc_ready(&json!({ "steps": ["change", "set_z"], "done": [] })).reason(), "Finish the 2 tool-change steps first");
    }

    #[test]
    fn run_gate_uses_the_first_blocking_message() {
        let idle = m("Idle", JobState::Loaded, None);
        assert!(run_blocked(&idle, None).allowed());
        assert!(run_blocked(&idle, Some(&json!({ "ok": true, "blocking": [] }))).allowed());
        let d = json!({ "ok": false, "blocking": [{ "message": "X leaves the travel" }, { "message": "second" }] });
        assert_eq!(run_blocked(&idle, Some(&d)).reason(), "X leaves the travel");
        assert_eq!(run_blocked(&m("Run", JobState::Running, None), None).reason(), "A job is running");
    }

    #[test]
    fn resume_waits_for_alarm_door_and_stopping() {
        let paused = || m("Idle", JobState::Paused, Some(PauseReason::User));
        assert!(can_resume(&paused()).allowed());
        let mut a = paused();
        a.status.state = "Alarm".into();
        assert!(can_resume(&a).reason().contains("alarm"));
        let mut d = paused();
        d.status.state = "Door".into();
        d.status.substate = Some(1);
        assert_eq!(can_resume(&d).reason(), "Close the safety door first");
        d.status.substate = Some(0);
        assert!(can_resume(&d).allowed(), "Door:0 is closed and ready to resume");
        assert!(can_resume(&m("Door:0", JobState::Running, None)).allowed());
        assert!(!can_resume(&m("Door:1", JobState::Running, None)).allowed());
        assert!(!can_resume(&m("Idle", JobState::Stopping, None)).allowed());
        let mut off = paused();
        off.connection.state = ConnState::Disconnected;
        assert!(!can_resume(&off).allowed());
    }

    /// Between rest and reset the state can read Idle for a moment.
    #[test]
    fn a_stop_without_a_job_closes_every_motion_gate() {
        let mut s = m("Idle", JobState::None, None);
        s.stopping = true;
        for (name, g) in [("free", machine_free(&s)), ("resume", can_resume(&s)), ("quiet", machine_quiet(&s)), ("jog", can_jog(&s)), ("home", can_home(&s)), ("zero", can_set_zero(&s)), ("helper", controller_idle(&s))] {
            assert_eq!(g.reason(), "The machine is stopping", "{name}");
        }
    }

    /// Hazard H34: the daemon refuses to move a board in inches; the window
    /// says so on every motion control instead of looking ready.
    #[test]
    fn a_machine_in_inches_closes_every_motion_gate() {
        let mut inch = m("Idle", JobState::Loaded, None);
        inch.settings.insert(13, "1".into());
        for (name, g) in [("free", machine_free(&inch)), ("jog", can_jog(&inch)), ("home", can_home(&inch)), ("run", run_blocked(&inch, None)), ("probe", can_probe(&inch))] {
            assert_eq!(g.reason(), REPORTS_INCHES, "{name}");
        }
        // Settings stay open: sending $13=0 is the way out.
        assert!(machine_quiet(&inch).allowed());
        assert_eq!(state_word(&inch), ("Inches – will not move".to_string(), Tone::Warn));
        // An alarm or a moving machine is the more pressing reason.
        let mut a = inch.clone();
        a.status.state = "Alarm".into();
        assert!(machine_free(&a).reason().contains("alarm"));
        inch.settings.insert(13, "0".into());
        assert!(machine_free(&inch).allowed() && can_jog(&inch).allowed());
    }

    /// After `$13` changed the positions may still be in inches until the
    /// board tells them again: the daemon moves nothing, and every motion
    /// gate says so (`safety::positions_in_mm`).
    #[test]
    fn positions_not_yet_in_mm_close_every_motion_gate() {
        let mut s = m("Idle", JobState::Loaded, None);
        s.units_changed = true;
        for (name, g) in [("free", machine_free(&s)), ("jog", can_jog(&s)), ("home", can_home(&s)), ("run", run_blocked(&s, None)), ("probe", can_probe(&s))] {
            assert_eq!(g.reason(), POSITIONS_NOT_IN_MM, "{name}");
        }
        assert!(machine_quiet(&s).allowed());
    }

    /// What moves nothing stays open on a board in inches: `$13=0` is the
    /// way out, and it must not wait for itself.
    #[test]
    fn a_still_machine_in_inches_may_take_settings() {
        let mut inch = m("Idle", JobState::None, None);
        inch.settings.insert(13, "1".into());
        assert!(machine_free_any_units(&inch).allowed());
        assert_eq!(machine_free_any_units(&m("Run", JobState::Running, None)).reason(), "A job is running");
    }

    #[test]
    fn door_and_controller_states_read_in_words() {
        for (st, sub, word) in [("Door", Some(1), "Door open"), ("Door:1", None, "Door open"), ("Door", Some(2), "Door open"), ("Door", Some(0), "Door closed"), ("Door:0", None, "Door closed")] {
            let mut d = m(st, JobState::None, None);
            d.status.substate = sub;
            assert_eq!(state_word(&d), (word.to_string(), Tone::Warn), "{st} {sub:?}");
        }
        assert_eq!(state_word(&m("Check", JobState::None, None)).0, "Check mode – nothing moves");
        // Plan card F1: 'Sleep wording "reset, then home (or unlock)"' –
        // unlock where the machine has no homing ($22=0).
        let mut sleep = m("Sleep", JobState::None, None);
        sleep.settings.insert(22, "1".into());
        assert_eq!(state_word(&sleep).0, "Sleep – reset, then home");
        sleep.settings.insert(22, "0".into());
        assert_eq!(state_word(&sleep).0, "Sleep – reset, then unlock");
    }

    #[test]
    fn quiet_allows_alarm_but_not_a_job_or_motion() {
        assert!(machine_quiet(&m("Idle", JobState::None, None)).allowed());
        assert!(machine_quiet(&m("Alarm", JobState::None, None)).allowed());
        assert!(machine_quiet(&m("Door", JobState::None, None)).allowed());
        for (st, job) in [("Run", JobState::None), ("Jog", JobState::None), ("Home", JobState::None), ("Hold:0", JobState::None), ("Idle", JobState::Paused), ("Run", JobState::Running), ("", JobState::None)] {
            let g = machine_quiet(&m(st, job, None));
            assert!(!g.allowed() && !g.reason().is_empty(), "{st} / {job:?}");
        }
        assert!(controller_idle(&m("Idle", JobState::Paused, None)).allowed());
        assert!(!controller_idle(&m("Hold", JobState::Paused, None)).allowed());
    }
}
