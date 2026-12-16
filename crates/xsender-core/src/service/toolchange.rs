//! Tool change helper: what happens while a job waits at an M6.
//!
//! Follows gSender's strategies. Tool length is handled by shifting the work
//! Z offset (`G10 L20 P0 Z…`), never with G43.1:
//!
//! - Standard: change the tool, then probe the work surface with the touch
//!   plate (Z = plate thickness) or zero Z by hand.
//! - Flexible: touch a plate kept off the work with the old tool (reference),
//!   change, touch it again with the new tool; Z is set so the touch reads the
//!   reference again.
//! - Fixed sensor: the same on a sensor at a fixed machine position, with
//!   travel at a safe machine Z.
//! - Code: your own G-code before and after.

use super::*;
use crate::config::{FirstTool, TcStrategy, ToolChangeConfig};
use crate::state::PauseReason;

/// State of the current (or last) tool change.
#[derive(Debug, Clone, Default, Serialize, JsonSchema)]
pub struct TcState {
    /// A job is waiting at a tool change.
    pub active: bool,
    pub tool: u32,
    pub line: usize,
    /// Tool changes so far in this job.
    pub count: usize,
    /// Work position where the job stopped.
    pub resume_wpos: [f64; 3],
    /// Modes to put back before the job goes on (units, distance, spindle…).
    pub restore: Vec<String>,
    /// Work Z read at the reference touch (old tool), kept between changes.
    pub reference: Option<f64>,
    /// Steps done in this change.
    pub done: Vec<String>,
    /// First-tool choice when the setting is "prompt": "full" or "probe_only".
    pub first_choice: Option<String>,
}

const CHANGE_NOT_READY: &str = "the tool change is not ready, so xsender does not know how the job must go on; wait a moment and try again, or stop the job";

/// Continue puts the modes of the job back with these strategies.
pub(super) fn puts_modes_back(strategy: TcStrategy) -> bool {
    match strategy {
        TcStrategy::Standard | TcStrategy::Flexible | TcStrategy::FixedSensor => true,
        TcStrategy::Ignore | TcStrategy::Pause | TcStrategy::Code => false,
    }
}

/// The lines that put the modes of a `$G` answer back.
fn modes_to_restore(modes: &str, reported_rpm: f64) -> Vec<String> {
    let pick = |opts: &[&str]| modes.split_whitespace().find(|w| opts.contains(w));
    let number = |letter: char| modes.split_whitespace().find_map(|w| w.strip_prefix(letter).and_then(|v| v.parse::<f64>().ok()));
    let mut lines = vec![];
    if let Some(mode) = pick(&["G93", "G94", "G95"]) {
        // `$G` names whole numbers, so a small feed per turn reads 0: F0 would
        // drop the feed the board still has.
        let feed = number('F').filter(|f| *f > 0.0).map(|f| format!(" F{f}")).unwrap_or_default();
        lines.push(format!("{mode}{feed}"));
    }
    lines.extend([pick(&["G21"]), pick(&["G90", "G91"])].into_iter().flatten().map(String::from));
    if let Some(spindle) = pick(&["M3", "M4"]) {
        // Reports name the speed after the override, which would count twice.
        let rpm = number('S').filter(|s| *s > 0.0).unwrap_or(reported_rpm);
        lines.push(format!("{spindle} S{}", fmt_num(rpm)));
    }
    lines
}

/// The lines that put back how a job moves: feed mode and feed, units,
/// distance mode, and the motion mode last (a probe leaves G0).
pub(super) fn job_motion_modes(modes: &str) -> Vec<String> {
    let mut lines: Vec<String> = modes_to_restore(modes, 0.0).into_iter().filter(|l| !l.starts_with('M')).collect();
    lines.extend(modes.split_whitespace().find(|w| ["G0", "G1"].contains(w)).map(String::from));
    lines
}

/// What a probe took from a waiting job (owner decision 2026-12-13).
#[derive(Clone, Debug)]
pub(super) struct Owed {
    /// The count of interruptions when it was taken: a stop or alarm since ends
    /// the job, and the debt with it.
    interruptions: u64,
    /// The job's modes, from `$G`.
    modes: String,
    /// Machine Z to go back to, and the feed to go down at.
    back: Option<(f64, f64)>,
}

