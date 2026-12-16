//! Tool change helper (step by step) and the tool change settings.

use super::control::right_aligned;
use super::gate::{self, Gate};
use super::probe_start::{ProbeAt, BIT_ABOVE, CLIP_ON, SENSOR_CHECKLIST};
use super::trust::Move;
use super::App;
use crate::backend::Shared;
use crate::theme::{card_frame, elevation, space, ty, Tone, T};
use crate::ui_kit;
use egui::{vec2, RichText};
use serde_json::{json, Value};
use xsender_core::state::{ConnState, JobState, MachineState, PauseReason};

/// Tool-change card width (narrower when the free view column is).
const TC_CARD_W: f32 = 420.0;
/// Height of the step's main button.
const TC_MAIN_H: f32 = 40.0;
/// Width of the card's Stop spindle button.
const TC_STOP_SPINDLE_W: f32 = 140.0;
/// Step dot diameter.
const TC_DOT: f32 = 12.0;
/// Typical card height, for centring it in the view. A fixed guess, not the
/// measured height, so the top edge stays put when a step adds a line.
const TC_EST_H: f32 = 360.0;
/// Least height of the tool-change card: its header, the pinned step and
/// the foot. Under a banner the stacked Shop floor layout leaves less (or
/// no) room; the card then grows up under the banner, so the one thing to
/// do now stays on screen.
const TC_LEAST_H: f32 = 240.0;

/// Shortest time between two `toolchange_status` fetches while the helper's
/// state does not match the pause yet (the daemon may take up to 30 s to
/// start the change).
const TC_REFETCH: std::time::Duration = std::time::Duration::from_millis(1000);

/// What "go on" means in the current state. Every resume path – the run
/// row, the top bar, the action bar, distance mode, Ctrl+8 – asks here and
/// goes through `App::resume`, so they all do the same thing. Each case
/// carries the gate that decides whether it may happen now.
pub(super) enum GoOn {
    /// The job waits at a tool change: continue through the helper, only
    /// when its steps are done.
    ToolChange(Gate),
    /// A paused job (by the person or by M0/M1): `job_resume`.
    Job(Gate),
    /// The controller rejected `line`: going on leaves it out, so it first
    /// asks the two-step "Skip this line?" question.
    Skip { line: usize, gate: Gate },
    /// The controller holds (feed hold or door) without a paused job:
    /// `cycle_start`.
    Cycle(Gate),
    /// Nothing is paused.
    Nothing,
}

impl GoOn {
    /// Keeps a `Skip` only when the skip question was asked for its line.
    pub(super) fn filter_skip(self, asked: Option<usize>) -> GoOn {
        match self {
            GoOn::Skip { line, .. } if asked != Some(line) => GoOn::Nothing,
            go => go,
        }
    }

    /// The gate of the case; `None` when nothing is paused.
    pub(super) fn gate(&self) -> Option<&Gate> {
        match self {
            GoOn::ToolChange(g) | GoOn::Job(g) | GoOn::Cycle(g) | GoOn::Skip { gate: g, .. } => Some(g),
            GoOn::Nothing => None,
        }
    }
}

/// The helper state belongs to this pause: active, the same tool and line,
/// and written by the daemon for this change (`count` is reset to 0 when a
/// job starts and goes up when a change begins, so an entry left over from
/// an earlier job reads 0). A reply without `count` is taken as it is.
pub(super) fn tc_matches(t: &Value, tool: u32, line: usize) -> bool {
    t["active"] == json!(true)
        && t["tool"].as_u64() == Some(u64::from(tool))
        && t["line"].as_u64() == Some(line as u64)
        && t["count"].as_u64().is_none_or(|c| c >= 1)
}

/// Plain text for each step: (title, what to do, button).
fn step_text(step: &str, tool: u32) -> (&'static str, String, &'static str) {
    match step {
        "choose" => ("First tool", "No length is known yet. Measure the old tool and the new one, or only the new one?".into(), ""),
        "probe_initial" => ("Measure the old tool", "The tool still in the spindle is measured first. Put the plate or clip in place.".into(), "Measure the old tool"),
        "manual_location" => ("Go to the change spot", "Moves to the place set for tool changes.".into(), "Go to the change spot"),
        "change" => ("Change the tool", format!("The spindle is off. Put in tool T{tool}, then press I changed the tool."), "I changed the tool"),
        "probe_new" => ("Measure the new tool", "Z is set so the new tool cuts at the same depth.".into(), "Measure the new tool"),
        "probe_length" => ("Measure the tool length", "The length becomes the reference for the next changes.".into(), "Measure the tool length"),
        "set_z" => ("Set Z for the new tool", "Put the touch plate on the work and probe, or zero Z by hand.".into(), "Probe the work surface"),
        _ => ("", String::new(), ""),
    }
}

/// "Step k of n: title" for step `s`, announced when it changes. `compact`
/// (pinned on a short card) uses the body size, to save height.
fn tc_step_title(ui: &mut egui::Ui, s: &str, k: usize, n: usize, tool: u32, compact: bool) {
    let (title, _, _) = step_text(s, tool);
    let text = RichText::new(format!("Step {} of {n}: {title}", k + 1));
    let h = ui.label(if compact { text.family(ty::semibold()) } else { text.text_style(ty::title()) });
    ui_kit::a11y::live(&h, false);
}

/// The helper operation for a step ("set_z" probes the plate).
fn step_op(step: &str) -> &str {
    if step == "set_z" { "probe_plate" } else { step }
}

/// Helper steps that touch a plate or sensor: they start through the
/// probe-start step, like every other probe button (plan A1).
fn step_probes(step: &str) -> bool {
    matches!(step, "probe_initial" | "probe_new" | "probe_length" | "set_z")
}

/// The "Before probing" lines for a helper step that probes on a plate.
fn tc_plate_checklist(step: &str) -> &'static [&'static str] {
    if step == "set_z" {
        &["Place the plate on the work, under the bit.", CLIP_ON, BIT_ABOVE]
    } else {
        &["Put the touch plate in its place for measuring the tool.", CLIP_ON]
    }
}

/// The start step of the card's own button for `step`.
fn tc_probe_at(step: &str, redo: bool) -> ProbeAt {
    ProbeAt::ToolChange { step: step.to_string(), redo }
}

/// A quiet text link for a deliberate way past a check.
fn quiet_link(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.link(RichText::new(text).text_style(egui::TextStyle::Small))
}

/// The re-zero strategies: on Continue the daemon lifts, goes back to
/// where the job stopped, restarts the spindle and puts the modes back.
/// Pause and Run code go on from where the tool is, as the program left
/// the spindle and the modes.
pub(super) fn goes_back(strategy: &str) -> bool {
    matches!(strategy, "standard" | "flexible" | "fixed_sensor")
}

