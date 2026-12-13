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

impl Service {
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

    /// Called when a job pauses at an M6.
    pub(super) async fn tc_begin(&self, tool: u32, line: usize) -> Result<()> {
        let c = self.tc_config();
        let ctl = &self.inner.ctl;
        // A person can hold the machine here for a while.
        let here = crate::state::PauseReason::ToolChange { tool, line };
        let waits = |s: &crate::state::MachineState| s.job.state == JobState::Paused && s.job.pause_reason.as_ref() == Some(&here);
        let st = ctl.wait_for(HOLD_MAX, |s| s.is_idle() || !waits(s)).await.context("waiting for the machine to rest at the tool change")?;
        if !waits(&st) {
            return Ok(()); // The job ended or went on: nothing to prepare.
        }
        *self.inner.tool_change_code.lock().await = Default::default();
        // Modes to restore when the job goes on.
        let modal = st.modal.clone().unwrap_or_default();
        let pick = |opts: &[&str]| modal.split_whitespace().find(|w| opts.contains(w)).map(|w| w.to_string());
        let mut restore: Vec<String> = [pick(&["G20", "G21"]), pick(&["G90", "G91"]), pick(&["G93", "G94"])].into_iter().flatten().collect();
        if let Some(sp) = pick(&["M3", "M4"]) {
            let s = if st.status.spindle_rpm > 0.0 { st.status.spindle_rpm } else { modal.split_whitespace().find_map(|w| w.strip_prefix('S').and_then(|v| v.parse::<f64>().ok())).unwrap_or(0.0) };
            restore.push(format!("{sp} S{}", fmt_num(s)));
        }
        if let Some(f) = modal.split_whitespace().find_map(|w| w.strip_prefix('F')) {
            restore.push(format!("F{f}"));
        }
        {
            let mut t = self.inner.tc.lock().unwrap();
            t.active = true;
            t.tool = tool;
            t.line = line;
            t.count += 1;
            t.resume_wpos = st.status.wpos;
            t.restore = restore;
            t.done.clear();
            t.first_choice = None;
        }
        match c.strategy {
            TcStrategy::Ignore | TcStrategy::Pause => {}
            TcStrategy::Code => {
                self.send_automation(&c.pre_code).await?;
                if c.skip_dialog {
                    self.send("G4 P1").await?;
                    return self.tc_continue(false).await.map(|_| ());
                }
            }
            TcStrategy::Standard | TcStrategy::Flexible => {
                self.send("M5").await?;
            }
            TcStrategy::FixedSensor => {
                self.send("M5").await?;
                self.send(&format!("G53 G0 Z{}", fmt_num(c.safe_z))).await?;
            }
        }
        Ok(())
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
        self.send("G91 G21").await?;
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
        self.send(&format!("G10 L2 P{p} Z{}", fmt_num(mz - wz))).await?;
        self.inner.zeros.lock().unwrap().zeroed_since_home[2] = true;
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
        let [x, y, z] = c.sensor_position;
        self.send("G90").await?;
        self.send(&format!("G53 G0 Z{}", fmt_num(c.safe_z))).await?;
        self.send(&format!("G53 G0 X{} Y{}", fmt_num(x), fmt_num(y))).await?;
        self.send(&format!("G53 G0 Z{}", fmt_num(z))).await?;
        self.sync().await
    }

    async fn tc_lift(&self, c: &ToolChangeConfig, fixed: bool) -> Result<()> {
        self.send("G90").await?;
        if fixed {
            self.send(&format!("G53 G0 Z{}", fmt_num(c.safe_z))).await?;
        }
        self.sync().await
    }

    /// One step of the helper.
    pub(super) async fn tc_step(&self, step: &str) -> Result<Value> {
        let c = self.tc_config();
        let fixed = c.strategy == TcStrategy::FixedSensor;
        let pc = self.config().probe;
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
                    let [x, y, z] = c.manual_position;
                    self.send("G90").await?;
                    self.send(&format!("G53 G0 Z{}", fmt_num(c.safe_z))).await?;
                    self.send(&format!("G53 G0 X{} Y{}", fmt_num(x), fmt_num(y))).await?;
                    self.send(&format!("G53 G0 Z{}", fmt_num(z))).await?;
                    self.sync().await?;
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
        res
    }

    /// Goes back to where the job stopped, puts the modes back, resumes.
    /// Refuses when the new tool's Z was not set, unless `force`.
    pub(super) async fn tc_continue(&self, force: bool) -> Result<Value> {
        let c = self.tc_config();
        let t = self.inner.tc.lock().unwrap().clone();
        let st = self.inner.ctl.state();
        if st.job.state != JobState::Paused || !matches!(st.job.pause_reason, Some(crate::state::PauseReason::ToolChange { .. })) {
            bail!("no job is waiting at a tool change");
        }
        if st.on_hold() {
            return self.end_hold_only(HOLD_ENDED_AT_TOOL_CHANGE).await;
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
        let mut sent = vec![];
        if c.strategy == TcStrategy::Code {
            sent = self.run_once(&mut run, &c.post_code).await?;
        }
        if matches!(c.strategy, TcStrategy::Standard | TcStrategy::Flexible | TcStrategy::FixedSensor) {
            let [x, y, z] = t.resume_wpos;
            self.send("G21 G90").await?;
            if c.strategy == TcStrategy::FixedSensor {
                self.send(&format!("G53 G0 Z{}", fmt_num(c.safe_z))).await?;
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
        self.sync().await?;
        self.inner.ctl.resume_since(self.since).await?;
        // Before the lock is free: the next tool change sets it again.
        self.inner.tc.lock().unwrap().active = false;
        *run = Default::default();
        drop(run);
        Ok(json!({ "resumed": true, "sent": sent }))
    }
}
