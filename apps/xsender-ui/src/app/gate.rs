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

fn connected(m: &MachineState) -> bool {
    m.connection.state == ConnState::Connected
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
    Some(match m.status.state.as_str() {
        "Idle" => return None,
        "Alarm" => "The machine is in alarm – unlock or home it first".into(),
        "Run" | "Jog" | "Home" => "Wait until the machine stops moving".into(),
        "Hold" => "The machine is on hold – resume or stop first".into(),
        "Door" => "The safety door is open".into(),
        "" => "The machine state is not known yet".into(),
        st => format!("The machine is in {st} state"),
    })
}

/// The machine may start a new motion of its own: connected, idle, and no job
/// is being sent (not even a paused one).
pub fn machine_free(m: &MachineState) -> Gate {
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

/// Jogging is allowed: connected, idle or already jogging, and no job is
/// moving. A paused job allows jogging only at a tool change or a program
/// pause (M0/M1), where the controller is idle.
pub fn can_jog(m: &MachineState) -> Gate {
    if !connected(m) {
        return Gate::closed("Connect a machine first");
    }
    // Jogging again while a jog runs is how continuous jog moves on.
    let busy = if m.status.state == "Jog" { None } else { controller_busy(m) };
    if let Some(why) = busy {
        return Gate::closed(why);
    }
    match (&m.job.state, &m.job.pause_reason) {
        (JobState::Running, _) => Gate::closed("A job is running"),
        (JobState::Stopping, _) => Gate::closed("The job is stopping"),
        (JobState::Paused, Some(PauseReason::ToolChange { .. } | PauseReason::ProgramPause { .. })) => Gate::open(),
        (JobState::Paused, _) => Gate::closed("A job is paused – resume or stop it first"),
        _ => Gate::open(),
    }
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
    if st == "Door" {
        return ("Door open".into(), Tone::Warn);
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
        JobState::Running => {
            let total = m.job.total_lines.max(1);
            let pct = (m.job.current_line.min(total) * 100) / total;
            return (format!("Running {pct} %"), Tone::Primary);
        }
        _ => {}
    }
    match st {
        "Idle" => ("Idle".into(), Tone::Ok),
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
            ("Idle", None, Option::None, true, true, "Idle", Tone::Ok),
            ("Idle", Loaded, Option::None, true, true, "Idle", Tone::Ok),
            ("Idle", Completed, Option::None, true, true, "Idle", Tone::Ok),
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