impl Service {
    /// Asks for the modes of the waiting job before a probe changes them, and
    /// keeps them, with the place to go back to, until [`Self::put_job_back`].
    /// An error when they cannot be put back.
    pub(super) async fn keep_job_modes(&self, back: Option<(f64, f64)>) -> Result<()> {
        let modes = self.metric_modes().await?;
        let has = |word: &str| modes.split_whitespace().any(|w| w == word);
        // Owner decision 2026-12-13: refuse now, convert later (issue #8).
        if has("G91") {
            bail!("the job waits in relative moves (G91), and it would go on from wherever the probe leaves the tool; stop the job first");
        }
        if !has("G0") && !has("G1") {
            bail!("the job waits in an arc or drilling mode, which xsender cannot put back after a probe; stop the job, or pause it on a straight move");
        }
        let feed = modes.split_whitespace().find_map(|w| w.strip_prefix('F').and_then(|v| v.parse::<f64>().ok()));
        if has("G95") && feed.is_none_or(|f| f <= 0.0) {
            bail!("the board does not name the feed per turn of the job (it reports whole numbers only), so it could not be put back after a probe; stop the job first");
        }
        let interruptions = self.inner.ctl.state().interruptions;
        *self.inner.owed.lock().unwrap() = Some(Owed { interruptions, modes, back });
        Ok(())
    }

    /// The debt of the job that waits now, if any. A debt of a job that a stop
    /// or an alarm ended is dropped here.
    fn owed_now(&self) -> Option<Owed> {
        let st = self.inner.ctl.state();
        let mut owed = self.inner.owed.lock().unwrap();
        if owed.as_ref().is_some_and(|o| o.interruptions != st.interruptions || st.job.state != JobState::Paused) {
            *owed = None;
        }
        owed.clone()
    }

    /// Whether the job that waits must get something back before it goes on.
    pub(super) fn owed(&self) -> bool {
        self.owed_now().is_some()
    }

