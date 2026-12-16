//! Things that need attention: the persistent alert banner (alarms, a lost
//! connection during a job, errors while pop-ups are off, a first tip), the
//! pop-up notifications and the agent approval dialog.

use super::{display, gate, shell, App, Tab};
use crate::backend::Toast;
use crate::theme::{self, elevation, layout as metrics, motion, radius, space, ty, Tone, T};
use crate::ui_kit::{self, icons::Icon, tone_btn, tone_btn_sized, Choice, Confirm, UndoAction};
use crate::viewport::Preview;
use egui::accesskit::Role;
use egui::{vec2, Align, Align2, Id, Key, Layout, Modifiers, Order, Rect, RichText, Stroke};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use xsender_core::state::{ConnState, MachineState};

/// Widest the alert banner gets.
const BANNER_W: f32 = 520.0;
/// Widest a toast gets.
const TOAST_W: f32 = 330.0;
/// Tone bar on the left of a toast.
const TOAST_BAR_W: f32 = 3.0;
/// Allow in the approval dialog only works this long after it showed, so a
/// click meant for something else cannot approve a move.
pub const APPROVAL_ARM: Duration = Duration::from_millis(800);
/// Approval dialog width and its Allow button.
const APPROVAL_W: f32 = 440.0;
/// The banner's and a toast's leading icon.
const BANNER_ICON: f32 = 18.0;
const TOAST_ICON: f32 = 16.0;
/// Agent operations that move the machine to a place.
const MOVE_OPS: [&str; 7] = ["jog", "jog_continuous", "goto", "goto_zero", "goto_corner", "park", "home"];

/// What the alert banner shows, most urgent first.
#[derive(Clone, Debug, PartialEq)]
enum Banner {
    /// `help` is the controller's own text for the code when the daemon
    /// sent one (alarm 3: "…Re-home to be safe").
    Alarm { code: u32, title: String, help: String },
    /// The connection dropped while a job was being sent.
    Lost { args: Value },
    /// The safety door: open, or closed and ready to resume (`Door:0`).
    Door { closed: bool },
    /// The board reports in inches (`$13=1`): nothing moves until `$13=0`.
    Inches,
    /// Check mode (`$C`): lines are read, nothing moves (C6).
    Check,
    /// The controller sleeps (`$SLP`): a reset wakes it (C6).
    Sleep,
    /// An alarm that may lose position (`loses_position`) was unlocked and
    /// the machine has not homed since: the position is not trusted.
    LimitFollowUp { code: u32 },
    /// An error while pop-ups are off (it would be lost otherwise).
    Error { id: u64, text: String },
    Tip(&'static str),
}

/// A key pressed while the approval dialog is open. There is no Allow key:
/// allowing a move takes a click (or Space on the focused Allow button).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ApprovalKey {
    Deny,
}

fn pending_approvals(status: &Option<Value>) -> Vec<Value> {
    let list = status.as_ref().and_then(|s| s["approvals"].as_array().cloned()).unwrap_or_default();
    list.into_iter().filter(|a| a["state"] == json!("pending")).collect()
}

/// Where an agent's move would end, in work coordinates, when the request
/// says so (jog, goto, goto_zero).
pub(super) fn approval_preview(a: &Value, m: &MachineState, safe_height: f64) -> Option<Preview> {
    let args = &a["args"];
    let w = m.status.wpos;
    let get = |k: &str| args[k].as_f64();
    let keys = ["x", "y", "z"];
    let target = match a["op"].as_str()? {
        "jog" => std::array::from_fn(|i| w[i] + get(keys[i]).unwrap_or(0.0)),
        "goto" if args["relative"].as_bool() == Some(true) => std::array::from_fn(|i| w[i] + get(keys[i]).unwrap_or(0.0)),
        "goto" if args["machine"].as_bool() == Some(true) => std::array::from_fn(|i| get(keys[i]).map(|v| v - m.status.wco[i]).unwrap_or(w[i])),
        "goto" => std::array::from_fn(|i| get(keys[i]).unwrap_or(w[i])),
        "goto_zero" => {
            let axes = args["axes"].as_str().unwrap_or("XY").to_uppercase();
            std::array::from_fn(|i| if axes.contains(["X", "Y", "Z"][i]) { 0.0 } else { w[i] })
        }
        _ => return None,
    };
    let xy_at = approval_path(a).map(|_| xy_height(m, safe_height));
    Some(Preview { from: Some(w), target, xy_at })
}

