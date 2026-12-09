//! Tool change helper (step by step) and the tool change settings.

use super::control::right_aligned;
use super::gate::{self, Gate};
use super::App;
use crate::backend::Shared;
use crate::theme::{card_frame, elevation, space, ty, Tone, T};
use crate::ui_kit;
use egui::{vec2, RichText};
use serde_json::{json, Value};
use xsender_core::state::{JobState, MachineState, PauseReason};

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

/// The helper operation for a step ("set_z" probes the plate).
fn step_op(step: &str) -> &str {
    if step == "set_z" { "probe_plate" } else { step }
}

/// The re-zero strategies: on Continue the daemon lifts, goes back to
/// where the job stopped, restarts the spindle and puts the units back.
/// Pause and Run code go on from where the tool is, as the program left
/// the spindle and the units.
pub(super) fn goes_back(strategy: &str) -> bool {
    matches!(strategy, "standard" | "flexible" | "fixed_sensor")
}

/// Why the plate cannot be used at this tool change: the job works in
/// inches, probing switches the controller to mm, and with Pause or Run
/// code nothing puts inches back before the job goes on.
pub(super) const INCH_PROBE: &str = "Inch job – probing would leave it in mm. Zero Z by hand";
/// The same for a job in relative mode (G91): probing ends in G90.
pub(super) const RELATIVE_PROBE: &str = "Relative-mode job (G91) – probing would leave it in G90. Zero Z by hand";
/// Why "I changed the tool" waits.
pub(super) const SPINDLE_ON: &str = "Stop the spindle first";
/// Why the probe, zero and step buttons wait: a helper step (or Continue)
/// sends several commands in a row, and the controller can read Idle
/// between them.
pub(super) const TC_STEP_BUSY: &str = "Wait for the tool-change step to finish";
/// Why Continue waits with Pause or Run code until Z is set.
pub(super) const Z_NOT_SET: &str = "Set Z for the new tool first, or confirm in the tool-change card that Z is unchanged";
/// What the card says while the helper's state is not known yet.
pub(super) const TC_CHECKING: &str = "Checking the tool-change steps…";

/// The spindle (or laser) is on, as the controller reports it: the `A:`
/// field (S or C). The rpm in `FS:` is not used: grblHAL reports 0 there
/// when the spindle is off (`report.c`), but without the `FS:` field
/// (`$10`, or a spindle without speed control, which reports `F:` only) the
/// last rpm stays in the snapshot, and "I changed the tool" would stay off
/// for good.
pub(super) fn spindle_on(m: &MachineState) -> bool {
    let a = &m.status.accessories;
    a.spindle_cw || a.spindle_ccw
}

/// The helper's list under `key` ("steps" or "done").
fn names(t: &Value, key: &str) -> Vec<String> {
    serde_json::from_value(t[key].clone()).unwrap_or_default()
}