    /// Marks a probe in the waiting job, or refuses while one works.
    pub(super) fn waiting_work(&self) -> Result<tokio::sync::MutexGuard<'_, ()>> {
        self.inner.waiting_work.try_lock().map_err(|_| anyhow!("a probe in the waiting job is not over yet; wait for it to end"))
    }

    /// Takes the tool back to where the probe started, if it is owed.
    pub(super) async fn put_tool_back(&self) -> Result<()> {
        let Some(Owed { back: Some((z, feed)), .. }) = self.owed_now() else { return Ok(()) };
        self.back_to_machine_z(z, feed).await.map_err(|e| self.not_back(e))?;
        if let Some(o) = self.inner.owed.lock().unwrap().as_mut() {
            o.back = None;
        }
        Ok(())
    }

    /// Puts back what [`Self::keep_job_modes`] kept: the place first, then the
    /// modes. The error says that the job must not go on; Resume tries again.
    pub(super) async fn put_job_back(&self) -> Result<()> {
        self.put_tool_back().await?;
        let Some(o) = self.owed_now() else { return Ok(()) };
        for l in job_motion_modes(&o.modes) {
            self.send(&l).await.map_err(|e| self.not_back(e))?;
        }
        *self.inner.owed.lock().unwrap() = None;
        Ok(())
    }

    fn not_back(&self, e: anyhow::Error) -> anyhow::Error {
        self.inner.ctl.emit(Event::Message { text: format!("The place or the modes of the waiting job were not put back ({e:#}). Resume tries again; it does not go on without them.") });
        e.context("the place or the modes of the waiting job were not put back; Resume tries again")
    }

    /// Back to machine Z `z` after a probe in a waiting job: up at once, down
    /// at `feed`.
    pub(super) async fn back_to_machine_z(&self, z: f64, feed: f64) -> Result<()> {
        self.sync().await?;
        let now = self.inner.ctl.state().status.mpos[2];
        let line = if z >= now { format!("G53 G0 Z{}", fmt_num(z)) } else { format!("G53 G1 Z{} F{}", fmt_num(z), fmt_num(feed)) };
        self.send(&line).await?;
        self.sync().await
    }

    pub(super) fn tc_config(&self) -> ToolChangeConfig {
        self.config().toolchange
    }

    /// Steps the person goes through, in order, for the current change.
    pub(super) fn tc_steps(&self) -> Vec<&'static str> {
        let c = self.tc_config();
        let t = self.inner.tc.lock().unwrap().clone();
        let manual = c.move_to_manual;
        let mut v = vec![];
        match c.strategy {
            TcStrategy::Ignore => {}
            TcStrategy::Pause | TcStrategy::Code => v.push("change"),
            TcStrategy::Standard => v.extend(["change", "set_z"]),
            TcStrategy::Flexible => {
                if t.reference.is_none() {
                    v.push("probe_initial");
                }
                v.extend(["change", "probe_new"]);
            }
            TcStrategy::FixedSensor => {
                let first = t.count <= 1 && t.reference.is_none();
                let choice = match (first, c.first_tool, t.first_choice.as_deref()) {
                    (false, ..) => "full",
                    (true, FirstTool::FullWizard, _) => "full",
                    (true, FirstTool::ProbeOnly, _) => "probe_only",
                    (true, FirstTool::Prompt, Some(ch)) => if ch == "probe_only" { "probe_only" } else { "full" },
                    (true, FirstTool::Prompt, None) => "choose",
                };
                match choice {
                    "choose" => v.push("choose"),
                    "probe_only" => {
                        if manual {
                            v.push("manual_location");
                        }
                        v.extend(["change", "probe_length"]);
                    }
                    _ => {
                        if t.reference.is_none() {
                            v.push("probe_initial");
                        }
                        if manual {
                            v.push("manual_location");
                        }
                        v.extend(["change", "probe_new"]);
                    }
                }
            }
        }
        v
    }

    pub(super) fn tc_status(&self) -> Value {
        let t = self.inner.tc.lock().unwrap().clone();
        let c = self.tc_config();
        json!({
            "active": t.active,
            "strategy": c.strategy,
            "tool": t.tool,
            "line": t.line,
            "count": t.count,
            "reference": t.reference,
            "done": t.done,
            "steps": self.tc_steps(),
            "resume_wpos": t.resume_wpos,
        })
    }

    /// Waits until the machine rests. `None`: the job no longer waits at `here`.
    async fn tc_rest(&self, here: &PauseReason) -> Result<Option<MachineState>> {
        let waits = |s: &MachineState| s.job.state == JobState::Paused && s.job.pause_reason.as_ref() == Some(here);
        // A person can hold the machine here for a while.
        let st = self.inner.ctl.wait_for(HOLD_MAX, |s| s.is_idle() || !waits(s)).await.context("waiting for the machine to rest at the tool change")?;
        Ok(waits(&st).then_some(st))
    }

    /// Does one part of the start of a tool change when the machine rests, and
    /// again after a hold that came first or an answer that got lost. `None`:
    /// the job no longer waits at `here`.
    async fn tc_when_at_rest<T, F: Future<Output = Result<T>>>(&self, here: &PauseReason, part: impl Fn() -> F) -> Result<Option<T>> {
        const TRIES: usize = 3;
        let mut failed = 0;
        while self.tc_rest(here).await?.is_some() {
            match part().await {
                Ok(v) => return Ok(Some(v)),
                // No report shows the hold yet; the next rest comes after it.
                Err(e) if e.to_string() == crate::controller::ON_HOLD => {}
                Err(e) => {
                    failed += 1;
                    if failed == TRIES {
                        return Err(e);
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        Ok(None)
    }

    /// Called when a job pauses at an M6.
    pub(super) async fn tc_begin(&self, tool: u32, line: usize) -> Result<()> {
        let c = self.tc_config();
        let here = PauseReason::ToolChange { tool, line };
        // An older change that a stop ended can still look active.
        self.inner.tc.lock().unwrap().active = false;
        let Some(stopped) = self.tc_rest(&here).await? else {
            return Ok(()); // The job ended or went on: nothing to prepare.
        };
        *self.inner.tool_change_code.lock().await = Default::default();
        let restore = match self.tc_when_at_rest(&here, || self.metric_modes()).await {
            Ok(Some(modes)) => modes_to_restore(&modes, self.inner.ctl.state().status.spindle_rpm),
            Ok(None) => return Ok(()),
            // Continue puts the modes back, so without them it must refuse: it
            // sees that this change is not active.
            Err(e) if puts_modes_back(c.strategy) => {
                self.tc_when_at_rest(&here, || self.send("M5")).await?;
                return Err(e);
            }
            // Nothing is put back, and the plate is refused without the modes.
            Err(_) => vec![],
        };
        {
            let mut t = self.inner.tc.lock().unwrap();
            t.tool = tool;
            t.line = line;
            t.count += 1;
            t.resume_wpos = stopped.status.wpos;
            t.restore = restore;
            t.done.clear();
            t.first_choice = None;
        }
        // No step and no Continue before the spindle stands and the tool is up.
        if puts_modes_back(c.strategy) && self.tc_when_at_rest(&here, || self.send("M5")).await?.is_none() {
            return Ok(());
        }
        if c.strategy == TcStrategy::FixedSensor && self.tc_when_at_rest(&here, || self.tc_safe_z(&c)).await?.is_none() {
            return Ok(());
        }
        self.inner.tc.lock().unwrap().active = true;
        if c.strategy == TcStrategy::Code {
            self.send_automation(&c.pre_code).await?;
            if c.skip_dialog {
                self.send("G4 P1").await?;
                return self.tc_continue(false).await.map(|_| ());
            }
        }
        Ok(())
    }

    async fn tc_safe_z(&self, c: &ToolChangeConfig) -> Result<()> {
        self.send(&format!("G53 G0 Z{}", fmt_num(c.safe_z))).await.map(drop)
    }

    /// Over the top: lift to the safe height, go sideways, then down.
    async fn tc_travel(&self, c: &ToolChangeConfig, [x, y, z]: [f64; 3]) -> Result<()> {
        self.send("G21 G90").await?;
        self.tc_safe_z(c).await?;
        self.send(&format!("G53 G0 X{} Y{}", fmt_num(x), fmt_num(y))).await?;
        self.send(&format!("G53 G0 Z{}", fmt_num(z))).await?;
        self.sync().await
    }

    fn tc_mark(&self, step: &str) {
        let mut t = self.inner.tc.lock().unwrap();
        if !t.done.iter().any(|d| d == step) {
            t.done.push(step.to_string());
        }
    }

    /// One G38.2 line; returns the machine position of the touch.
    pub(super) async fn tc_probe(&self, line: String) -> Result<[f64; 3]> {
        let ctl = &self.inner.ctl;
        let r = self.send_for(&line, Duration::from_secs(120)).await?;
        let prb = r.lines.iter().find_map(|l| l.strip_prefix("[PRB:").and_then(|v| protocol::parse_probe(v.trim_end_matches(']'))));
        let (p, ok) = match prb {
            Some(x) => x,
            None => {
                ctl.wait_for(Duration::from_secs(5), |s| s.probe.is_some()).await?;
                let pr = ctl.state().probe.unwrap();
                (pr.mpos, pr.ok)
            }
        };
        if !ok || ctl.state().status.state == "Alarm" {
            bail!("the probe did not touch (check the plate or sensor and its clip, and start closer)");
        }
        Ok(p)
    }

    /// Fast then slow touch straight down. Returns (machine Z, work Z) of the
    /// slow touch. The tool may stop a little past the touch, so lifts are
    /// measured from the reported touch point, not from where the tool is.
    async fn tc_touch(&self, distance: f64) -> Result<(f64, f64)> {
        let pc = self.config().probe;
        // G94: with G93 the feed would be a time, and the touch far too fast.
        self.send("G91 G21 G94").await?;
        let m1 = self.tc_probe(format!("G38.2 Z-{} F{}", fmt_num(distance), fmt_num(pc.fast_feed))).await?;
        self.send("G90").await?;
        self.send(&format!("G53 G0 Z{}", fmt_num(m1[2] + pc.retract.max(1.0)))).await?;
        self.send("G91").await?;
        let m = self.tc_probe(format!("G38.2 Z-{} F{}", fmt_num(pc.retract.max(1.0) + 5.0), fmt_num(pc.slow_feed))).await?;
        self.send("G90").await?;
        self.send(&format!("G53 G0 Z{}", fmt_num(m[2] + pc.retract.max(1.0)))).await?;
        self.sync().await?;
        let wco = self.inner.ctl.state().status.wco[2];
        Ok((m[2], m[2] - wco))
    }

    /// Sets the active work offset so machine Z `mz` reads work Z `wz`.
    async fn tc_set_z(&self, mz: f64, wz: f64) -> Result<()> {
        let p = self
            .inner
            .ctl
            .state()
            .modal
            .and_then(|m| m.split_whitespace().find(|w| is_wcs(w) && w.len() == 3).map(|w| w[1..].parse::<u32>().unwrap_or(54)))
            .unwrap_or(54)
            - 53;
        let shift = self.board_shift().await?;
        self.set_work_axis(p, 2, mz, wz, shift).await?;
        // Only refreshes the offsets on screen; the offset is already set.
        let _ = self.send("$#").await;
        Ok(())
    }

    /// Probe distance down from `start_mz` (machine Z) without passing the travel.
    fn tc_distance(&self, start_mz: f64) -> f64 {
        let st = self.inner.ctl.state();
        let travel = st.setting_f64(132).unwrap_or(100.0);
        (travel - start_mz.abs() - 2.0).clamp(1.0, self.config().probe.distance.max(1.0) * 4.0)
    }

    async fn tc_to_sensor(&self, c: &ToolChangeConfig) -> Result<()> {
        self.tc_travel(c, c.sensor_position).await
    }

    async fn tc_lift(&self, c: &ToolChangeConfig, fixed: bool) -> Result<()> {
        self.send("G90").await?;
        if fixed {
            self.tc_safe_z(c).await?;
        }
        self.sync().await
    }

    /// Why a step, or a plain `probe`, must not run in the job that waits, if
    /// any.
    pub(super) fn tc_step_allowed(&self, step: &str, strategy: TcStrategy) -> Result<()> {
        let st = self.inner.ctl.state();
        if !st.job_active() {
            return Ok(());
        }
        let changes: &[&str] = match step {
            "manual_location" => &["G21", "G90"],
            "probe_initial" | "probe_length" | "probe_new" | "probe_plate" => &["G21", "G90", "G94"],
            _ => &[],
        };
        if st.job.state != JobState::Paused || !matches!(st.job.pause_reason, Some(PauseReason::ToolChange { .. })) {
            if !changes.is_empty() {
                bail!("this changes the modes of the board (G21, G90 or G94), and the job that waits would go on with them; stop the job first");
            }
            return Ok(());
        }
        let t = self.inner.tc.lock().unwrap();
        if !t.active {
            bail!(CHANGE_NOT_READY);
        }
        let has = |mode: &str| t.restore.iter().any(|l| l.split_whitespace().next() == Some(mode));
        // The plate step puts the modes back itself.
        if !puts_modes_back(strategy) && step != "probe_plate" && !changes.iter().all(|mode| has(mode)) {
            bail!("this step changes the modes of this job (G21, G90 or G94), and this tool change strategy does not put them back; set Z by hand instead (step `zero_here`)");
        }
        Ok(())
    }

    /// One step of the helper.
    pub(super) async fn tc_step(&self, step: &str) -> Result<Value> {
        let c = self.tc_config();
        self.tc_step_allowed(step, c.strategy)?;
        let fixed = c.strategy == TcStrategy::FixedSensor;
        let pc = self.config().probe;
        // Continue puts nothing back with these strategies.
        let keeps = step == "probe_plate" && !puts_modes_back(c.strategy) && self.inner.ctl.state().job_active();
        let _work = if keeps {
            let work = self.waiting_work()?;
            self.keep_job_modes(None).await?;
            Some(work)
        } else {
            None
        };
        let res: Result<Value> = async {
            match step {
                "choose_full" | "choose_probe_only" => {
                    self.inner.tc.lock().unwrap().first_choice = Some(step.trim_start_matches("choose_").to_string());
                    Ok(json!({ "chosen": step }))
                }
                "change" => {
                    self.tc_mark("change");
                    Ok(json!({ "changed": true }))
                }
                "manual_location" => {
                    self.tc_travel(&c, c.manual_position).await?;
                    self.tc_mark(step);
                    Ok(json!({ "at": c.manual_position }))
                }
                "probe_initial" | "probe_length" | "probe_new" => {
                    if step == "probe_new" && self.inner.tc.lock().unwrap().reference.is_none() {
                        bail!("measure the old tool first (no reference yet)");
                    }
                    let start = if fixed {
                        self.tc_to_sensor(&c).await?;
                        c.sensor_position[2]
                    } else {
                        self.inner.ctl.state().status.mpos[2]
                    };
                    let (mz, z) = self.tc_touch(self.tc_distance(start)).await?;
                    let out = if step == "probe_new" {
                        let r = self.inner.tc.lock().unwrap().reference.unwrap();
                        self.tc_set_z(mz, r).await?;
                        json!({ "touch_work_z": z, "z_set_to": r, "shift": r - z })
                    } else {
                        self.inner.tc.lock().unwrap().reference = Some(z);
                        json!({ "reference": z })
                    };
                    self.tc_lift(&c, fixed).await?;
                    self.tc_mark(step);
                    Ok(out)
                }
                "probe_plate" => {
                    let (mz, _) = self.tc_touch(pc.distance).await?;
                    self.tc_set_z(mz, pc.z_thickness).await?;
                    self.tc_lift(&c, false).await?;
                    self.tc_mark("set_z");
                    Ok(json!({ "z_set_to": pc.z_thickness }))
                }
                "zero_here" => {
                    self.send("G10 L20 P0 Z0").await?;
                    self.inner.zeros.lock().unwrap().zeroed_since_home[2] = true;
                    self.tc_mark("set_z");
                    Ok(json!({ "z_set_to": 0.0 }))
                }
                other => bail!("unknown tool change step `{other}`"),
            }
        }
        .await;
        if res.is_err() {
            self.end_relative_mode().await;
        }
        if !keeps {
            return res;
        }
        let back = self.put_job_back().await;
        res.and_then(|v| back.map(|_| v))
    }

    /// Goes back to where the job stopped, puts the modes back, resumes.
    /// Refuses when the new tool's Z was not set, unless `force`.
    pub(super) async fn tc_continue(&self, force: bool) -> Result<Value> {
        let c = self.tc_config();
        let t = self.inner.tc.lock().unwrap().clone();
        let st = self.inner.ctl.state();
        if st.job.state != JobState::Paused || !matches!(st.job.pause_reason, Some(PauseReason::ToolChange { .. })) {
            bail!("no job is waiting at a tool change");
        }
        if st.on_hold() {
            return self.end_hold_only(HOLD_ENDED_AT_TOOL_CHANGE).await;
        }
        if !t.active {
            bail!(CHANGE_NOT_READY);
        }
        let needs = match c.strategy {
            TcStrategy::Standard => Some("set_z"),
            TcStrategy::Flexible => Some("probe_new"),
            TcStrategy::FixedSensor => Some(if t.done.iter().any(|d| d == "probe_length") { "probe_length" } else { "probe_new" }),
            _ => None,
        };
        if let Some(n) = needs {
            if !force && !t.done.iter().any(|d| d == n) {
                bail!("set Z for the new tool before going on (step `{n}`), or continue with force");
            }
        }
        let Ok(mut run) = self.inner.tool_change_code.try_lock() else {
            bail!("the job is already on its way on after the tool change; wait, or stop it");
        };
        let _work = self.waiting_work()?;
        let mut sent = vec![];
        if c.strategy == TcStrategy::Code {
            sent = self.run_once(&mut run, &c.post_code).await?;
        }
        if puts_modes_back(c.strategy) {
            let [x, y, z] = t.resume_wpos;
            self.send("G21 G90").await?;
            if c.strategy == TcStrategy::FixedSensor {
                self.tc_safe_z(&c).await?;
            } else {
                // Lift to the higher of the resume height and 10 mm above here.
                let here = self.inner.ctl.state().status.wpos[2];
                self.send(&format!("G0 Z{}", fmt_num(z.max(here + 10.0)))).await?;
            }
            self.send(&format!("G0 X{} Y{}", fmt_num(x), fmt_num(y))).await?;
            for l in &t.restore {
                if l.starts_with('M') {
                    self.send(l).await?;
                    // Always let the spindle reach speed before the tool goes down.
                    let d = self.config().spindle_delay_s;
                    if d > 0.0 {
                        self.send(&format!("G4 P{}", fmt_num(d))).await?;
                    }
                }
            }
            self.send(&format!("G0 Z{}", fmt_num(z))).await?;
            for l in t.restore.iter().filter(|l| !l.starts_with('M')) {
                self.send(l).await?;
            }
        }
        self.put_job_back().await?;
        self.sync().await?;
        self.inner.ctl.resume_since(self.since).await?;
        // Before the lock is free: the next tool change sets it again.
        self.inner.tc.lock().unwrap().active = false;
        *run = Default::default();
        drop(run);
        Ok(json!({ "resumed": true, "sent": sent }))
    }
}