/// The work Z a `goto` moves X and Y at: the safe height (`safe_height` mm
/// under the top of Z travel, or without homing above the work zero) when the
/// tool is below it, else where the tool is – the same rule as the daemon's
/// lift. Not homed, the daemon refuses the move.
pub(super) fn xy_height(m: &MachineState, safe_height: f64) -> f64 {
    let here = m.status.wpos[2];
    if !m.status.homed && m.setting_f64(22) == Some(0.0) {
        return here.max(safe_height);
    }
    let safe = xsender_core::safety::machine_limits(m).filter(|_| m.status.homed).map(|l| l.max[2] - safe_height - m.status.wco[2]);
    safe.map_or(here, |z| z.max(here))
}

/// What an approval request asks for, in plain words: "Go to", "Go to,
/// relative to here", "Jog".
pub(super) fn approval_action(a: &Value) -> String {
    let op = a["op"].as_str().unwrap_or("");
    let label = crate::backend::op_label(op);
    let args = &a["args"];
    if op == "goto" && args["relative"].as_bool() == Some(true) {
        format!("{label}, relative to here")
    } else if op == "goto" && args["machine"].as_bool() == Some(true) {
        format!("{label}, in machine coordinates")
    } else {
        label.to_string()
    }
}

/// How a requested move gets to its target, when it is not a straight
/// line: `goto` (and `goto_zero`) with X or Y lifts to the safe height
/// first, then moves in X and Y, then Z.
pub(super) fn approval_path(a: &Value) -> Option<&'static str> {
    let args = &a["args"];
    let xy = match a["op"].as_str()? {
        "goto" => !args["x"].is_null() || !args["y"].is_null(),
        "goto_zero" => args["axes"].as_str().unwrap_or("XY").to_uppercase().contains(['X', 'Y']),
        _ => false,
    };
    xy.then_some("Lifts to the safe height, then moves in X and Y, then Z")
}

/// Alarms after which the position is not to be trusted until the machine
/// homes (owner decision Q1): the limits (1, 2), a reset in motion (3),
/// failed homing (6–10) and homing required (11).
fn loses_position(code: u32) -> bool {
    matches!(code, 1..=3 | 6..=11)
}

/// The lost-link banner's warning, in bold: the board goes on with what it
/// has (hazard H4).
const STILL_MOVING: &str = "The machine may still be moving through the lines it already has. Use its emergency stop if it is unsafe.";
/// The door banner while the door is open (C1).
const DOOR_OPEN: &str = "Door open – motion and spindle stopped. Close the door, then Resume.";
const DOOR_CLOSED: &str = "The door is closed. Resume goes on where the machine stopped.";
const CHECK: &str = "The controller reads each line without moving or switching anything on.";
const SLEEP: &str = "Motors and spindle are off. Reset wakes the controller; home before you move it.";
const INCHES: &str = "The board reports in inches ($13=1), so its positions read wrong and xsender will not move it. Switch it to millimetres to go on.";

/// What to do after one of those alarms is unlocked instead of homed. After
/// a hard limit or a reset in motion the position is probably lost, so
/// homing comes before anything else.
pub(super) fn limit_follow_text(code: u32) -> &'static str {
    match code {
        1 => "Jog off the switch, then home again before running: the position may be lost.",
        3 => "The reset stopped a move, so the position may be lost. Home before running.",
        6..=10 => "Homing did not finish. Fix the cause, then home again before running.",
        11 => "The machine was unlocked without homing, so its position is not known. Home before running.",
        _ => "Jog away from the limit, then Home before running.",
    }
}

impl App {
    /// The "position not trusted" mark (owner decision Q1, window only):
    /// set by an alarm that may lose position (`loses_position`), kept
    /// until the machine homes or the person says it is checked ("I
    /// checked – run anyway"). A lost link keeps it: a new link does not
    /// make the position right. A later alarm that loses position replaces
    /// its code; one that does not leaves it.
    ///
    /// A homing counts when its state shows, or when the homed flag comes
    /// back: a classic Grbl board sends no status while it homes.
    pub(super) fn track_limit(&mut self, m: &Option<MachineState>) {
        let Some(m) = m.as_ref().filter(|m| m.connection.state == ConnState::Connected) else { return };
        let homed_before = self.homed_last.replace(m.status.homed);
        match m.status.state.as_str() {
            "Alarm" => {
                if let Some(code) = m.alarm.as_ref().map(|a| a.code).filter(|c| loses_position(*c)) {
                    self.limit_follow = Some(code);
                }
            }
            "Home" => self.limit_follow = None,
            _ if m.status.homed && homed_before == Some(false) => self.limit_follow = None,
            _ => {}
        }
    }

    /// Run, Go to XY and the corners wait while the position is not
    /// trusted (owner decision Q1); `Gate::open` otherwise.
    pub(super) fn position_gate(&self) -> gate::Gate {
        match self.limit_follow {
            Some(code) => gate::Gate::closed(format!("Home first: the position may be wrong after alarm {code}")),
            None => gate::Gate::open(),
        }
    }