fn refresh(s: &mut Shared, _: &Value) {
    s.slots.remove("tc");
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
            self.be.shared.lock().unwrap().slots.remove("tc");
        }
        let Some((tool, line)) = key else { return };
        let fresh = self.be.shared.lock().unwrap().slots.get("tc").is_some_and(|t| tc_matches(t, tool, line));
        let waiting = self.tc_fetched.is_some_and(|t| t.elapsed() < TC_REFETCH);
        if !fresh && !waiting && !self.be.busy("toolchange_status") && !self.be.busy("toolchange_step") {
            self.tc_fetched = Some(std::time::Instant::now());
            self.be.fetch("tc", "toolchange_status", json!({}));
        }
        if !fresh {
            ctx.request_repaint_after(TC_REFETCH);
        }
    }

    /// The tool-change helper's state for the current pause, or `None`
    /// while it is not known (see `sync_toolchange`).
    fn tc_status(&self, m: &MachineState) -> Option<Value> {
        let Some(PauseReason::ToolChange { tool, line }) = m.job.pause_reason.as_ref().filter(|_| gate::tool_change_pause(m)) else { return None };
        self.be.shared.lock().unwrap().slots.get("tc").filter(|t| tc_matches(t, *tool, *line)).cloned()
    }

    /// A helper step or Continue is still being sent.
    pub(super) fn tc_step_busy(&self) -> bool {
        self.be.busy("toolchange_step") || self.be.busy("toolchange_continue")
    }

    /// Whether the job may go on from the tool change: the helper's steps
    /// are done, Z is set for the new tool (with Pause or Run code, which
    /// do not set it themselves, see `tc_z_left`) and nothing is still being
    /// sent. Until the helper's state is known the answer is no.
    pub(super) fn tc_gate(&self, m: &MachineState) -> Gate {
        if self.tc_step_busy() {
            return Gate::closed(TC_STEP_BUSY);
        }
        match self.tc_status(m) {
            Some(t) => {
                let g = gate::tc_ready(&t);
                if g.allowed() && self.tc_z_left(&t) { Gate::closed(Z_NOT_SET) } else { g }
            }
            None => Gate::closed(TC_CHECKING),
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

    /// Why the probe's own modes (it leaves G21 and G90 behind) would
    /// change the job at its tool change: the program set G20 or G91 before
    /// the M6 line, or (when it sets none) the controller's last parser
    /// state says so. `None` while the program is being read.
    fn tc_probe_changes_job(&self, m: &MachineState) -> Option<Option<&'static str>> {
        let Some(PauseReason::ToolChange { line, .. }) = m.job.pause_reason else { return Some(None) };
        let prog = self.program.lock().unwrap();
        let p = prog.as_ref()?;
        let (modal, _) = xsender_gcode::state_before_line(&p.lines, line + 1);
        let said = |word: &str| m.modal.as_deref().is_some_and(|g| g.split_whitespace().any(|w| w == word));
        Some(if modal.units == xsender_gcode::Units::Inch || said("G20") {
            Some(INCH_PROBE)
        } else if !modal.absolute || said("G91") {
            Some(RELATIVE_PROBE)
        } else {
            None
        })
    }

    /// Whether the touch plate may set Z at this tool change: always with
    /// a re-zero strategy (it puts the modes back), and with Pause or Run
    /// code only for a job in mm and absolute mode (see `INCH_PROBE`).
    pub(super) fn tc_plate_gate(&self, m: &MachineState) -> Gate {
        let t = self.tc_status(m).unwrap_or(json!({}));
        if goes_back(&self.tc_strategy(&t)) {
            return Gate::open();
        }
        match self.tc_probe_changes_job(m) {
            None => Gate::closed("Reading the program…"),
            Some(Some(why)) => Gate::closed(why),
            Some(None) => Gate::open(),
        }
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
    /// Set 0 Z on Control at a tool change.
    pub(super) fn tc_zero_here(&mut self) {
        self.offsets_changed_here();
        self.be.call_then("toolchange_step", json!({ "step": "zero_here" }), None, Some(refresh));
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
        let region = self.tc_region();
        if !region.is_positive() {
            return;
        }
        let w = TC_CARD_W.min(region.width());
        // Anchored by its top edge: when a step adds a line the card grows
        // downwards, and the buttons above do not jump under the pointer.
        let top = region.min.y.max((self.rects.view.center().y - TC_EST_H / 2.0).min(region.max.y - TC_EST_H));
        let max_h = region.max.y - top;
        let at = egui::pos2(region.center().x, top);
        let area = egui::Area::new(egui::Id::unique("toolchange_card")).fixed_pos(at).pivot(egui::Align2::CENTER_TOP).order(egui::Order::Middle).accessible_name("Tool change card");
        area.show(ctx, |ui| {
            let pad = space::L;
            let frame = card_frame().shadow(elevation::e3()).stroke(egui::Stroke::new(1.5, T.warn)).inner_margin(egui::Margin::same(pad as i8));
            let r = frame.show(ui, |ui| {
                ui.set_width(w - 2.0 * pad);
                ui.set_max_height(max_h - 2.0 * pad);
                self.toolchange_body(ui, m, tool, line);
            });
            let rect = r.response.rect;
            self.tc_rect = rect;
            ui.ctx().accesskit_node_builder(ui.unique_id(), |n| {
                n.set_bounds(egui::accesskit::Rect { x0: rect.min.x.into(), y0: rect.min.y.into(), x1: rect.max.x.into(), y1: rect.max.y.into() });
            });
        });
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
    /// job's actions stay pinned at the foot.
    fn toolchange_body(&mut self, ui: &mut egui::Ui, m: &MachineState, tool: u32, line: usize) {
        let foot_h = self.tc_foot_h;
        let steps_h = (ui.max_rect().height() - foot_h).max(0.0);
        egui::ScrollArea::vertical().id_salt("tc_steps").max_height(steps_h).auto_shrink([false, true]).show(ui, |ui| {
            self.toolchange_steps(ui, m, tool, line);
        });
        let start = ui.cursor().min.y;
        self.toolchange_foot(ui, m);
        self.tc_foot_h = ui.min_rect().max.y - start + ui.spacing().item_spacing.y;
    }

    fn toolchange_steps(&mut self, ui: &mut egui::Ui, m: &MachineState, tool: u32, line: usize) {
        let t = self.tc_status(m).unwrap_or(json!({}));
        let (steps, done) = (names(&t, "steps"), names(&t, "done"));
        // The steps move the machine (or set Z): only while it is idle and
        // no step is still running.
        let step_gate = if self.tc_step_busy() { Gate::closed(TC_STEP_BUSY) } else { gate::controller_idle(m) };
        let can_step = step_gate.allowed();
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
        let spinning = spindle_on(m);
        if let Some(k) = next {
            let s = steps[k].clone();
            let (title, detail, button) = step_text(&s, tool);
            ui.add_space(space::S);
            let h = ui.label(RichText::new(format!("Step {} of {}: {title}", k + 1, steps.len())).text_style(ty::title()));
            ui_kit::a11y::live(&h, false);
            let hands_in = s == "change" && spinning;
            if hands_in {
                let r = ui.label(RichText::new(format!("! The spindle is on. Stop it before you put in tool T{tool}.")).color(T.err));
                ui_kit::a11y::live(&r, true);
            } else {
                ui.label(detail);
            }
            ui.add_space(space::XS);
            let size = vec2(0.0, TC_MAIN_H);
            ui.horizontal_wrapped(|ui| {
                if s == "choose" {
                    for (b, step) in [("Measure both tools", "choose_full"), ("Only the new tool's length", "choose_probe_only")] {
                        if step_gate.explain(ui_kit::tone_btn_sized(ui, b, Tone::Primary, can_step, size)).clicked() {
                            self.be.call_then("toolchange_step", json!({ "step": step }), None, Some(refresh));
                        }
                    }
                } else {
                    let main = if hands_in { Gate::closed(SPINDLE_ON) } else if s == "set_z" { self.tc_plate_gate(m) } else { Gate::open() };
                    let main = if can_step { main } else { step_gate.clone() };
                    if main.explain(ui_kit::tone_btn_sized(ui, button, Tone::Primary, main.allowed(), size)).clicked() {
                        self.offsets_changed_here();
                        self.be.call_then("toolchange_step", json!({ "step": step_op(&s) }), None, Some(refresh));
                    }
                    if hands_in {
                        self.tc_stop_spindle(ui, m);
                    }
                    if s == "set_z" && step_gate.explain(ui_kit::btn_sm(ui, "Zero Z here (paper method)", can_step)).clicked() {
                        self.tc_zero_here();
                    }
                }
            });
        } else if !steps.is_empty() {
            ui.add_space(space::S);
            if goes_back(&self.tc_strategy(&t)) {
                ui.label(RichText::new("All steps done.").color(T.ok));
            } else {
                // Pause and Run code: the change is done, Z is not yet.
                ui.label(RichText::new("✓ Tool changed.").color(T.ok));
                self.tc_set_z_block(ui, m, &t, &step_gate);
            }
        }
        // Do the step before again (a measurement that went wrong).
        let prev = match next {
            Some(k) => k.checked_sub(1),
            None => steps.len().checked_sub(1),
        };
        if let Some(p) = prev.filter(|p| steps[*p] != "choose") {
            let (title, _, _) = step_text(&steps[p], tool);
            let r = ui_kit::btn_sm(ui, "Redo previous step", can_step);
            let r = if can_step { ui_kit::tip(r, format!("Do \"{title}\" again")) } else { step_gate.explain(r) };
            if r.clicked() {
                self.offsets_changed_here();
                self.be.call_then("toolchange_step", json!({ "step": step_op(&steps[p]) }), None, Some(refresh));
            }
        }
        self.tc_mini_jog(ui, m);
    }

    /// Stop spindle (M5) in the card, for the change step.
    fn tc_stop_spindle(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let connected = m.connection.state == xsender_core::state::ConnState::Connected;
        let size = vec2(TC_STOP_SPINDLE_W, TC_MAIN_H);
        let r = super::control::outline_btn(ui, Some(crate::ui_kit::icons::Icon::Stop), "Stop spindle", "Stop spindle", T.err, size, connected);
        if ui_kit::tip(r, "Spindle off (M5)").clicked() {
            self.be.call("spindle", json!({ "state": "off" }));
        }
    }

    /// Pause and Run code do not set Z for the new tool: after the change
    /// the card offers the plate (when it is safe, see `tc_plate_gate`) and
    /// a zero by hand. Both set only Z.
    fn tc_set_z_block(&mut self, ui: &mut egui::Ui, m: &MachineState, t: &Value, step_gate: &Gate) {
        ui.add_space(space::S);
        let h = ui.label(RichText::new("Set Z for the new tool").text_style(ty::title()));
        ui_kit::a11y::heading_named(&h, 3, "Set Z for the new tool");
        if self.tc_z_left(t) {
            // Only these buttons (and Zero Z on Control) tick the step: the
            // Probe tab sets Z too, but the helper does not see it.
            ui.label("The job does not do this for you. Put the touch plate on the work and probe here, or zero Z by hand.");
        } else {
            ui.label(RichText::new("✓ Z is set for the new tool.").color(T.ok));
        }
        let plate = if step_gate.allowed() { self.tc_plate_gate(m) } else { step_gate.clone() };
        ui.horizontal_wrapped(|ui| {
            if plate.explain(ui_kit::tone_btn_sized(ui, "Probe the work surface", Tone::Primary, plate.allowed(), vec2(0.0, TC_MAIN_H))).clicked() {
                self.offsets_changed_here();
                self.be.call_then("toolchange_step", json!({ "step": "probe_plate" }), None, Some(refresh));
            }
            if step_gate.explain(ui_kit::btn_sm(ui, "Zero Z here (paper method)", step_gate.allowed())).clicked() {
                self.tc_zero_here();
            }
        });
        if step_gate.allowed() && !plate.allowed() {
            ui_kit::off_line(ui, "The plate is off", plate.reason());
        }
    }

    /// Continue job, the skip questions and Stop job. While the helper's
    /// state is not known it says so, and nothing about what Continue does.
    fn toolchange_foot(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let known = self.tc_status(m);
        let t = known.clone().unwrap_or(json!({}));
        let steps = names(&t, "steps");
        let step_gate = if self.tc_step_busy() { Gate::closed(TC_STEP_BUSY) } else { gate::controller_idle(m) };
        let can_step = step_gate.allowed();
        let go = match self.go_on(m) {
            GoOn::ToolChange(g) => g,
            _ => Gate::closed("No tool change is waiting"),
        };
        ui.separator();
        let ready = gate::tc_ready(&t).allowed();
        let steps_left = !steps.is_empty() && !ready;
        let z_left = known.is_some() && ready && self.tc_z_left(&t);
        if known.is_some() {
            // What Continue really does, per strategy (see `goes_back`).
            let set_z = if z_left { " Set Z for the new tool first." } else { "" };
            let next = match self.tc_strategy(&t).as_str() {
                _ if steps_left => "Finish the steps above before the job goes on.".to_string(),
                s if goes_back(s) => "The job goes back to where it stopped and goes on.".to_string(),
                "code" => format!("Your after-change code runs, then the job goes on from where the tool is then, with the spindle as it is.{set_z}"),
                _ => format!("The job goes on from where the tool is now, with the spindle as it is now.{set_z}"),
            };
            ui.label(RichText::new(next).text_style(egui::TextStyle::Small).color(T.dim));
        } else {
            ui.horizontal(|ui| {
                ui.spinner();
                let r = ui.label(RichText::new(TC_CHECKING).text_style(egui::TextStyle::Small));
                ui_kit::a11y::live(&r, false);
            });
        }
        let key = match m.job.pause_reason {
            Some(PauseReason::ToolChange { tool, line }) => Some((tool, line)),
            _ => None,
        };
        ui.horizontal_wrapped(|ui| {
            let r = ui_kit::tone_btn(ui, "Continue job", Tone::Ok, go.allowed());
            if go.explain(r).clicked() {
                self.continue_job();
            }
            if steps_left {
                if self.tc_force_ask.is_some() && self.tc_force_ask == key {
                    ui.label(RichText::new("Z may be wrong for the new tool.").text_style(egui::TextStyle::Small).color(T.err));
                    // Not while a step still runs: a forced continue would
                    // move off while a probe is moving.
                    if step_gate.explain(ui_kit::btn_sm(ui, "Go on anyway", can_step)).clicked() {
                        self.tc_force_ask = None;
                        self.be.call_then("toolchange_continue", json!({ "force": true }), None, Some(refresh));
                    }
                } else if ui_kit::btn_sm(ui, "Skip the steps…", true).clicked() {
                    self.tc_force_ask = key;
                }
            } else if z_left {
                // Pause and Run code: going on without setting Z is a
                // deliberate second step, like "Skip the steps…".
                if self.tc_z_ask.is_some() && self.tc_z_ask == key {
                    ui.label(RichText::new("Only if the new tool cuts at the old tool's Z.").text_style(egui::TextStyle::Small).color(T.err));
                    let g = if go.reason() == Z_NOT_SET { step_gate.clone() } else { go.clone() };
                    if g.explain(ui_kit::btn_sm(ui, "Z is unchanged – go on", g.allowed())).clicked() {
                        self.tc_z_ask = None;
                        self.continue_job();
                    }
                } else if ui_kit::btn_sm(ui, "Z is unchanged…", true).clicked() {
                    self.tc_z_ask = key;
                }
            }
            ui.add_space(space::M);
            if ui_kit::tone_btn(ui, "Stop job", Tone::Danger, true).clicked() {
                self.be.call("job_stop", json!({}));
            }
        });
        // Why Continue is off, readable without hover, unless the line
        // above already says it (UX-V1, VD L-3).
        let said = known.is_none() || steps_left || z_left;
        if !go.allowed() && !said {
            ui_kit::off_line(ui, "Continue is off", go.reason());
        }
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
        let u = if self.inch() { "in" } else { "mm" };
        let step = self.z_step / self.unit();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Jog").text_style(egui::TextStyle::Small).color(T.dim));
            for (text, name, dir) in [("Z+", "Raise Z", 1.0), ("Z−", "Lower Z", -1.0)] {
                let r = ui_kit::motion_btn(ui, text, g.allowed());
                let label = format!("{name} {step} {u}");
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, g.allowed(), &label));
                if g.explain(r).clicked() {
                    self.jog_step([0.0, 0.0, dir, 0.0]);
                }
            }
            ui.label(RichText::new(format!("{step} {u} per click (the Z step on Control)")).text_style(egui::TextStyle::Small).color(T.dim));
        });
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
        let here = m.map(|m| m.status.mpos);
        let pos_row = |me: &mut App, ui: &mut egui::Ui, key: &str, label: &str| {
            if !me.row_shown(ui, label) {
                return;
            }
            let p: [f64; 3] = serde_json::from_value(tc[key].clone()).unwrap_or([0.0; 3]);
            super::prefs::field(ui, label, |ui| {
                ui.label(RichText::new(format!("X{:.1} Y{:.1} Z{:.1}", p[0], p[1], p[2])).text_style(crate::theme::ty::mono_small()));
                let r = ui_kit::btn_sm(ui, "Use current position", true);
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, here.is_some(), format!("Use current position for {label}")));
                if r.clicked()
                    && let Some(h) = here
                {
                    set(me, json!({ key: h }));
                }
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
                    let free = m.map(gate::machine_free).unwrap_or_else(|| Gate::closed("Connect a machine first"));
                    if super::control::gated_btn(ui, "Measure tool length now", &free).clicked() {
                        me.be.call_toast("tool_length_probe", json!({}), "Tool length measured");
                    }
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