/// Why "I changed the tool" waits.
pub(super) const SPINDLE_ON: &str = "Stop the spindle first";
/// Why the probe, zero and step buttons wait: a helper step (or Continue)
/// sends several commands in a row, and the controller can read Idle
/// between them.
pub(super) const TC_STEP_BUSY: &str = "Wait for the tool-change step to finish";
/// Why Continue waits with Pause or Run code until Z is set.
pub(super) const Z_NOT_SET: &str = "Set Z for the new tool first, or confirm in the tool-change card that Z is unchanged";
/// `Z_NOT_SET` while the card is folded into the program card.
const Z_NOT_SET_FOLDED: &str = "Set Z for the new tool first, or confirm in the tool-change card (Show steps) that Z is unchanged";
/// What the card says while the helper's state is not known yet.
pub(super) const TC_CHECKING: &str = "Checking the tool-change steps…";
/// Why an agent's plain resume at a tool change cannot be allowed.
pub(super) const TC_AGENT_CONTINUE: &str = "The job is at a tool change: it goes on with Continue job in the tool change card, not with a plain resume";
/// Why Z may not be set yet at a tool change: a Z set with the old tool in
/// the spindle is wrong for the new one, yet the helper would count it.
pub(super) const CHANGE_FIRST: &str = "Change the tool first, then set Z";
/// The card's zero by hand, and what the paper method is.
const ZERO_HERE: &str = "Zero Z here (paper method)";
const PAPER_METHOD: &str = "Paper method: lower the bit until it just grips a sheet of paper on the work, then zero Z here";
/// The Probe tab's message after it set Z through the helper.
const TC_PROBED: &str = "Probing done; Z is set for the new tool";

/// Why Continue is off at a tool change, as a kind: the card words some of
/// them itself and picks the gate of its second step by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TcBlock {
    /// A helper step or Continue is still being sent, or its result is
    /// still being fetched.
    Busy,
    /// The helper's state is not known yet.
    Checking,
    /// Steps are left (or the first-tool choice).
    Steps,
    /// Pause or Run code: Z for the new tool is not set (`tc_z_left`).
    ZNotSet,
    /// The job may not go on at all now (alarm, door, stopping).
    Resume,
}

/// Slot set after a helper call succeeds: the cached state is out of date
/// until the next `toolchange_status` answer, which clears it. `true` asks
/// for that fetch at once; `false` once it was sent (a failed fetch is then
/// retried at the usual pace, not every frame).
const TC_REFRESH: &str = "tc_refresh";

/// The helper's list under `key` ("steps" or "done").
fn names(t: &Value, key: &str) -> Vec<String> {
    serde_json::from_value(t[key].clone()).unwrap_or_default()
}

/// After a helper call: keeps the shown state (no flash back to
/// "Checking…" and its announcement, UX L-6) but marks it out of date, so
/// it is fetched again and every step, zero and Continue waits for it.
fn refresh(s: &mut Shared, _: &Value) {
    s.slots.insert(TC_REFRESH.into(), json!(true));
}

/// The fetched state is in: it is current again.
fn refreshed(s: &mut Shared, _: &Value) {
    s.slots.remove(TC_REFRESH);
}

impl App {
    /// Keeps the cached tool-change helper state in step with the pause:
    /// cleared when a tool-change pause begins or ends, and fetched again –
    /// at most once a second – while it is missing or belongs to another
    /// change. Runs once per frame, before anything reads the cache.
    pub(super) fn sync_toolchange(&mut self, ctx: &egui::Context, m: &Option<MachineState>) {
        let key = m.as_ref().filter(|m| gate::tool_change_pause(m)).and_then(|m| match m.job.pause_reason {
            Some(PauseReason::ToolChange { tool, line }) => Some((tool, line)),
            _ => None,
        });
        if key != self.tc_key {
            self.tc_key = key;
            self.tc_fetched = None;
            // A new tool change opens with its steps shown and without an
            // earlier change's "Skip the steps…" or "Z is unchanged" answer.
            self.tc_small = false;
            self.tc_force_ask = None;
            self.tc_z_ask = None;
            // Nor with an earlier change's open probe-start step.
            self.close_tool_change_probe_start();
            let mut s = self.be.shared.lock().unwrap();
            s.slots.remove("tc");
            s.slots.remove(TC_REFRESH);
        }
        let Some((tool, line)) = key else { return };
        let (matches, stale, now) = {
            let s = self.be.shared.lock().unwrap();
            let marker = s.slots.get(TC_REFRESH);
            (s.slots.get("tc").is_some_and(|t| tc_matches(t, tool, line)), marker.is_some(), marker == Some(&json!(true)))
        };
        let fresh = matches && !stale;
        // Right after a step its result is fetched at once; otherwise at
        // most once a second.
        let waiting = !now && self.tc_fetched.is_some_and(|t| t.elapsed() < TC_REFETCH);
        if !fresh && !waiting && !self.be.busy("toolchange_status") && !self.be.busy("toolchange_step") {
            self.tc_fetched = Some(std::time::Instant::now());
            let mut s = self.be.shared.lock().unwrap();
            if stale {
                s.slots.insert(TC_REFRESH.into(), json!(false));
            }
            drop(s);
            self.be.call_then("toolchange_status", json!({}), Some("tc".into()), Some(refreshed));
        }
        if !fresh {
            ctx.request_repaint_after(TC_REFETCH);
        }
    }

    /// Notes that the controller reports its accessories (any of S, C, F
    /// or M seen in `A:`); a new connection starts over. Runs every frame.
    pub(super) fn track_accessories(&mut self, m: &Option<MachineState>) {
        match m.as_ref().filter(|m| m.connection.state == ConnState::Connected) {
            None => self.accessories_seen = false,
            Some(m) => {
                let a = &m.status.accessories;
                self.accessories_seen |= a.spindle_cw || a.spindle_ccw || a.flood || a.mist;
            }
        }
    }

    /// The spindle (or laser) may be on, failing closed. The `A:` field (S
    /// or C) says on. Its absence says off only once the controller has
    /// shown that it reports `A:` at all (`accessories_seen`): grblHAL
    /// leaves the field out when nothing is on, and sends it only with
    /// `Ov:`, which `$10` or the build can switch off. Until then an rpm
    /// above 0 in `FS:` counts as on (code M1). With `A:` known, a stale rpm
    /// (a report without `FS:` keeps the last one) cannot keep "I changed
    /// the tool" shut for good.
    pub(super) fn spindle_on(&self, m: &MachineState) -> bool {
        let a = &m.status.accessories;
        a.spindle_cw || a.spindle_ccw || (!self.accessories_seen && m.status.spindle_rpm > 0.0)
    }

    /// The tool-change helper's state for the current pause, or `None`
    /// while it is not known (see `sync_toolchange`).
    fn tc_status(&self, m: &MachineState) -> Option<Value> {
        let Some(PauseReason::ToolChange { tool, line }) = m.job.pause_reason.as_ref().filter(|_| gate::tool_change_pause(m)) else { return None };
        self.be.shared.lock().unwrap().slots.get("tc").filter(|t| tc_matches(t, *tool, *line)).cloned()
    }

    /// A helper step or Continue is still being sent, or the state after
    /// one is not in yet (see `refresh`).
    pub(super) fn tc_step_busy(&self) -> bool {
        self.be.busy("toolchange_step") || self.be.busy("toolchange_continue") || self.be.shared.lock().unwrap().slots.contains_key(TC_REFRESH)
    }