    /// `(word, tone)` of the state with the window's own mark: an idle
    /// machine whose position is not trusted reads "Idle · not homed".
    pub(super) fn with_trust(&self, (word, tone): (String, Tone)) -> (String, Tone) {
        if self.limit_follow.is_some() && word == "Idle" { ("Idle · not homed".into(), Tone::Warn) } else { (word, tone) }
    }

    /// The free view column between the cards (x range).
    pub(super) fn view_column(&self) -> (f32, f32) {
        let r = &self.rects;
        let g = metrics::current().gutter;
        let left = r.program.max.x + g;
        let right = if self.narrow { r.view.max.x - g } else { r.machine.min.x - g };
        (left, right.max(left))
    }

    /// Notices a connection lost while a job was being sent, for the banner.
    pub(super) fn track_link(&mut self, m: &Option<MachineState>) {
        let Some(m) = m.as_ref() else { return };
        let connected = m.connection.state == ConnState::Connected;
        // The lost-job warning stays until "I understand", also after a
        // new link: the lines that ran blind are still worth checking (A5).
        if connected {
            self.link = Some((gate::job_active(m), m.connection.target.as_ref().map(shell::connect_args)));
        } else if let Some((true, args)) = self.link.take() {
            self.lost_job = Some(args.unwrap_or(Value::Null));
        }
    }

    fn banner(&self, m: &Option<MachineState>, status: &Option<Value>, mode: &str) -> Option<Banner> {
        if let Some(m) = m.as_ref().filter(|m| m.connection.state == ConnState::Connected && m.status.state == "Alarm") {
            let (code, title, help) = m.alarm.as_ref().map(|a| (a.code, a.title.clone(), a.help.clone())).unwrap_or((0, "Alarm".into(), String::new()));
            return Some(Banner::Alarm { code, title, help });
        }
        if let Some(args) = &self.lost_job {
            return Some(Banner::Lost { args: args.clone() });
        }
        if let Some(m) = m.as_ref().filter(|m| m.connection.state == ConnState::Connected) {
            if m.status.state.starts_with("Door") {
                return Some(Banner::Door { closed: gate::door_closed(m) });
            }
            if xsender_core::safety::reports_inches(m) {
                return Some(Banner::Inches);
            }
            match m.status.state.as_str() {
                "Check" => return Some(Banner::Check),
                "Sleep" => return Some(Banner::Sleep),
                _ => {}
            }
        }
        if let Some(code) = self.limit_follow {
            return Some(Banner::LimitFollowUp { code });
        }
        if mode == "off" {
            let s = self.be.shared.lock().unwrap();
            if let Some(t) = s.notices.iter().rev().find(|t| t.error && t.id > self.banner_error_seen) {
                return Some(Banner::Error { id: t.id, text: t.text.clone() });
            }
        }
        let m = m.as_ref()?;
        let off = self.view.mode() == crate::viewport::VisMode::Off;
        let mut skip = self.tips_dismissed.clone();
        loop {
            let tip = display::banner_tip(m, status, off, &skip)?;
            // The empty program card says this already, bigger (F3).
            // `display` says which tips the empty card covers; `ui_states`
            // pins this.
            let empty_card = status.as_ref().is_none_or(|s| s["file"].is_null()) && self.rects.program.is_positive();
            if !(empty_card && display::covered_by_empty_program_card(tip)) {
                return Some(Banner::Tip(tip));
            }
            skip.push(tip);
        }
    }