    /// Whether the job may go on from the tool change: the helper's steps
    /// are done, Z is set for the new tool (with Pause or Run code, which
    /// do not set it themselves, see `tc_z_left`) and nothing is still being
    /// sent. Until the helper's state is known the answer is no.
    pub(super) fn tc_gate(&self, m: &MachineState) -> Gate {
        self.tc_gate_why(m).0
    }

    /// `tc_gate` with the kind of reason when it is closed.
    fn tc_gate_why(&self, m: &MachineState) -> (Gate, Option<TcBlock>) {
        if self.tc_step_busy() {
            return (Gate::closed(TC_STEP_BUSY), Some(TcBlock::Busy));
        }
        let Some(t) = self.tc_status(m) else { return (Gate::closed(TC_CHECKING), Some(TcBlock::Checking)) };
        let g = gate::tc_ready(&t);
        if !g.allowed() {
            return (g, Some(TcBlock::Steps));
        }
        if self.tc_z_left(&t) {
            return (Gate::closed(if self.tc_small { Z_NOT_SET_FOLDED } else { Z_NOT_SET }), Some(TcBlock::ZNotSet));
        }
        (g, None)
    }

    /// Continue at this tool change: `can_resume`, then `tc_gate`, with the
    /// kind of reason when it is closed.
    fn tc_continue_why(&self, m: &MachineState) -> (Gate, Option<TcBlock>) {
        let resume = gate::can_resume(m);
        if resume.allowed() { self.tc_gate_why(m) } else { (resume, Some(TcBlock::Resume)) }
    }

    /// Whether Z may be set at this tool change (zero, plate, the Probe
    /// tab): only once the helper says the tool was changed. A Z set with
    /// the old tool in would count as Set Z for the new one and open
    /// Continue (code H1). Open outside a tool change.
    pub(super) fn tc_z_gate(&self, m: &MachineState) -> Gate {
        if !gate::tool_change_pause(m) {
            return Gate::open();
        }
        match self.tc_status(m) {
            None => Gate::closed(TC_CHECKING),
            Some(t) if !names(&t, "done").iter().any(|d| d == "change") => Gate::closed(CHANGE_FIRST),
            Some(_) => Gate::open(),
        }
    }

    /// With Pause or Run code the helper has no Z step and the job goes on
    /// from where the tool is: until Z is set for the new tool (the card's
    /// plate or zero by hand, or Zero Z on Control – all mark `set_z`),
    /// going on would cut with the old tool's Z. The re-zero strategies
    /// guard this with their own steps.
    pub(super) fn tc_z_left(&self, t: &Value) -> bool {
        !goes_back(&self.tc_strategy(t)) && !names(t, "done").iter().any(|d| d == "set_z")
    }

    /// Whether probing or a zero may start at a tool change: the controller
    /// is idle and no helper step is still being sent (its commands could
    /// mix with the probe's or the zero's).
    pub(super) fn tc_probe_or_zero_gate(&self, m: &MachineState) -> Gate {
        if gate::tool_change_pause(m) && self.tc_step_busy() {
            return Gate::closed(TC_STEP_BUSY);
        }
        Gate::open()
    }

    /// Whether helper step `step` of the current tool change measures on
    /// the fixed tool sensor: every measuring step of the Fixed sensor
    /// strategy does (the daemon moves the tool over the sensor).
    pub(super) fn tc_on_sensor(&self, m: &MachineState, step: &str) -> bool {
        step_probes(step) && step != "set_z" && self.tc_status(m).is_some_and(|t| self.tc_strategy(&t) == "fixed_sensor")
    }

    /// The "Before probing" lines for helper step `step`.
    fn tc_checklist(&self, m: &MachineState, step: &str) -> &'static [&'static str] {
        if self.tc_on_sensor(m, step) { &SENSOR_CHECKLIST } else { tc_plate_checklist(step) }
    }

    /// The strategy of the current tool change: the helper's own answer,
    /// else a measuring strategy when its steps measure, else the setting.
    pub(super) fn tc_strategy(&self, t: &Value) -> String {
        if let Some(s) = t["strategy"].as_str() {
            return s.to_string();
        }
        if names(t, "steps").iter().any(|s| s != "change") {
            return "standard".into();
        }
        self.cfg()["toolchange"]["strategy"].as_str().unwrap_or("pause").to_string()
    }

    /// Whether the job that waits is in relative moves (G91): the program up
    /// to where it waits says so, or the board's last `$G` does.
    pub(super) fn job_in_relative_moves(&self, m: &MachineState) -> bool {
        let line = match m.job.pause_reason {
            Some(PauseReason::ToolChange { line, .. }) => line + 1,
            _ => m.job.sent + 1,
        };
        let prog = self.program.lock().unwrap();
        let by_program = prog.as_ref().is_some_and(|p| !xsender_gcode::state_before_line(&p.lines, line.min(p.lines.len() + 1)).0.absolute);
        by_program || gate::relative_moves(m)
    }

    /// Whether the touch plate may set Z at this tool change. With Pause or
    /// Run code the daemon puts the modes of the job back after the touch
    /// (owner decision 2026-12-13), but a job in relative moves would go on
    /// from the plate.
    pub(super) fn tc_plate_gate(&self, m: &MachineState) -> Gate {
        let goes_back = self.tc_status(m).is_some_and(|t| goes_back(&self.tc_strategy(&t)));
        if !goes_back && self.job_in_relative_moves(m) {
            return Gate::closed(gate::RELATIVE_JOB_WAITS);
        }
        Gate::open()
    }

    /// What the Hold slot offers: Hold whenever something moves (a jog at
    /// a tool change or program pause still needs its feed hold, UX-M3),
    /// else what resuming means now.
    pub(super) fn go_on_shown(&self, m: &MachineState) -> GoOn {
        if gate::moving(m) { GoOn::Nothing } else { self.go_on(m) }
    }

    /// What resuming means now (see `GoOn`).
    pub(super) fn go_on(&self, m: &MachineState) -> GoOn {
        let resume = gate::can_resume(m);
        if gate::tool_change_pause(m) {
            GoOn::ToolChange(if resume.allowed() { self.tc_gate(m) } else { resume })
        } else if m.job.state == JobState::Paused {
            match m.job.pause_reason {
                Some(PauseReason::Error { line, .. }) => GoOn::Skip { line, gate: resume },
                _ => GoOn::Job(resume),
            }
        } else if m.status.state.starts_with("Hold") || m.status.state.starts_with("Door") {
            GoOn::Cycle(resume)
        } else {
            GoOn::Nothing
        }
    }

    /// Whether a person may allow an agent's `op` with `args` now: the
    /// same gate as the window's own button for it (`resume`). Going on
    /// from a pause uses `go_on`, so a tool change goes on only through the
    /// helper, once its steps are done, and a rejected line still takes the
    /// two-step skip question. A run or a move to a place (`agent_move`,
    /// also the helper steps that go to a machine X/Y) takes the window's
    /// one move gate, so it also waits while the window
    /// does not trust the position (owner decision 2026-12-16, window only:
    /// the daemon does not change). A setting moves nothing, so a board in
    /// inches does not shut it (`$13=0` is the way out); anything else
    /// needs a free machine.
    pub(super) fn approval_gate(&self, op: &str, args: &Value, m: &MachineState) -> Gate {
        let goes_on = matches!(op, "job_resume" | "cycle_start" | "toolchange_continue");
        if !goes_on {
            return match self.agent_move(op, args) {
                Some(mv) => self.move_gate(m, mv),
                None if op == "settings_set" => gate::machine_free_any_units(m),
                None => gate::machine_free(m),
            };
        }
        match self.go_on(m) {
            GoOn::ToolChange(g) if op == "toolchange_continue" => g,
            // A plain resume here would skip the helper, and with it the code after the change.
            GoOn::ToolChange(_) => Gate::closed(TC_AGENT_CONTINUE),
            GoOn::Job(g) | GoOn::Cycle(g) if op != "toolchange_continue" => g,
            GoOn::Skip { line, .. } => Gate::closed(format!("Line {line} was rejected. Deny this request, then answer the skip question in the program card")),
            GoOn::Job(_) | GoOn::Cycle(_) | GoOn::Nothing => gate::machine_free(m),
        }
    }

    /// The one resume function behind every resume button and key. Makes
    /// the single call that goes on – or, after a rejected line, opens the
    /// two-step skip question instead of resuming. Returns whether
    /// something happened.
    pub(super) fn resume(&mut self, m: &MachineState) -> bool {
        match self.go_on(m) {
            GoOn::ToolChange(g) if g.allowed() => self.continue_job(),
            GoOn::Job(g) if g.allowed() => self.be.call("job_resume", json!({})),
            GoOn::Cycle(g) if g.allowed() => self.be.call("cycle_start", json!({})),
            GoOn::Skip { line, gate } if gate.allowed() => self.ask_skip(line),
            _ => return false,
        }
        true
    }

    /// Opens the "Skip line N?" question in the program card (the first of
    /// the two steps), and says where it is when it was opened from
    /// elsewhere.
    pub(super) fn ask_skip(&mut self, line: usize) {
        if self.skip_ask != Some(line) {
            self.skip_ask = Some(line);
            self.be.shared.lock().unwrap().toast(format!("Line {line} was rejected. To leave it out, answer \"Yes, skip it\" in the program card."), false);
        }
    }

    /// The second step of skipping a rejected line: resumes without it,
    /// if the job is still paused on that error and may go on.
    pub(super) fn skip_line(&mut self, m: &MachineState) {
        let asked = self.skip_ask.take();
        if let GoOn::Skip { gate, line } = self.go_on(m) {
            if asked != Some(line) {
                // The answer was for another rejected line.
                return;
            }
            if gate.allowed() {
                self.be.call("job_resume", json!({}));
            } else {
                self.be.shared.lock().unwrap().toast(gate.reason(), true);
            }
        }
    }

    /// Zeroes Z here through the helper (`G10 L20 P0 Z0`), which marks its
    /// Set Z step done – for the card's paper method and for Zero Z and
    /// Set 0 Z on Control at a tool change. No Undo: putting the old offset
    /// back would leave the step marked done (code H2).
    pub(super) fn tc_zero_here(&mut self) {
        self.offsets_changed_here();
        self.be.call_then("toolchange_step", json!({ "step": "zero_here" }), None, Some(refresh));
    }

    /// Probes the work surface through the helper (Z = the plate's
    /// thickness), which marks its Set Z step done – for the card and, with
    /// `say_done` (it is out of the card's sight), the Probe tab's Z
    /// routine at a tool change.
    pub(super) fn tc_probe_plate(&mut self, say_done: bool) {
        self.offsets_changed_here();
        let args = json!({ "step": "probe_plate" });
        if say_done {
            self.be.call_then("toolchange_step", args, None, Some(|s: &mut Shared, v: &Value| {
                refresh(s, v);
                s.toast_ok(TC_PROBED.to_string());
            }));
        } else {
            self.be.call_then("toolchange_step", args, None, Some(refresh));
        }
    }

    /// Leaves the tool change and lets the job go on.
    pub(super) fn continue_job(&self) {
        self.be.call_then("toolchange_continue", json!({}), None, Some(refresh));
    }

    /// The tool change as a focused floating card in the free view column,
    /// never over the view toolbar, the alert banner or any card: progress
    /// dots, the current step with one main button, Redo, a small Z jog,
    /// then Continue job and Stop job pinned at its foot. The card never
    /// grows past the free region (in the stacked layout: down to the
    /// machine card); the steps scroll instead. "Hide steps" folds it into a
    /// line in the program card. Its rect goes to `tc_rect`, so the pop-ups
    /// stack clear of it.
    pub(super) fn toolchange_card(&mut self, ctx: &egui::Context, m: &MachineState) {
        let Some(PauseReason::ToolChange { tool, line }) = m.job.pause_reason.clone().filter(|_| gate::tool_change_pause(m)) else {
            self.tc_force_ask = None;
            self.tc_z_ask = None;
            return;
        };
        if self.tc_small {
            return;
        }
        let region = self.tc_region_under_banner();
        if !region.is_positive() {
            return;
        }
        let w = TC_CARD_W.min(region.width());
        // Anchored by its top edge: when a step adds a line the card grows
        // downwards, and the buttons above do not jump under the pointer.
        let top = region.min.y.max((self.rects.view.center().y - TC_EST_H / 2.0).min(region.max.y - TC_EST_H));
        let max_h = region.max.y - top;
        // Shorter than a typical card (the stacked layout): the steps would
        // scroll the current step's title and button under the foot, so
        // they are pinned above it. Decided by the region, not by measured
        // content, so the layout cannot flip between frames.
        let short = max_h < TC_EST_H;
        let at = egui::pos2(region.center().x, top);
        let area = egui::Area::new(egui::Id::unique("toolchange_card")).fixed_pos(at).pivot(egui::Align2::CENTER_TOP).order(egui::Order::Middle).accessible_name("Tool change card");
        area.show(ctx, |ui| {
            let pad = space::L;
            let frame = card_frame().shadow(elevation::e3()).stroke(egui::Stroke::new(1.5, T.warn)).inner_margin(egui::Margin::same(pad as i8));
            let r = frame.show(ui, |ui| {
                // A region lower than the padding (the stacked Shop floor
                // layout under a banner) leaves the steps no room, never a
                // negative one: the pinned step and foot still show.
                ui.set_width((w - 2.0 * pad).max(0.0));
                ui.set_max_height((max_h - 2.0 * pad).max(0.0));
                self.toolchange_body(ui, m, tool, line, short);
            });
            let rect = r.response.rect;
            self.tc_rect = rect;
            ui.ctx().accesskit_node_builder(ui.unique_id(), |n| {
                n.set_bounds(egui::accesskit::Rect { x0: rect.min.x.into(), y0: rect.min.y.into(), x1: rect.max.x.into(), y1: rect.max.y.into() });
            });
        });
    }

    /// `tc_region`, but when a banner leaves the card less than its least
    /// height it may go up under the banner (never over the view toolbar),
    /// so the pinned step and the foot stay on screen.
    fn tc_region_under_banner(&self) -> egui::Rect {
        let region = self.tc_region();
        let least = TC_LEAST_H.max(self.tc_foot_h + 2.0 * space::L);
        if region.height() >= least {
            return region;
        }
        let above_banner = (self.rects.view.min.y + space::M).max(self.toolbar_rect.max.y + space::M);
        let top = (region.max.y - least).max(above_banner).min(region.min.y);
        egui::Rect::from_min_max(egui::pos2(region.min.x, top), region.max)
    }

    /// Where the tool-change card may go: the free view column, below the
    /// view toolbar and the banner, above the docked console (wide) or the
    /// machine card (stacked). The toolbar and banner rects are last
    /// frame's (they are drawn after the card); NOTHING rects have a max.y
    /// of −∞ and drop out of the max.
    pub(super) fn tc_region(&self) -> egui::Rect {
        let r = &self.rects;
        let g = crate::theme::layout::current().gutter;
        let (left, right) = self.view_column();
        let top = [r.view.min.y + space::M, self.toolbar_rect.max.y + space::M, self.banner_rect.max.y + g].into_iter().fold(f32::MIN, f32::max);
        let below = if self.narrow { r.machine } else { r.console };
        let bottom = if below.is_positive() { below.min.y - g } else { r.status_bar.min.y - g };
        egui::Rect::from_min_max(egui::pos2(left + space::M, top), egui::pos2(right - space::M, bottom))
    }

    /// The card's content: the steps scroll when the card is short; the
    /// job's actions stay pinned at the foot. On a `short` card the current
    /// step's title and button are pinned too, just above the foot, so the
    /// one thing to do now is never scrolled out of sight.
    fn toolchange_body(&mut self, ui: &mut egui::Ui, m: &MachineState, tool: u32, line: usize, short: bool) {
        let foot_h = self.tc_foot_h;
        let steps_h = (ui.max_rect().height() - foot_h).max(0.0);
        // No least height: on a short card (the stacked layout) the foot
        // keeps its room and the steps scroll, down to nothing.
        egui::ScrollArea::vertical().id_salt("tc_steps").max_height(steps_h).min_scrolled_height(0.0).auto_shrink([false, true]).show(ui, |ui| {
            self.toolchange_steps(ui, m, tool, line, short);
        });
        // The pinned part (step and foot) is measured as one, so the steps
        // give up the room it takes.
        let start = ui.cursor().min.y;
        let pinned = short && self.tc_pinned_step(ui, m, tool);
        self.toolchange_foot(ui, m, pinned);
        let foot_h = ui.min_rect().max.y - start + ui.spacing().item_spacing.y;
        if (foot_h - self.tc_foot_h).abs() > 0.5 {
            // The foot grew or shrank (a question opened, Set Z moved in):
            // lay the card out again before it is shown, so it never spills
            // past its region and no button moves under the pointer.
            ui.ctx().request_discard("tool-change card foot changed height");
        }
        self.tc_foot_h = foot_h;
    }

    /// The current step's title on a line of its own, then its buttons,
    /// pinned above the foot of a short card (see `toolchange_body`).
    /// Always these two rows, so when Stop spindle goes away "I changed the
    /// tool" stays where it was. Returns whether a step is shown (none is
    /// left, or the helper's state is not known yet).
    fn tc_pinned_step(&mut self, ui: &mut egui::Ui, m: &MachineState, tool: u32) -> bool {
        let t = self.tc_status(m).unwrap_or(json!({}));
        let (steps, done) = (names(&t, "steps"), names(&t, "done"));
        let Some(k) = steps.iter().position(|s| !done.contains(s)) else { return false };
        let step_gate = if self.tc_step_busy() { Gate::closed(TC_STEP_BUSY) } else { gate::controller_idle(m) };
        tc_step_title(ui, &steps[k], k, steps.len(), tool, true);
        if steps[k] == "set_z" {
            // The foot's compact Set Z row: both buttons fit one row.
            self.tc_set_z_actions(ui, m, &step_gate, true);
        } else {
            self.tc_step_row(ui, m, &steps[k], tool, &step_gate, true);
        }
        true
    }

    /// The buttons of step `s` in a row – or, once its probe button was
    /// clicked, the probe-start step in their place.
    fn tc_step_row(&mut self, ui: &mut egui::Ui, m: &MachineState, s: &str, tool: u32, step_gate: &Gate, compact: bool) {
        if step_probes(s) && self.probe_start_open(&tc_probe_at(s, false)) {
            let g = self.tc_main_gate(m, s, step_gate);
            if self.probe_start_step(ui, m, &g, self.tc_checklist(m, s)) {
                self.tc_run_step(s);
            }
            return;
        }
        ui.horizontal_wrapped(|ui| self.tc_step_actions(ui, m, s, tool, step_gate, compact));
    }

    /// Whether the main button of step `s` may act now: the step gate, the
    /// spindle at the change step, the plate's own gate at Set Z.
    fn tc_main_gate(&self, m: &MachineState, s: &str, step_gate: &Gate) -> Gate {
        if !step_gate.allowed() {
            step_gate.clone()
        } else if s == "change" && self.spindle_on(m) {
            Gate::closed(SPINDLE_ON)
        } else if s == "set_z" {
            self.tc_plate_gate(m)
        } else {
            Gate::open()
        }
    }

    /// Sends helper step `s` (its operation, see `step_op`).
    fn tc_run_step(&mut self, s: &str) {
        self.offsets_changed_here();
        self.be.call_then("toolchange_step", json!({ "step": step_op(s) }), None, Some(refresh));
    }

    /// The buttons of step `s`: its main action (or the first-tool choice),
    /// Stop spindle while the spindle keeps the change step shut, and the
    /// zero by hand at Set Z, laid out in the caller's row. `compact` (the
    /// pinned row of a short card) uses the regular button size.
    fn tc_step_actions(&mut self, ui: &mut egui::Ui, m: &MachineState, s: &str, tool: u32, step_gate: &Gate, compact: bool) {
        let (_, _, button) = step_text(s, tool);
        let can_step = step_gate.allowed();
        let hands_in = s == "change" && self.spindle_on(m);
        let h = if compact { crate::theme::layout::current().motion_h } else { TC_MAIN_H };
        let main_btn = |ui: &mut egui::Ui, text: &str, enabled: bool| {
            if compact { ui_kit::tone_btn(ui, text, Tone::Primary, enabled) } else { ui_kit::tone_btn_sized(ui, text, Tone::Primary, enabled, vec2(0.0, h)) }
        };
        if s == "choose" {
            for (b, step) in [("Measure both tools", "choose_full"), ("Only the new tool's length", "choose_probe_only")] {
                if step_gate.explain(main_btn(ui, b, can_step)).clicked() {
                    self.be.call_then("toolchange_step", json!({ "step": step }), None, Some(refresh));
                }
            }
        } else {
            let main = self.tc_main_gate(m, s, step_gate);
            if main.explain(main_btn(ui, button, main.allowed())).clicked() {
                if step_probes(s) {
                    self.open_probe_start(tc_probe_at(s, false));
                } else {
                    self.tc_run_step(s);
                }
            }
            if hands_in {
                self.tc_stop_spindle(ui, m, h);
            }
            if s == "set_z" && step_gate.explain(ui_kit::btn_sm(ui, ZERO_HERE, can_step)).clicked() {
                self.tc_zero_here();
            }
        }
    }

    /// The scrolling part of the card: the header, the step dots, the
    /// current step (on a `short` card only its text: the title and the
    /// buttons are pinned, see `tc_pinned_step`), Redo and the Z jog.
    fn toolchange_steps(&mut self, ui: &mut egui::Ui, m: &MachineState, tool: u32, line: usize, short: bool) {
        let t = self.tc_status(m).unwrap_or(json!({}));
        let (steps, done) = (names(&t, "steps"), names(&t, "done"));
        // The steps move the machine (or set Z): only while it is idle and
        // no step is still running.
        let step_gate = if self.tc_step_busy() { Gate::closed(TC_STEP_BUSY) } else { gate::controller_idle(m) };
        ui.horizontal(|ui| {
            let h = ui.label(RichText::new(format!("Tool change · T{tool} · line {line}")).text_style(ty::title()).color(T.warn));
            ui_kit::a11y::heading_named(&h, 2, &format!("Tool change · T{tool} · line {line}"));
            right_aligned(ui, "tc_header", |ui| {
                if ui_kit::tip(ui_kit::btn_sm(ui, "Hide steps", true), "Fold the steps into the program card").clicked() {
                    self.tc_small = true;
                }
            });
        });
        // The next step to do is the first one not done.
        let next = steps.iter().position(|s| !done.contains(s));
        if !steps.is_empty() {
            self.step_dots(ui, steps.len(), &steps, &done, next);
        }
        // Hands go into the machine at the change: never while the spindle
        // turns (Pause and Run code do not stop it themselves).
        let spinning = self.spindle_on(m);
        if let Some(k) = next {
            let s = steps[k].clone();
            let (_, detail, _) = step_text(&s, tool);
            ui.add_space(space::S);
            if !short {
                tc_step_title(ui, &s, k, steps.len(), tool, false);
            }
            if s == "change" && spinning {
                let r = ui.label(RichText::new(format!("! The spindle is on. Stop it before you put in tool T{tool}.")).color(T.err));
                ui_kit::a11y::live(&r, true);
            } else {
                ui.label(detail);
            }
            if !short {
                ui.add_space(space::XS);
                self.tc_step_row(ui, m, &s, tool, &step_gate, false);
            }
        } else if !steps.is_empty() {
            ui.add_space(space::S);
            if goes_back(&self.tc_strategy(&t)) {
                ui_kit::done_line(ui, "All steps done.", egui::TextStyle::Body);
            } else {
                // Pause and Run code: the change is done, Z is not yet.
                ui_kit::done_line(ui, "Tool changed.", egui::TextStyle::Body);
                self.tc_set_z_block(ui, m, &t, &step_gate);
            }
        }
        // Do the step before again (a measurement that went wrong).
        let prev = match next {
            Some(k) => k.checked_sub(1),
            None => steps.len().checked_sub(1),
        };
        if let Some(p) = prev.filter(|p| steps[*p] != "choose") {
            let step = steps[p].clone();
            let redo = tc_probe_at(&step, true);
            // The step's own gate: Set Z again probes the plate, which
            // waits like the step's own button (`tc_plate_gate`).
            let again = self.tc_main_gate(m, &step, &step_gate);
            if step_probes(&step) && self.probe_start_open(&redo) {
                // A measurement done again probes again: the same start step.
                if self.probe_start_step(ui, m, &again, self.tc_checklist(m, &step)) {
                    self.tc_run_step(&step);
                }
            } else {
                let (title, _, _) = step_text(&step, tool);
                let r = ui_kit::btn_sm(ui, "Redo previous step", again.allowed());
                let r = if again.allowed() { ui_kit::tip(r, format!("Do \"{title}\" again")) } else { again.explain(r) };
                if r.clicked() {
                    if step_probes(&step) {
                        self.open_probe_start(redo);
                    } else {
                        self.tc_run_step(&step);
                    }
                }
            }
        }
        self.tc_mini_jog(ui, m);
    }

    /// Stop spindle (M5) in the card, for the change step.
    fn tc_stop_spindle(&mut self, ui: &mut egui::Ui, m: &MachineState, h: f32) {
        let connected = m.connection.state == xsender_core::state::ConnState::Connected;
        let size = vec2(TC_STOP_SPINDLE_W, h);
        let r = super::control::outline_btn(ui, Some(crate::ui_kit::icons::Icon::Stop), "Stop spindle", "Stop spindle", T.err, size, connected);
        if ui_kit::tip(r, "Spindle off (M5)").clicked() {
            self.be.call("spindle", json!({ "state": "off" }));
        }
    }

    /// Pause and Run code do not set Z for the new tool: after the change
    /// the card offers the plate (when it is safe, see `tc_plate_gate`) and
    /// a zero by hand. Both set only Z. While Z is still to be set their
    /// buttons sit in the pinned foot instead (`toolchange_foot`), so a
    /// short card never scrolls them out of sight (UX M-2).
    fn tc_set_z_block(&mut self, ui: &mut egui::Ui, m: &MachineState, t: &Value, step_gate: &Gate) {
        ui.add_space(space::S);
        let h = ui.label(RichText::new("Set Z for the new tool").text_style(ty::title()));
        ui_kit::a11y::heading_named(&h, 3, "Set Z for the new tool");
        if self.tc_z_left(t) {
            // These buttons, Zero Z and Set 0 Z on Control and the Probe
            // tab's Z routine all go through the helper, which ticks the step.
            ui.label("The job does not do this for you. Probe the work surface with the touch plate, or zero Z by hand – the buttons are at the foot of this card.");
        } else {
            ui_kit::done_line(ui, "Z is set for the new tool.", egui::TextStyle::Body);
            self.tc_set_z_actions(ui, m, step_gate, false);
        }
    }

    /// "Probe the work surface" and "Zero Z here (paper method)", and why
    /// the plate is off when it is. `compact` (the foot) uses the regular
    /// label size, so both fit one row of the narrowest card.
    fn tc_set_z_actions(&mut self, ui: &mut egui::Ui, m: &MachineState, step_gate: &Gate, compact: bool) {
        let plate = if step_gate.allowed() { self.tc_plate_gate(m) } else { step_gate.clone() };
        let at = tc_probe_at("set_z", false);
        if self.probe_start_open(&at) {
            if self.probe_start_step(ui, m, &plate, self.tc_checklist(m, "set_z")) {
                self.tc_probe_plate(false);
            }
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let probe = if compact {
                ui_kit::tone_btn(ui, "Probe the work surface", Tone::Primary, plate.allowed())
            } else {
                ui_kit::tone_btn_sized(ui, "Probe the work surface", Tone::Primary, plate.allowed(), vec2(0.0, TC_MAIN_H))
            };
            if plate.explain(probe).clicked() {
                self.open_probe_start(at);
            }
            // Compact, the button shows "Zero Z here"; its name keeps the
            // method, and starts with the visible words (WCAG 2.5.3).
            let zero = ui_kit::btn_sm(ui, if compact { "Zero Z here" } else { ZERO_HERE }, step_gate.allowed());
            let zero = if compact {
                zero.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, step_gate.allowed(), ZERO_HERE));
                if step_gate.allowed() { ui_kit::tip(zero, PAPER_METHOD) } else { zero }
            } else {
                zero
            };
            if step_gate.explain(zero).clicked() {
                self.tc_zero_here();
            }
        });
        if step_gate.allowed() && !plate.allowed() {
            ui_kit::off_line(ui, "The plate is off", plate.reason());
        }
    }

    /// Continue job, the skip questions and Stop job – and, while Z is
    /// still to be set, the Set Z buttons above them. While the helper's
    /// state is not known it says so, and nothing about what Continue does.
    /// `pinned`: the current step is pinned just above (a short card).
    fn toolchange_foot(&mut self, ui: &mut egui::Ui, m: &MachineState, pinned: bool) {
        let known = self.tc_status(m);
        let t = known.clone().unwrap_or(json!({}));
        let steps = names(&t, "steps");
        let step_gate = if self.tc_step_busy() { Gate::closed(TC_STEP_BUSY) } else { gate::controller_idle(m) };
        let (go, why) = self.tc_continue_why(m);
        ui.separator();
        let ready = gate::tc_ready(&t).allowed();
        let steps_left = !steps.is_empty() && !ready;
        let z_left = known.is_some() && ready && self.tc_z_left(&t);
        let key = match m.job.pause_reason {
            Some(PauseReason::ToolChange { tool, line }) => Some((tool, line)),
            _ => None,
        };
        let force_asked = steps_left && self.tc_force_ask.is_some() && self.tc_force_ask == key;
        let z_asked = !steps_left && z_left && self.tc_z_ask.is_some() && self.tc_z_ask == key;
        if force_asked {
            // Not while a step still runs: a forced continue would move off
            // while a probe is moving.
            if self.tc_question(ui, "Z may be wrong for the new tool.", "Go on anyway", &step_gate) {
                self.tc_force_ask = None;
                self.be.call_then("toolchange_continue", json!({ "force": true }), None, Some(refresh));
            }
        } else if z_asked {
            // Pause and Run code: going on without setting Z is a
            // deliberate second step, like "Skip the steps…". Z is the only
            // check it passes over.
            let g = if why == Some(TcBlock::ZNotSet) { step_gate.clone() } else { go.clone() };
            if self.tc_question(ui, "Only if the new tool cuts at the old tool's Z.", "Z is unchanged – go on", &g) {
                self.tc_z_ask = None;
                self.continue_job();
            }
        } else {
            if z_left {
                self.tc_set_z_actions(ui, m, &step_gate, true);
            }
            // On a short card the pinned step right above is what is left
            // to do; "Finish the steps above…" would only take its room.
            if !(pinned && steps_left) {
                self.tc_continue_note(ui, known.as_ref(), steps_left, z_left);
            }
            // One row (not wrapped), so Stop job sits at its right end, well
            // away from the quiet links (plan F4), without a row of their own:
            // a short card has no height to spare.
            ui.horizontal(|ui| {
                let r = ui_kit::tone_btn(ui, "Continue job", Tone::Ok, go.allowed());
                if go.explain(r).clicked() {
                    self.continue_job();
                }
                // The first of the two steps past the steps or past Set Z.
                if steps_left && quiet_link(ui, "Skip the steps…").clicked() {
                    self.tc_force_ask = key;
                    self.tc_ask_focus = true;
                }
                if z_left && quiet_link(ui, "Z is unchanged…").clicked() {
                    self.tc_z_ask = key;
                    self.tc_ask_focus = true;
                }
                self.tc_stop_job(ui);
            });
        }
        // Why Continue is off, readable without hover, unless the lines
        // above already say it: the checking line, "Finish the steps…" (or
        // the pinned step) or "Set Z for the new tool first." (UX-V1, VD
        // L-3, code M3).
        let said = matches!(why, Some(TcBlock::Checking | TcBlock::Steps | TcBlock::ZNotSet));
        if !go.allowed() && !said {
            ui_kit::off_line(ui, "Continue is off", go.reason());
        }
    }

    /// What Continue does for this strategy, or the checking line while
    /// the helper's state is not known (then it promises nothing).
    fn tc_continue_note(&self, ui: &mut egui::Ui, known: Option<&Value>, steps_left: bool, z_left: bool) {
        let Some(t) = known else {
            ui.horizontal(|ui| {
                ui.spinner();
                let r = ui.label(RichText::new(TC_CHECKING).text_style(egui::TextStyle::Small));
                ui_kit::a11y::live(&r, false);
            });
            return;
        };
        let set_z = if z_left { " Set Z for the new tool first." } else { "" };
        let next = match self.tc_strategy(t).as_str() {
            _ if steps_left => "Finish the steps above before the job goes on.".to_string(),
            s if goes_back(s) => "The job goes back to where it stopped and goes on.".to_string(),
            "code" => format!("Your after-change code runs, then the job goes on from where the tool is then, with the spindle as it is.{set_z}"),
            _ => format!("The job goes on from where the tool is now, with the spindle as it is now.{set_z}"),
        };
        ui.label(RichText::new(next).text_style(egui::TextStyle::Small).color(T.dim));
    }

    /// Stop job at the right end of the foot's row, in the same place with
    /// and without a second-step question open.
    fn tc_stop_job(&mut self, ui: &mut egui::Ui) {
        right_aligned(ui, "tc_stop_job", |ui| {
            if ui_kit::tone_btn(ui, "Stop job", Tone::Danger, true).clicked() {
                self.be.call("job_stop", json!({}));
            }
        });
    }

    /// The second step of a way on past the card's checks, in place of the
    /// foot's usual rows: the caution on a line of its own, then Cancel –
    /// first, where the button that opened the question was, and focused
    /// when the question opens – the confirm in the warn tone, and Stop
    /// job (UX L-2, VD N-M1). Returns whether the confirm was clicked.
    fn tc_question(&mut self, ui: &mut egui::Ui, caution: &str, confirm: &str, g: &Gate) -> bool {
        let r = ui.label(RichText::new(caution).text_style(egui::TextStyle::Small).color(T.err));
        ui_kit::a11y::live(&r, false);
        let mut yes = false;
        ui.horizontal(|ui| {
            let cancel = ui_kit::btn_sm(ui, "Cancel", true);
            if std::mem::take(&mut self.tc_ask_focus) {
                cancel.request_focus();
            }
            if cancel.clicked() {
                self.tc_force_ask = None;
                self.tc_z_ask = None;
            }
            yes = g.explain(ui_kit::tone_btn(ui, confirm, Tone::Warn, g.allowed())).clicked();
            self.tc_stop_job(ui);
        });
        yes
    }

    /// One dot per step: filled when done, ringed for the current one.
    fn step_dots(&self, ui: &mut egui::Ui, n: usize, steps: &[String], done: &[String], next: Option<usize>) {
        let d = TC_DOT;
        let gap = space::S;
        let (rect, r) = ui.allocate_exact_size(vec2(n as f32 * (d + gap), d + space::XS), egui::Sense::hover());
        let p = ui.painter();
        for (i, s) in steps.iter().enumerate() {
            let c = egui::pos2(rect.min.x + d / 2.0 + i as f32 * (d + gap), rect.center().y);
            if done.contains(s) {
                p.circle_filled(c, d / 2.0, T.ok);
            } else if next == Some(i) {
                p.circle(c, d / 2.0 - 1.0, T.accent_soft, egui::Stroke::new(2.0, T.accent));
            } else {
                p.circle_stroke(c, d / 2.0 - 1.0, egui::Stroke::new(1.5, T.dim));
            }
        }
        let summary = format!("{} of {n} steps done", done.iter().filter(|s| steps.contains(s)).count());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, true, &summary));
    }

    /// Z+ and Z− by the current Z step, to clear the bit or reach the plate.
    fn tc_mini_jog(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let g = gate::can_jog(m);
        let step = self.z_step;
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Jog").text_style(egui::TextStyle::Small).color(T.dim));
            for (text, name, dir) in [("Z+", "Raise Z", 1.0), ("Z−", "Lower Z", -1.0)] {
                let r = ui_kit::motion_btn(ui, text, g.allowed());
                let label = format!("{name} {step} mm");
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, g.allowed(), &label));
                if g.explain(r).clicked() {
                    self.jog_step([0.0, 0.0, dir, 0.0]);
                }
            }
            ui.label(RichText::new(format!("{step} mm per click (the Z step on Control)")).text_style(egui::TextStyle::Small).color(T.dim));
        });
    }

    /// "Measure tool length now": it probes the fixed tool sensor, so it
    /// opens the same "Before probing" step as every other probe button
    /// (owner decision 2026-12-16), and measures from there.
    fn measure_tool_length_now(&mut self, ui: &mut egui::Ui, m: Option<&MachineState>) {
        const TEXT: &str = "Measure tool length now";
        let Some(m) = m else {
            super::control::gated_btn(ui, TEXT, &Gate::closed("Connect a machine first"));
            return;
        };
        // The sensor is a machine position: homing and a trusted position.
        let go = self.move_gate(m, Move::MachinePosition);
        if self.probe_button(ui, m, ProbeAt::ToolLength, &go, &SENSOR_CHECKLIST, |ui| super::control::gated_btn(ui, TEXT, &go)) {
            self.be.call_toast("tool_length_probe", json!({}), "Tool length measured");
        }
    }

    pub(super) fn toolchange_settings(&mut self, ui: &mut egui::Ui, c: &Value, m: Option<&MachineState>) {
        let tc = &c["toolchange"];
        let strategy = tc["strategy"].as_str().unwrap_or("pause").to_string();
        let set = |me: &mut App, patch: Value| me.cfg_set(json!({ "toolchange": patch }));
        self.settings_group(ui, "Tool changes (M6)", |me, ui| {
            if me.row_shown(ui, "When a program changes tools (M6)") {
                if !me.searching() {
                    ui_kit::help(ui, "When a program changes tools (M6):");
                }
                ui.horizontal_wrapped(|ui| {
                    for (v, t) in super::TC_STRATEGIES {
                        if ui_kit::choice(ui, strategy == v, t).clicked() {
                            set(me, json!({ "strategy": v }));
                        }
                    }
                });
                let help = match strategy.as_str() {
                    "ignore" => "M6 is left out and the job goes on.",
                    "pause" => "The job waits. Change the tool and set Z yourself.",
                    "standard" => "The job waits. After the change, probe the work surface with the touch plate.",
                    "flexible" => "Measure the old tool on a plate kept off the work, change, measure the new one. Z keeps the same depth.",
                    "fixed_sensor" => "Like flexible, on a tool sensor at a fixed place.",
                    _ => "Your G-code runs before and after the change.",
                };
                ui_kit::help(ui, help);
            }
            let flags = |me: &mut App, ui: &mut egui::Ui, key: &str, text: &str| {
                let mut on = tc[key].as_bool().unwrap_or(false);
                if me.row_shown(ui, text) && ui.checkbox(&mut on, text).changed() {
                    set(me, json!({ key: on }));
                }
            };
            flags(me, ui, "passthrough", "Also send M6 to the controller as it is");
            if matches!(strategy.as_str(), "pause" | "code") {
                flags(me, ui, "skip_dialog", "Do not wait for me (pause: no message; code: run both parts at once)");
            }
        });
        let in_inches = m.is_some_and(xsender_core::safety::reports_inches);
        let here = m.filter(|m| xsender_core::safety::positions_in_mm(m)).map(|m| m.status.mpos);
        let pos_row = |me: &mut App, ui: &mut egui::Ui, key: &str, label: &str| {
            if !me.row_shown(ui, label) {
                return;
            }
            let p: [f64; 3] = serde_json::from_value(tc[key].clone()).unwrap_or([0.0; 3]);
            // Wrapped: the button goes under the position when the row is
            // short of room, never past the card's edge.
            super::prefs::field(ui, label, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("X{:.1} Y{:.1} Z{:.1}", p[0], p[1], p[2])).text_style(crate::theme::ty::mono_small()));
                    let r = ui_kit::btn_sm(ui, "Use current position", here.is_some());
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, here.is_some(), format!("Use current position for {label}")));
                    if r.clicked()
                        && let Some(h) = here
                    {
                        set(me, json!({ key: h }));
                    }
                });
            });
        };
        if strategy == "fixed_sensor" {
            self.settings_group(ui, "Tool sensor", |me, ui| {
                pos_row(me, ui, "sensor_position", "Sensor (machine)");
                let first = tc["first_tool"].as_str().unwrap_or("full_wizard").to_string();
                if me.row_shown(ui, "First tool in a job") {
                    super::prefs::field(ui, "First tool in a job", |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for (v, t) in [("full_wizard", "Measure both"), ("probe_only", "Only measure length"), ("prompt", "Ask me")] {
                                if ui_kit::choice(ui, first == v, t).clicked() {
                                    set(me, json!({ "first_tool": v }));
                                }
                            }
                        });
                    });
                }
                let mut manual = tc["move_to_manual"].as_bool().unwrap_or(false);
                if me.row_shown(ui, "Offer a move to a handy change spot") && ui.checkbox(&mut manual, "Offer a move to a handy change spot").changed() {
                    set(me, json!({ "move_to_manual": manual }));
                }
                if manual {
                    pos_row(me, ui, "manual_position", "Change spot (machine)");
                }
                if me.row_shown(ui, "Measure tool length now") {
                    me.measure_tool_length_now(ui, m);
                }
                if in_inches {
                    ui_kit::off_line(ui, "\"Use current position\" is off", super::REPORTS_INCHES);
                } else if m.is_some_and(|m| m.units_changed) {
                    ui_kit::off_line(ui, "\"Use current position\" is off", super::UNITS_CHANGED);
                }
            });
        }
        if strategy == "code" {
            self.settings_group(ui, "Tool-change code", |me, ui| {
                for (key, label) in [("pre_code", "Before the change"), ("post_code", "After the change")] {
                    if !me.row_shown(ui, label) {
                        continue;
                    }
                    let buf = me.tc_code.entry(key.to_string()).or_insert_with(|| tc[key].as_str().unwrap_or("").to_string());
                    let l = ui.label(label);
                    let r = ui.add(egui::TextEdit::multiline(buf).code_editor().desired_rows(2).desired_width(f32::INFINITY)).labelled_by(l.id);
                    if r.lost_focus() {
                        let v = buf.clone();
                        set(me, json!({ key: v }));
                    }
                }
            });
        }
    }
}