    /// The persistent alert banner, centre-top of the view under the toolbar.
    /// It stays until the cause is gone or it is dismissed.
    pub(super) fn alert_banner(&mut self, ctx: &egui::Context, m: &Option<MachineState>, status: &Option<Value>) {
        self.banner_rect = Rect::NOTHING;
        self.inch_modal(ctx);
        let mode = self.cfg()["toast_mode"].as_str().unwrap_or("timed").to_string();
        let Some(b) = self.banner(m, status, &mode) else { return };
        let (left, right) = self.view_column();
        let w = BANNER_W.min(right - left);
        if w < 120.0 {
            return;
        }
        let g = metrics::current().gutter;
        let top = self.rects.banner_anchor.y.max(self.toolbar_rect.max.y + g);
        let at = egui::pos2((left + right) / 2.0, top);
        // `strong`: a second line in bold – what it means and what to do.
        let (title, text, strong, tone, icon) = match &b {
            Banner::Alarm { code, title, help } => {
                let text = if help.trim().is_empty() { display::alarm_help(*code).to_string() } else { help.clone() };
                (format!("Alarm {code} – {title}"), text, None, Tone::Danger, Icon::Warning)
            }
            Banner::Lost { .. } => (
                "Connection lost during a job".to_string(),
                "Sending stopped when the connection dropped. Check the cable or network, then reconnect. Check the work before you run again.".to_string(),
                Some(STILL_MOVING),
                Tone::Danger,
                Icon::Plug,
            ),
            Banner::Door { closed: false } => ("Safety door open".to_string(), DOOR_OPEN.to_string(), None, Tone::Warn, Icon::Warning),
            Banner::Door { closed: true } => ("Safety door closed".to_string(), DOOR_CLOSED.to_string(), None, Tone::Warn, Icon::Info),
            Banner::Inches => ("Machine reports in inches".to_string(), INCHES.to_string(), None, Tone::Warn, Icon::Warning),
            Banner::Check => ("Check mode".to_string(), CHECK.to_string(), None, Tone::Warn, Icon::Info),
            Banner::Sleep => ("Controller asleep".to_string(), SLEEP.to_string(), None, Tone::Warn, Icon::Info),
            Banner::Error { text, .. } => ("Error".to_string(), text.clone(), Some(super::notices::ERROR_NEXT), Tone::Danger, Icon::Warning),
            Banner::LimitFollowUp { code } => (format!("After alarm {code}"), limit_follow_text(*code).to_string(), None, Tone::Warn, Icon::Warning),
            Banner::Tip(t) => ("Tip".to_string(), t.to_string(), None, Tone::Primary, Icon::Info),
        };
        let edge = ui_kit::tone_color(tone);
        let urgent = tone == Tone::Danger;
        let frame = egui::Frame::new()
            .fill(T.panel)
            .stroke(Stroke::new(2.0, edge))
            .corner_radius(radius::LG)
            .inner_margin(egui::Margin::same(space::M as i8))
            .shadow(elevation::e3());
        let r = egui::Area::new(Id::unique("alert_banner")).fixed_pos(at).pivot(Align2::CENTER_TOP).order(Order::Foreground).show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(w - 2.0 * space::M);
                ui.horizontal_top(|ui| {
                    let (ir, _) = ui.allocate_exact_size(vec2(BANNER_ICON, BANNER_ICON), egui::Sense::hover());
                    crate::ui_kit::icons::paint(ui.painter(), ir, icon, edge);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&title).text_style(ty::title()).color(if urgent { T.err } else { T.text }));
                        ui.label(RichText::new(&text).color(T.text));
                        if let Some(s) = strong {
                            ui.label(RichText::new(s).strong().color(T.text));
                        }
                        ui.add_space(space::XS);
                        ui.horizontal_wrapped(|ui| self.banner_actions(ui, &b, m.as_ref()));
                    });
                });
            })
            .response
        });
        let resp = r.inner;
        ui_kit::a11y::name(&resp, Role::Alert, &title);
        ui_kit::a11y::live(&resp, urgent);
        // Its bounds, so assistive tools (and tests) find what is inside it.
        let b = resp.rect;
        ctx.accesskit_node_builder(resp.id, |n| {
            n.set_bounds(egui::accesskit::Rect { x0: b.min.x.into(), y0: b.min.y.into(), x1: b.max.x.into(), y1: b.max.y.into() });
        });
        self.banner_rect = resp.rect;
    }

    fn banner_actions(&mut self, ui: &mut egui::Ui, b: &Banner, m: Option<&MachineState>) {
        match b {
            Banner::Alarm { code, .. } => {
                // One correct next step per alarm. Homing for the alarms it
                // clears (`gate::home_clears`: 11, a reset in motion, a
                // failed homing) when the machine homes – the same rule as
                // the top bar and the keys (L-8, UX-M4).
                let home = self.frame_machine.as_ref().map(gate::can_home).unwrap_or_else(|| gate::Gate::closed("Connect a machine first"));
                let homing_off = self.frame_machine.as_ref().is_some_and(|m| *code != 11 && !gate::homing_enabled(m));
                match code {
                    c if gate::home_clears(*c) && !homing_off => {
                        let g = home;
                        let r = tone_btn(ui, "Home now", Tone::Primary, g.allowed());
                        let r = if g.allowed() { r.on_hover_text("Home the machine; keep clear") } else { g.explain(r) };
                        if r.clicked() {
                            self.be.call("home", json!({}));
                        }
                    }
                    1 | 2 => {
                        let r = tone_btn(ui, "Unlock and jog away", Tone::Warn, true).on_hover_text("Unlock, and switch jogging to the Precise preset");
                        if r.clicked() {
                            self.be.call("unlock", json!({}));
                            self.select_preset("precise");
                            self.panel_hidden = false;
                            self.switch_tab(Tab::Control);
                            self.reveal_jog_pad = true;
                        }
                    }
                    _ => {
                        if tone_btn(ui, "Unlock", Tone::Warn, true).clicked() {
                            self.be.call("unlock", json!({}));
                        }
                    }
                }
                if ui_kit::btn_sm(ui, "Details", true).on_hover_text("Open the alarm text in Info").clicked() {
                    self.panel_hidden = false;
                    self.switch_tab(Tab::Info);
                    self.info_page = "Overview";
                }
            }
            Banner::LimitFollowUp { .. } => {
                // The mark waits for the homing itself (`track_limit`), not
                // for this click: the homing can still fail.
                let g = self.frame_machine.as_ref().map(gate::machine_free).unwrap_or_else(|| gate::Gate::closed("Connect a machine first"));
                let r = g.explain(tone_btn(ui, "Home now", Tone::Primary, g.allowed()));
                if r.clicked() {
                    self.be.call("home", json!({}));
                }
                // No plain Dismiss: clearing the mark is a decision, and it
                // says so. It runs nothing by itself.
                let r = ui_kit::btn_sm(ui, "I checked – run anyway", true).on_hover_text("The position is right: allow Run and Go to without homing");
                if r.clicked() {
                    self.limit_follow = None;
                }
            }
            Banner::Lost { args } => {
                let linked = m.is_some_and(|m| m.connection.state == ConnState::Connected);
                if !args.is_null() && !linked && tone_btn(ui, "Reconnect", Tone::Primary, !self.be.busy("connect")).clicked() {
                    self.connect(args.clone());
                }
                if ui_kit::btn_sm(ui, "I understand", true).clicked() {
                    self.lost_job = None;
                }
            }
            Banner::Door { .. } => {
                // The same go-on as the top bar: cycle start, or the job's
                // resume; open only at `Door:0` (`gate::can_resume`).
                if let Some(m) = m {
                    let g = self.go_on(m).gate().cloned().unwrap_or_else(gate::Gate::open);
                    if g.explain(tone_btn(ui, "Resume", Tone::Ok, g.allowed())).clicked() {
                        self.resume(m);
                    }
                }
            }
            Banner::Check => {
                // Leaving check mode resets the board: not in the middle of a checked job.
                let busy = m.is_some_and(gate::job_active);
                let g = if busy { gate::Gate::closed("Wait for the check to finish, or stop it") } else { gate::Gate::open() };
                let r = g.explain(tone_btn(ui, "Leave check mode", Tone::Primary, g.allowed()));
                if r.on_hover_text("Send $C: the controller leaves check mode and resets").clicked() {
                    self.be.call("console_send", json!({ "line": "$C" }));
                }
            }
            Banner::Sleep => {
                let r = tone_btn(ui, "Reset", Tone::Primary, true).on_hover_text("Soft reset wakes the controller; home before you move it");
                if r.clicked() {
                    self.be.call("soft_reset", json!({}));
                }
            }
            Banner::Inches => {
                let g = m.map(gate::machine_quiet).unwrap_or_else(|| gate::Gate::closed("Connect a machine first"));
                if g.explain(tone_btn(ui, "Send $13=0", Tone::Primary, g.allowed())).clicked() {
                    self.inch_ask = true;
                }
            }
            Banner::Error { id, .. } => {
                if ui_kit::btn_sm(ui, "Dismiss", true).clicked() {
                    self.banner_error_seen = *id;
                }
                if ui_kit::btn_sm(ui, "All notifications", true).clicked() {
                    self.banner_error_seen = *id;
                    self.notices_open = true;
                }
            }
            Banner::Tip(t) => {
                if ui_kit::btn_sm(ui, "Got it", true).clicked() {
                    self.tips_dismissed.push(t);
                }
            }
        }
    }

    /// "Switch the machine to millimetres?" before `$13=0` goes out; the
    /// safe answer has the focus.
    fn inch_modal(&mut self, ctx: &egui::Context) {
        if !self.inch_ask {
            return;
        }
        let c = Confirm {
            id: "inch_switch",
            title: "Switch the machine to millimetres?",
            body: "Sends $13=0: the board reports in millimetres from now on. xsender reads the work offsets again before anything moves; check your work zero after.",
            safe: "Keep inches",
            risky: "Switch to mm",
            risky_tone: Tone::Primary,
        };
        match ui_kit::confirm_modal(ctx, &c) {
            Choice::Open => {}
            Choice::Safe => self.inch_ask = false,
            Choice::Risky => {
                self.inch_ask = false;
                // The state may have changed while the question was open.
                if self.frame_machine.as_ref().is_some_and(|m| gate::machine_quiet(m).allowed()) {
                    self.be.call("settings_set", json!({ "key": 13, "value": "0" }));
                }
            }
        }
    }

    /// Pop-up notifications, stacked under the view toolbar (and the banner
    /// and the tool-change card) at the right of the view, in both layouts.
    /// Errors are never lost: with pop-ups
    /// off they go to the banner, and every notice stays in the Notifications
    /// list.
    pub(super) fn toasts(&mut self, ctx: &egui::Context, m: &Option<MachineState>) {
        let now = Instant::now();
        self.undo.retain(|u| !u.toast.expired(now));
        let cfg = self.cfg();
        let mode = cfg["toast_mode"].as_str().unwrap_or("timed").to_string();
        let secs = cfg["toast_seconds"].as_f64().unwrap_or(5.0) as f32;
        let toasts = {
            let mut s = self.be.shared.lock().unwrap();
            match mode.as_str() {
                "off" => s.toasts.clear(),
                "until_closed" => {}
                _ => s.toasts.retain(|t| now.duration_since(t.at).as_secs_f32() < if t.error { secs.max(10.0) } else { secs }),
            }
            s.toasts.clone()
        };
        if toasts.is_empty() && self.undo.is_empty() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(250));
        let g = metrics::current().gutter;
        // In both layouts under the view toolbar (and the banner and the
        // tool-change card), at the right of the view column: in the narrow
        // layout too, so they never cover the jog pad and the DRO (UX-L6).
        let (left, right) = self.view_column();
        let width = TOAST_W.min(right - left);
        // Under the tool-change card when they would share columns.
        let tc = self.tc_rect.is_positive() && self.tc_rect.max.x > right - width && self.tc_rect.min.x < right;
        let tc_below = if tc { self.tc_rect.max.y + g } else { f32::MIN };
        let below = [self.rects.toast_anchor.y, self.toolbar_rect.max.y + g, self.banner_rect.max.y + g, tc_below].into_iter().fold(f32::MIN, f32::max);
        let (anchor, pivot) = (egui::pos2(right, below), self.rects.toast_pivot);
        let area = egui::Area::new(Id::unique("toasts")).fixed_pos(anchor).pivot(pivot).order(Order::Foreground).accessible_name("Pop-up notifications");
        area.show(ctx, |ui| {
            ui.set_width(width);
            let mut i = 0;
            while i < self.undo.len() {
                // Undo waits while zero may not change on its axes, and
                // says why.
                let g = match m.as_ref() {
                    Some(m) => self.zero_gate_now(m, &self.undo[i].zero.axis_letters()),
                    None => gate::Gate::closed("Connect a machine first"),
                };
                match ui_kit::undo_toast(ui, &self.undo[i].toast, width - 2.0 * space::M, &g) {
                    UndoAction::Undo => {
                        let u = self.undo.remove(i);
                        if let Some(m) = m.as_ref() {
                            self.undo_zero(&u.zero, m);
                        }
                    }
                    UndoAction::Dismiss => {
                        self.undo.remove(i);
                    }
                    UndoAction::None => i += 1,
                }
                ui.add_space(space::S - ui.spacing().item_spacing.y);
            }
            for t in toasts.iter().rev() {
                self.toast(ui, t, width);
                ui.add_space(space::S - ui.spacing().item_spacing.y);
            }
            let rect = ui.min_rect();
            ui.ctx().accesskit_node_builder(ui.unique_id(), |n| {
                n.set_bounds(egui::accesskit::Rect { x0: rect.min.x.into(), y0: rect.min.y.into(), x1: rect.max.x.into(), y1: rect.max.y.into() });
            });
        });
    }

    /// One toast: tone bar, glyph, "Error:/Done:/Info:" prefix, the text and
    /// a close button. Fades in unless motion is reduced.
    fn toast(&mut self, ui: &mut egui::Ui, t: &Toast, width: f32) {
        let (c, icon, prefix) = match t.kind {
            "error" => (T.err, Icon::Warning, "Error:"),
            "success" => (T.ok, Icon::Check, "Done:"),
            _ => (T.accent, Icon::Info, "Info:"),
        };
        let enter = motion::base();
        let alpha = if enter > 0.0 { (t.at.elapsed().as_secs_f32() / enter).clamp(0.0, 1.0) } else { 1.0 };
        if alpha < 1.0 {
            ui.ctx().request_repaint();
        }
        let close = metrics::current().small_h;
        let pad = space::S as i8;
        let r = ui
            .scope(|ui| {
                ui.set_opacity(alpha);
                egui::Frame::new()
                    .fill(T.panel)
                    .stroke(Stroke::new(1.0, T.border))
                    .corner_radius(radius::LG)
                    .inner_margin(egui::Margin { left: pad + (TOAST_BAR_W + space::XXS) as i8, right: pad, top: pad, bottom: pad })
                    .shadow(elevation::e2())
                    .show(ui, |ui| {
                        let inner = width - 2.0 * space::S - TOAST_BAR_W - space::XXS;
                        ui.set_width(inner);
                        ui.horizontal_top(|ui| {
                            let (ir, _) = ui.allocate_exact_size(vec2(TOAST_ICON, TOAST_ICON), egui::Sense::hover());
                            crate::ui_kit::icons::paint(ui.painter(), ir, icon, c);
                            let text_w = (inner - TOAST_ICON - close - 2.0 * ui.spacing().item_spacing.x).max(40.0);
                            ui.allocate_ui_with_layout(vec2(text_w, 0.0), Layout::top_down(Align::Min), |ui| {
                                ui.set_max_width(text_w);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(prefix).strong().color(c));
                                    ui.label(RichText::new(&t.text).color(T.text));
                                });
                            });
                            if ui_kit::icon_btn(ui, Icon::Close, "Dismiss notification", true).clicked() {
                                self.be.shared.lock().unwrap().toasts.retain(|x| x.id != t.id);
                            }
                        });
                    })
                    .response
            })
            .inner;
        let bar = Rect::from_min_max(r.rect.min, egui::pos2(r.rect.min.x + TOAST_BAR_W, r.rect.max.y));
        let rr = radius::LG;
        ui.painter().rect_filled(bar, egui::CornerRadius { nw: rr, sw: rr, ne: 0, se: 0 }, c.gamma_multiply(alpha));
        ui_kit::a11y::live(&r, t.error);
    }

    /// Takes Enter while an approval is waiting, before the shortcuts run:
    /// with nothing focused, Enter denies; a focused dialog button gets Enter
    /// itself. Shift+Enter (the Run key) is taken so it never starts a job
    /// from here, and allows nothing. While a text box has the keyboard the
    /// keys stay with it (Enter sends the console line, not a Deny).
    pub(super) fn approval_keys(&mut self, ctx: &egui::Context, status: &Option<Value>) {
        self.approval_key = None;
        if pending_approvals(status).is_empty() || ctx.text_edit_focused() || self.typing {
            return;
        }
        let focused = ctx.memory(|mem| mem.focused().is_some());
        self.approval_key = ctx.input_mut(|i| {
            // Shift first: the plain pattern also matches Shift+Enter.
            if i.consume_key(Modifiers::SHIFT, Key::Enter) {
                None
            } else if !focused && i.consume_key(Modifiers::NONE, Key::Enter) {
                Some(ApprovalKey::Deny)
            } else {
                None
            }
        });
    }

    /// The ghost target for the first waiting approval, for the 3D view.
    pub(super) fn approval_target(&self, status: &Option<Value>, m: &Option<MachineState>) -> Option<Preview> {
        let a = pending_approvals(status).into_iter().next()?;
        approval_preview(&a, m.as_ref()?, self.safe_height())
    }

    /// The safe height (mm under the top of Z travel) the daemon lifts to.
    pub(super) fn safe_height(&self) -> f64 {
        self.cfg()["safe_height"].as_f64().unwrap_or(5.0)
    }

    /// Agent requests as a modal dialog on a scrim (the safety buttons stay
    /// above it). Deny has the focus and is on the left; Allow arms after
    /// `APPROVAL_ARM` and only while the machine is free, and has no key.
    /// Enter denies.
    pub(super) fn approvals(&mut self, ctx: &egui::Context, status: &Option<Value>, m: &Option<MachineState>) {
        let pending = pending_approvals(status);
        let ids: Vec<u64> = pending.iter().filter_map(|a| a["id"].as_u64()).collect();
        self.approval_seen.retain(|id, _| ids.contains(id));
        let Some(a) = pending.first() else { return };
        let id = a["id"].as_u64().unwrap_or(0);
        let first = !self.approval_seen.contains_key(&id);
        if first {
            // The person may be looking at another window (the agent's
            // terminal): bring this one up, ask for attention, sound a cue.
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Critical));
            self.be.shared.lock().unwrap().cues.push("approval");
        }
        let shown = *self.approval_seen.entry(id).or_insert_with(Instant::now);
        let since = shown.elapsed();
        let armed = since >= APPROVAL_ARM;
        if !armed {
            ctx.request_repaint_after(APPROVAL_ARM - since);
        }
        let op = a["op"].as_str().unwrap_or("");
        let free = m.as_ref().map(|m| self.approval_gate(op, &a["args"], m)).unwrap_or_else(|| gate::Gate::closed("The machine state is not known yet"));
        let can_allow = armed && free.allowed();
        let title = if MOVE_OPS.contains(&op) { "Agent wants to move the machine".to_string() } else { format!("Agent wants to: {}", crate::backend::op_label(op)) };

        if let Some(ApprovalKey::Deny) = self.approval_key.take() {
            self.be.call("deny", json!({ "id": id }));
            return;
        }

        let mid = Id::unique("approval_modal");
        let area = egui::Modal::default_area(mid).role(Role::AlertDialog).accessible_name(&title);
        let frame = theme::card_frame().shadow(elevation::e3()).inner_margin(egui::Margin::same(space::L as i8));
        egui::Modal::new(mid).area(area).frame(frame).backdrop_color(elevation::scrim()).show(ctx, |ui| {
            ui.set_width(APPROVAL_W);
            let t = ui.label(RichText::new(&title).text_style(ty::heading()).color(T.text));
            ui_kit::a11y::heading_named(&t, 2, &title);
            if pending.len() > 1 {
                ui.label(RichText::new(format!("Request 1 of {}", pending.len())).small().color(T.dim));
            }
            ui.add_space(space::S);
            self.approval_facts(ui, a, m);
            // The agent's own words and the raw call, for whoever wants them.
            egui::CollapsingHeader::new("Details").id_salt(("approval_details", id)).default_open(false).show(ui, |ui| {
                if let Some(summary) = a["summary"].as_str().filter(|t| !t.is_empty()) {
                    ui.label(RichText::new(summary).text_style(egui::TextStyle::Small).color(T.dim));
                }
                ui.label(RichText::new(format!("{op} {}", a["args"])).text_style(crate::theme::ty::mono_small()).color(T.dim));
            });
            ui.add_space(space::L);
            let size = metrics::current().safety_btn;
            ui.horizontal(|ui| {
                let deny = tone_btn_sized(ui, "Deny", Tone::Neutral, true, size);
                if first {
                    deny.request_focus();
                }
                if deny.clicked() {
                    self.be.call("deny", json!({ "id": id }));
                }
                // The two denies together, Allow last and apart (F1).
                if pending.len() > 1 {
                    // Denying is the safe choice: neutral, not red.
                    if tone_btn(ui, "Deny all", Tone::Neutral, true).clicked() {
                        for d in &ids {
                            self.be.call("deny", json!({ "id": d }));
                        }
                    }
                }
                ui.add_space(space::L);
                let allow = tone_btn_sized(ui, "Allow", Tone::Ok, can_allow, size);
                let allow = if !armed { ui_kit::tip(allow, "Allow unlocks in a moment") } else { free.explain(allow) };
                if allow.clicked() && can_allow {
                    self.be.call("approve", json!({ "id": id }));
                }
            });
            ui.label(RichText::new("Enter denies · Allow needs a click").small().color(T.dim));
        });
    }

    /// Key-value summary of a request in plain words: target in axis
    /// colours, from where, how far, and what the agent asks for. The raw
    /// call stays in the collapsed Details.
    fn approval_facts(&self, ui: &mut egui::Ui, a: &Value, m: &Option<MachineState>) {
        let preview = m.as_ref().and_then(|m| approval_preview(a, m, self.safe_height()));
        egui::Grid::new("approval_facts").num_columns(2).spacing(vec2(space::M, space::XS)).show(ui, |ui| {
            let key = |ui: &mut egui::Ui, k: &str| {
                ui.label(RichText::new(k).color(T.dim));
            };
            if let Some(p) = preview {
                let xyz = |ui: &mut egui::Ui, v: [f64; 3], coloured: bool| {
                    ui.horizontal(|ui| {
                        for (i, ax) in ["X", "Y", "Z"].iter().enumerate() {
                            let c = if coloured { T.axis[i] } else { T.dim };
                            ui.label(RichText::new(*ax).strong().color(c));
                            ui.label(RichText::new(format!("{:.3}", v[i])).monospace().color(T.text));
                        }
                    });
                };
                // Work coordinates, said out loud: a wrong work zero is the
                // usual reason a target is not where the person expects.
                key(ui, "Target (work, mm)");
                xyz(ui, p.target, true);
                ui.end_row();
                if let Some(from) = p.from {
                    key(ui, "From (work, mm)");
                    xyz(ui, from, false);
                    ui.end_row();
                    let d = (0..3).map(|i| (p.target[i] - from[i]).powi(2)).sum::<f64>().sqrt();
                    key(ui, "Straight-line distance");
                    ui.label(RichText::new(format!("{d:.3} mm")).monospace().color(T.text));
                    ui.end_row();
                    if let Some(path) = approval_path(a) {
                        key(ui, "Path");
                        ui.label(RichText::new(path).color(T.text));
                        ui.end_row();
                    }
                }
            }
            key(ui, "Action");
            ui.label(RichText::new(approval_action(a)).color(T.text));
            ui.end_row();
            key(ui, "Asked");
            ui.label(RichText::new(format!("{:.0} s ago", a["age_s"].as_f64().unwrap_or(0.0))).color(T.text));
            ui.end_row();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The preview shows the lift that the daemon makes.
    #[test]
    fn without_homing_the_move_is_at_the_safe_height_above_work_zero() {
        let mut m = MachineState::default();
        m.settings.insert(22, "0".into());
        m.status.wpos = [0.0, 0.0, 1.0];
        assert_eq!(xy_height(&m, 10.0), 10.0);
        m.status.wpos[2] = 30.0;
        assert_eq!(xy_height(&m, 10.0), 30.0, "never down");
    }
}
