//! Tools › Calibrate: movement tuning (steps per mm) and XY squaring, as
//! numbered steps in the panel, each with its own small jog pad.
//!
//! A helper move runs once (Redo arms it again), and only when the machine
//! has room for all of it: the daemon shortens a jog that would pass the
//! travel limit, and a shortened move would make the measured steps per mm
//! wrong (hazard rows in `docs/hazards.md`, plan items D2 and A2b). It counts
//! as done once its jog answered, and the next one waits for a status report
//! newer than that answer: the room is checked from the position.
//!
//! The worked-out steps per mm carry the axis and distances they were worked
//! out for; the page shows them, and Save and Undo write them, only while
//! the steps above still say the same (fix card F2, hazard H78).

use super::control::gated_btn;
use super::gate::{self, Gate};
use super::{btn, App, Tab};
use crate::backend::Shared;
use crate::theme::{layout, section, ty, Tone, T};
use crate::ui_kit;
use egui::RichText;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use xsender_core::state::MachineState;

/// Feed of the movement-tuning move and the helper jogs, mm/min.
const TUNING_FEED: f64 = 1000.0;
/// Feed of the squaring corner moves, mm/min.
const SQUARING_FEED: f64 = 1500.0;
/// A new steps per mm further than this share from the current one asks
/// first: a misread tape gives such a jump more often than a real fault.
const BIG_STEPS_CHANGE: f64 = 0.05;
/// Firmware setting of the X steps per mm; Y and Z follow.
const STEPS_PER_MM_KEY: u32 = 100;
/// Slot of the worked-out steps per mm, with the request it answers.
const TUNING_SLOT: &str = "tuning";
/// Slot with the link's count of interruptions and its status report count
/// at the last helper jog's answer, as `[interruptions, seq]`: the position
/// counts from a newer report (`ReportMark::newer`).
const JOG_ANSWERED_AT: &str = crate::backend::JOG_ANSWERED_AT_SLOT;
/// The busy key of every jog call.
const JOG_OP: &str = "jog";

/// Which way along an axis a helper move goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Toward {
    Plus,
    Minus,
}

impl Toward {
    fn sign(self) -> f64 {
        match self {
            Toward::Plus => 1.0,
            Toward::Minus => -1.0,
        }
    }

    fn mark(self) -> &'static str {
        match self {
            Toward::Plus => "+",
            Toward::Minus => "−",
        }
    }
}

/// Where a one-shot helper move is.
#[derive(Clone, PartialEq, Debug)]
pub enum Leg {
    /// Not sent (again, after Redo or a failed jog).
    Armed,
    /// Sent; its own jog call tells when it ends.
    Sent(MoveCall),
    /// The jog answered: the machine moved.
    Done,
}

/// What became of the helper move that was sent.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum MoveNews {
    Running,
    Answered,
    /// The jog ended without an answer: it failed (its error is a toast).
    Failed,
}

/// The jog call of one helper move, and how it ended. Every jog call shares
/// the backend's busy key, so a helper jog of the pad that ends first must
/// not read as the end of this move (review "Re-review safety" m4).
#[derive(Clone, Debug)]
pub struct MoveCall(Arc<Mutex<MoveNews>>);

impl MoveCall {
    fn new() -> MoveCall {
        MoveCall(Arc::new(Mutex::new(MoveNews::Running)))
    }

    fn news(&self) -> MoveNews {
        *self.0.lock().unwrap()
    }
}

/// One call is equal only to itself.
impl PartialEq for MoveCall {
    fn eq(&self, other: &MoveCall) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// Hands a helper move's answer to its [`MoveCall`]. The backend runs the
/// answer closure only on success and drops it, unrun, when the call fails;
/// so a drop while still running means the jog failed.
struct AnswerOnDrop(MoveCall);

impl AnswerOnDrop {
    fn answered(self) {
        *self.0 .0.lock().unwrap() = MoveNews::Answered;
    }
}

impl Drop for AnswerOnDrop {
    fn drop(&mut self) {
        let mut news = self.0 .0.lock().unwrap();
        if *news == MoveNews::Running {
            *news = MoveNews::Failed;
        }
    }
}

/// Where the "Save new steps per mm" step is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SaveStep {
    /// Nothing asked yet.
    Idle,
    /// A change over `BIG_STEPS_CHANGE` waits for "Yes, save".
    Asking,
    /// Undo wrote this value back.
    Undone(f64),
}

pub struct Tuning {
    pub axis: char,
    pub toward: Toward,
    pub distance: f64,
    pub measured: f64,
    /// The move of step 3; Redo arms it again.
    pub leg: Leg,
    pub save: SaveStep,
}

impl Tuning {
    /// 0, 1 or 2 for X, Y or Z. The axis comes only from the X, Y and Z
    /// choices and the firmware page's X–Z groups.
    fn axis_index(&self) -> usize {
        match self.axis {
            'Y' => 1,
            'Z' => 2,
            _ => 0,
        }
    }

    /// What the worked-out steps per mm depend on: a change to any of them
    /// makes a shown result belong to another measurement.
    fn inputs(&self) -> (char, Toward, f64, f64) {
        (self.axis, self.toward, self.distance, self.measured)
    }

    /// The `calibrate_steps` request for the steps as they are now.
    fn request(&self) -> Value {
        json!({ "axis": self.axis.to_string(), "commanded_mm": self.distance, "measured_mm": self.measured })
    }

    /// Whether the answer `r` was worked out for the axis and distances on
    /// the page now: an answer for another axis, or for a Measured distance
    /// since changed, is never shown, saved or undone.
    fn answers(&self, r: &Value) -> bool {
        let req = self.request();
        ["axis", "commanded_mm", "measured_mm"].iter().all(|k| r[*k] == req[*k])
    }
}

/// The firmware setting of the steps per mm of `axis` ("X", "Y" or "Z").
fn steps_key(axis: &str) -> Option<u32> {
    ["X", "Y", "Z"].iter().position(|a| *a == axis).map(|i| STEPS_PER_MM_KEY + i as u32)
}

pub struct Squaring {
    pub width: f64,
    pub height: f64,
    pub x: Toward,
    pub y: Toward,
    /// Corner moves done in this round, 0 to 4; at 4 the tool is back at
    /// point 1 and Redo starts a new round.
    pub moves_done: usize,
    /// The call of the next corner move, sent and not ended yet.
    pub sent: Option<MoveCall>,
    pub diag_a: f64,
    pub diag_b: f64,
}

impl Squaring {
    /// The corner the tool is at (1 to 4).
    fn point(&self) -> usize {
        self.moves_done % 4 + 1
    }

    /// The relative X and Y of the next corner move: 1 → 2 along X, 2 → 3
    /// along Y, 3 → 4 back along X, 4 → 1 back along Y.
    fn next_move(&self) -> [f64; 3] {
        let (w, h) = (self.width * self.x.sign(), self.height * self.y.sign());
        match self.moves_done % 4 {
            0 => [w, 0.0, 0.0],
            1 => [0.0, h, 0.0],
            2 => [-w, 0.0, 0.0],
            _ => [0.0, -h, 0.0],
        }
    }
}

/// Whether a helper move fits inside the machine travel.
#[derive(Clone, PartialEq, Debug)]
pub(super) enum Room {
    Fits,
    /// The move would pass the travel limit; the reason names it.
    Short(String),
    /// The travel cannot be placed, so nothing was checked (and the daemon
    /// does not shorten the move either); the text says so.
    Unknown(&'static str),
}

const ROOM_NOT_HOMED: &str = "xsender cannot check the room to the travel limit: the machine is not homed. Make sure the move has room.";
const ROOM_NO_TRAVEL: &str = "xsender cannot check the room to the travel limit: the board has not told its travel ($130–$132). Make sure the move has room.";

/// Whether the relative move `delta` (mm) fits from the machine position.
/// The travel is the daemon's own jog limit (`safety::jog_limits`) and the
/// fit is its own `clamp_jog`, so a move this allows is never shortened.
pub(super) fn room_for(m: &MachineState, delta: [f64; 3]) -> Room {
    let Some(limits) = xsender_core::safety::jog_limits(m) else {
        // Only the words differ: why the daemon has no travel to keep to.
        let homing_waits = gate::homing_enabled(m) && !m.status.homed;
        return Room::Unknown(if homing_waits { ROOM_NOT_HOMED } else { ROOM_NO_TRAVEL });
    };
    let fits = xsender_core::safety::clamp_jog(m.status.mpos, delta, Some(limits));
    match (0..3).find(|&i| fits[i] != delta[i]) {
        None => Room::Fits,
        Some(i) => {
            let toward = if delta[i] > 0.0 { Toward::Plus } else { Toward::Minus };
            Room::Short(format!(
                "Not enough room: {}{} {} mm would pass the travel limit ({:.1} mm left). Jog back or choose the other direction",
                ['X', 'Y', 'Z'][i],
                toward.mark(),
                delta[i].abs(),
                fits[i].abs()
            ))
        }
    }
}

/// The gate of a one-shot helper move: a free machine, not done yet
/// (`done` says why), a settled position (`settling` says why not), and
/// room for it.
fn move_gate(free: &Gate, done: Option<&str>, settling: Option<&str>, room: &Room) -> Gate {
    if !free.allowed() {
        return free.clone();
    }
    if let Some(why) = done.or(settling) {
        return Gate::closed(why);
    }
    match room {
        Room::Short(why) => Gate::closed(why.as_str()),
        Room::Fits | Room::Unknown(_) => Gate::open(),
    }
}

/// The change from `current` to `new` steps per mm in words, as "800 →
/// 862.4, +7.8 %".
fn steps_change(current: f64, new: f64) -> String {
    let pct = (new - current) / current * 100.0;
    let sign = if pct < 0.0 { "−" } else { "+" };
    format!("{current} → {new}, {sign}{:.1} %", pct.abs())
}

/// A change this big asks before it is written.
fn big_steps_change(current: f64, new: f64) -> bool {
    current > 0.0 && ((new - current) / current).abs() > BIG_STEPS_CHANGE
}

/// What a `calibrate_steps` answer `r` that wrote the firmware says, as
/// "X steps per mm saved in the firmware: 800 → 808 ($100)."; none when it
/// wrote nothing.
fn steps_saved(r: &Value) -> Option<String> {
    if r["applied"] != json!(true) {
        return None;
    }
    let axis = r["axis"].as_str()?;
    let key = steps_key(axis)?;
    Some(format!("{axis} steps per mm saved in the firmware: {} → {} (${key}).", r["current"].as_f64()?, r["new"].as_f64()?))
}

/// After a firmware write: the firmware page reads its rows again.
fn reload_firmware_settings(s: &mut Shared, _: &Value) {
    s.slots.remove("settings");
}

/// Which status report, on which link: the report count starts again at 0
/// on every link, when the board's count of interruptions goes up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct ReportMark {
    interruptions: u64,
    seq: u64,
}

impl ReportMark {
    fn of(m: &MachineState) -> ReportMark {
        ReportMark { interruptions: m.interruptions, seq: m.status.seq }
    }

    /// The report the window has now; none without a status.
    fn in_status(s: &Shared) -> Option<ReportMark> {
        let m = &s.status.as_ref()?["machine"];
        // Both default to 0 as in `MachineState` (serde defaults).
        Some(ReportMark { interruptions: m["interruptions"].as_u64().unwrap_or(0), seq: m["status"]["seq"].as_u64().unwrap_or(0) })
    }

    fn from_slot(v: &Value) -> Option<ReportMark> {
        Some(ReportMark { interruptions: v.get(0)?.as_u64()?, seq: v.get(1)?.as_u64()? })
    }

    /// Whether this report came after `then`. A higher count is newer. A
    /// lower one is newer only on a later link (more interruptions), whose
    /// count started again at 0: on the same link a frame can still show a
    /// report from before an answer stored while it was drawn, and a stop
    /// or an alarm raises the interruptions while the count goes on.
    fn newer(self, then: ReportMark) -> bool {
        self.seq > then.seq || (self.interruptions > then.interruptions && self.seq < then.seq)
    }
}

/// After any helper jog answered: the position counts from the next report.
fn note_jog_answer(s: &mut Shared) {
    // Without a status there is no report to wait for: the next one counts.
    match ReportMark::in_status(s) {
        Some(at) => s.slots.insert(JOG_ANSWERED_AT.into(), json!([at.interruptions, at.seq])),
        None => s.slots.remove(JOG_ANSWERED_AT),
    };
}

/// Forgets the last helper jog's answer: the link it was on has ended
/// (no daemon, or no machine link). A new daemon starts its counts again,
/// so its reports could not be told apart from the old ones.
pub(super) fn forget_jog_answer(s: &mut Shared) {
    s.slots.remove(JOG_ANSWERED_AT);
}

/// A number field that only takes typed values: a stray drag does not
/// change it (plan item A2).
fn typed_mm(ui: &mut egui::Ui, value: &mut f64, range: std::ops::RangeInclusive<f64>, label: egui::Id) -> egui::Response {
    ui.add(egui::DragValue::new(value).range(range).speed(0.0).max_decimals(3).suffix(" mm")).labelled_by(label)
}

impl App {
    /// Opens movement tuning on Tools › Calibrate, with `axis` chosen (X
    /// when none). The firmware page's buttons come here too.
    pub(super) fn open_calibration(&mut self, axis: Option<char>) {
        let a = axis.unwrap_or('X');
        self.tuning = Some(Tuning { axis: a, toward: Toward::Plus, distance: 100.0, measured: 100.0, leg: Leg::Armed, save: SaveStep::Idle });
        self.squaring = None;
        self.be.shared.lock().unwrap().slots.remove(TUNING_SLOT);
        self.show_calibrate_page();
    }

    /// Opens XY squaring on Tools › Calibrate.
    pub(super) fn open_squaring(&mut self) {
        self.squaring = Some(Squaring { width: 100.0, height: 100.0, x: Toward::Plus, y: Toward::Plus, moves_done: 0, sent: None, diag_a: 141.42, diag_b: 141.42 });
        self.tuning = None;
        self.be.shared.lock().unwrap().slots.remove("squaring");
        self.show_calibrate_page();
    }

    fn show_calibrate_page(&mut self) {
        self.tool_page = "Calibrate";
        self.switch_tab(Tab::Tools);
    }

    /// Tools › Calibrate: the two helpers, and the steps of the open one.
    pub(super) fn calibrate_page(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let free = gate::machine_free(m);
        section(ui, "Calibrate");
        ui_kit::inset(ui, Tone::Neutral, |ui| {
            ui_kit::help(ui, "Check and fix how far each axis moves, and square the X and Y axes.");
            ui.horizontal(|ui| {
                if gated_btn(ui, "Movement tuning…", &free).clicked() {
                    self.open_calibration(None);
                }
                if gated_btn(ui, "XY squaring…", &free).clicked() {
                    self.open_squaring();
                }
            });
        });
        if let Some(mut t) = self.tuning.take() {
            self.tuning_steps(ui, m, &mut t);
            self.tuning = Some(t);
        } else if let Some(mut q) = self.squaring.take() {
            self.squaring_steps(ui, m, &mut q);
            self.squaring = Some(q);
        }
        ui_kit::about(
            ui,
            "calibration",
            "Movement tuning moves an axis by a set distance; you measure what it really moved and xsender works out new steps per mm. XY squaring marks the four corners of a rectangle; the two diagonals tell whether the gantry is square.",
        );
    }

    /// Small jog pad used inside the helpers; jogs only when `jog` allows.
    fn mini_jog(&mut self, ui: &mut egui::Ui, axes: &str, jog: &Gate) {
        // Wraps: three axes do not fit one line of the panel.
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Jog").small().color(T.dim));
            let l = ui.label(RichText::new("step").small().color(T.dim));
            typed_mm(ui, &mut self.wizard_step, 0.01..=50.0, l.id);
            for ax in axes.chars() {
                for (s, sign) in [("−", -1.0), ("+", 1.0)] {
                    let t = format!("{ax}{s}");
                    let label = format!("Helper jog {t}");
                    // A jog key: the jog pad's key size, which is above the
                    // motion floor in both densities.
                    let r = ui_kit::btn_sized(ui, &t, jog.allowed(), layout::current().jog_key);
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, jog.allowed(), &label));
                    if jog.explain(r).clicked() {
                        let mut a = json!({ "feed": TUNING_FEED });
                        a[ax.to_ascii_lowercase().to_string()] = json!(self.wizard_step * sign);
                        self.be.call_then(JOG_OP, a, None, Some(|s: &mut Shared, _: &Value| note_jog_answer(s)));
                    }
                }
            }
        });
    }

    /// A one-shot move button, at the motion floor, with its reason or
    /// note under it; true when it was clicked.
    fn helper_move(ui: &mut egui::Ui, text: &str, g: &Gate, room: &Room) -> bool {
        let clicked = g.explain(ui_kit::motion_btn(ui, text, g.allowed())).clicked();
        if let Room::Unknown(note) = room {
            ui_kit::help(ui, note);
        } else if let Room::Short(why) = room {
            ui_kit::off_line(ui, "The move is off", why);
        }
        clicked
    }

    /// Sends a one-shot helper move; the returned call tells when it ended.
    fn send_helper_move(&self, args: Value) -> MoveCall {
        let call = MoveCall::new();
        let answer = AnswerOnDrop(call.clone());
        self.be.call_then(
            JOG_OP,
            args,
            None,
            Some(move |s: &mut Shared, _: &Value| {
                note_jog_answer(s);
                answer.answered();
            }),
        );
        call
    }

    /// Why the position is not yet the one to check the room from: a jog
    /// runs, or the last one answered after the newest status report.
    fn position_settling(&self, m: &MachineState) -> Option<&'static str> {
        let s = self.be.shared.lock().unwrap();
        if s.busy.contains_key(JOG_OP) {
            return Some("A jog is running");
        }
        let answered_at = s.slots.get(JOG_ANSWERED_AT).and_then(ReportMark::from_slot);
        answered_at.is_some_and(|then| !ReportMark::of(m).newer(then)).then_some("Waiting for the machine to report its new position")
    }

    fn tuning_steps(&mut self, ui: &mut egui::Ui, m: &MachineState, t: &mut Tuning) {
        let free = gate::machine_free(m);
        let before = t.inputs();
        if let Leg::Sent(call) = &t.leg {
            match call.news() {
                MoveNews::Running => {}
                MoveNews::Answered => t.leg = Leg::Done,
                MoveNews::Failed => t.leg = Leg::Armed,
            }
        }

        section(ui, "1 · Axis and direction");
        ui_kit::inset(ui, Tone::Neutral, |ui| {
            ui_kit::help(ui, "Checks that the machine moves exactly as far as it is told, and fixes the steps per mm.");
            // The same kind of control as Direction below it: one choice group.
            ui_kit::form_row(ui, "Axis", |ui| ui_kit::segmented(ui, &mut t.axis, &[('X', "X"), ('Y', "Y"), ('Z', "Z")]));
            ui_kit::form_row(ui, "Direction", |ui| {
                ui_kit::segmented(ui, &mut t.toward, &[(Toward::Plus, "Positive (+)"), (Toward::Minus, "Negative (−)")]);
            });
            ui_kit::form_row_with(ui, "Distance", |ui, l| typed_mm(ui, &mut t.distance, 1.0..=1000.0, l));
        });
        if (t.axis, t.toward, t.distance) != (before.0, before.1, before.2) {
            // A new move: the old one and its result belong to another one.
            t.leg = Leg::Armed;
        }

        section(ui, "2 · Mark the start");
        ui_kit::inset(ui, Tone::Neutral, |ui| {
            ui_kit::help(ui, "Jog to a place with room, then mark where the tool is (tape and a pen).");
            self.mini_jog(ui, &t.axis.to_string(), &gate::can_jog(m));
        });

        section(ui, "3 · Move");
        let i = t.axis_index();
        let mut delta = [0.0; 3];
        delta[i] = t.distance * t.toward.sign();
        let room = room_for(m, delta);
        let done = match t.leg {
            Leg::Armed => None,
            Leg::Sent(_) => Some("Moving…"),
            Leg::Done => Some("Done. Redo the move to move again"),
        };
        let g = move_gate(&free, done, self.position_settling(m), &room);
        ui_kit::inset(ui, Tone::Neutral, |ui| {
            let text = format!("Move {}{} {} mm", t.axis, t.toward.mark(), t.distance);
            if Self::helper_move(ui, &text, &g, &room) {
                let mut a = json!({ "feed": TUNING_FEED });
                a[t.axis.to_ascii_lowercase().to_string()] = json!(delta[i]);
                t.leg = Leg::Sent(self.send_helper_move(a));
            }
            if t.leg == Leg::Done {
                ui_kit::done_line(ui, &format!("Moved {}{} {} mm.", t.axis, t.toward.mark(), t.distance), egui::TextStyle::Small);
                if btn(ui, "Redo the move", true) {
                    t.leg = Leg::Armed;
                }
            }
        });

        section(ui, "4 · Measure");
        ui_kit::inset(ui, Tone::Neutral, |ui| {
            ui.add_enabled_ui(t.leg == Leg::Done, |ui| {
                ui_kit::form_row_with(ui, "Measured distance", |ui, l| typed_mm(ui, &mut t.measured, 0.1..=2000.0, l));
                if btn(ui, "Work it out", true) {
                    t.save = SaveStep::Idle;
                    self.ask_steps(t.request());
                }
            });
        });
        if t.inputs() != before {
            // The result and any question about it belong to other steps.
            t.save = SaveStep::Idle;
            self.be.shared.lock().unwrap().slots.remove(TUNING_SLOT);
        }

        // Read the slot first: the lock must be free before any call below.
        let got = self.be.shared.lock().unwrap().slots.get(TUNING_SLOT).cloned();
        if let Some(r) = got.filter(|r| t.answers(r)) {
            section(ui, "5 · Save");
            ui_kit::inset(ui, Tone::Neutral, |ui| self.tuning_save(ui, m, t, &r));
        }
    }

    /// Asks the daemon for `calibrate_steps` with `req`. The answer is kept
    /// with the request it answers (and the daemon's axis, when it names
    /// one), so a late answer is told apart from the steps on the page now.
    /// A write is also told in a toast: the page drops an answer whose
    /// distances were edited meanwhile, but the firmware was written.
    fn ask_steps(&self, req: Value) {
        let writes = req["apply"] == json!(true);
        self.be.call_then(
            "calibrate_steps",
            req.clone(),
            None,
            Some(move |s: &mut Shared, v: &Value| {
                let mut kept = req;
                if let (Some(k), Some(a)) = (kept.as_object_mut(), v.as_object()) {
                    k.extend(a.iter().map(|(key, val)| (key.clone(), val.clone())));
                }
                if let Some(said) = steps_saved(&kept) {
                    s.toast_ok(said);
                }
                s.slots.insert(TUNING_SLOT.into(), kept);
                if writes {
                    reload_firmware_settings(s, v);
                }
            }),
        );
    }

    /// Step 5: the worked-out steps per mm, Save (asking first for a big
    /// change), and Undo once saved. `r` answers the steps on the page now
    /// (`Tuning::answers`); Save and Undo write its own axis and distances.
    fn tuning_save(&mut self, ui: &mut egui::Ui, m: &MachineState, t: &mut Tuning, r: &Value) {
        let quiet = gate::machine_quiet(m);
        let current = r["current"].as_f64().unwrap_or(0.0);
        let new = r["new"].as_f64().unwrap_or(0.0);
        ui.label(RichText::new(format!("Steps per mm: now {}, should be {}", r["current"], r["new"])).family(ty::semibold()).strong());
        let save = json!({ "axis": r["axis"], "commanded_mm": r["commanded_mm"], "measured_mm": r["measured_mm"], "apply": true });
        if let SaveStep::Undone(old) = t.save {
            ui_kit::done_line(ui, &format!("Steps per mm back to {old}."), egui::TextStyle::Body);
        } else if r["applied"] == json!(true) {
            ui_kit::done_line(ui, "Saved in the firmware.", egui::TextStyle::Body);
            // The key of the axis the save answered for; without one there
            // is nothing safe to undo.
            if let Some(key) = r["axis"].as_str().and_then(steps_key)
                && gated_btn(ui, &format!("Undo – back to {current}"), &quiet).clicked()
            {
                self.be.call_then("settings_set", json!({ "key": key, "value": format!("{current:.3}") }), None, Some(reload_firmware_settings));
                t.save = SaveStep::Undone(current);
            }
        } else {
            let clicked = t.save != SaveStep::Asking && gated_btn(ui, "Save new steps per mm", &quiet).clicked();
            if clicked && !big_steps_change(current, new) {
                self.ask_steps(save);
            } else {
                if clicked {
                    t.save = SaveStep::Asking;
                }
                // Drawn in the frame of the Save click too, so its scroll
                // settles before the person can answer.
                if t.save == SaveStep::Asking {
                    self.big_change_question(ui, &quiet, t, (current, new), save);
                }
            }
        }
    }

    /// The question before a big steps per mm change is written.
    fn big_change_question(&mut self, ui: &mut egui::Ui, quiet: &Gate, t: &mut Tuning, (current, new): (f64, f64), save: Value) {
        let asked = ui_kit::inset(ui, Tone::Warn, |ui| {
            ui.label(RichText::new(format!("Big change: steps per mm {}. A misread tape makes every move wrong; measure again if unsure.", steps_change(current, new))).color(T.text));
            ui.horizontal(|ui| {
                if gated_btn(ui, "Yes, save", quiet).clicked() {
                    self.ask_steps(save);
                    t.save = SaveStep::Idle;
                }
                if btn(ui, "Cancel", true) {
                    t.save = SaveStep::Idle;
                }
            });
        });
        // Step 5 is often below the fold: bring the question into view once,
        // when it opens, at once (an animated scroll would move the buttons
        // under the pointer).
        if ui_kit::newly_open(ui.ctx(), egui::Id::unique("calibrate_big_steps_change")) {
            asked.response.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
        }
    }

    fn squaring_steps(&mut self, ui: &mut egui::Ui, m: &MachineState, q: &mut Squaring) {
        let free = gate::machine_free(m);
        if let Some(call) = &q.sent {
            match call.news() {
                MoveNews::Running => {}
                MoveNews::Answered => {
                    q.sent = None;
                    q.moves_done += 1;
                }
                MoveNews::Failed => q.sent = None,
            }
        }
        let before = (q.width, q.height, q.x, q.y);
        // Mid-round the next move starts from the corner the tool is at, so
        // the rectangle holds still until the round is done.
        let mid_round = !q.moves_done.is_multiple_of(4) || q.sent.is_some();

        section(ui, "1 · Rectangle");
        ui_kit::inset(ui, Tone::Neutral, |ui| {
            ui_kit::help(ui, "Checks that X and Y meet at a right angle. The machine goes round the corners of a rectangle; you mark them and measure the diagonals.");
            ui.add_enabled_ui(!mid_round, |ui| {
                ui_kit::form_row_with(ui, "Width", |ui, l| typed_mm(ui, &mut q.width, 10.0..=1000.0, l));
                ui_kit::form_row_with(ui, "Height", |ui, l| typed_mm(ui, &mut q.height, 10.0..=1000.0, l));
                for (axis, dir) in [("X", &mut q.x), ("Y", &mut q.y)] {
                    ui_kit::form_row(ui, &format!("Along {axis}"), |ui| {
                        for d in [Toward::Plus, Toward::Minus] {
                            if ui_kit::choice(ui, *dir == d, &format!("{axis}{}", d.mark())).clicked() {
                                *dir = d;
                            }
                        }
                    });
                }
            });
        });
        if (q.width, q.height, q.x, q.y) != before {
            // A new rectangle starts at point 1 again.
            q.moves_done = 0;
        }

        section(ui, "2 · Mark the corners");
        let delta = q.next_move();
        let room = room_for(m, delta);
        let done = q.moves_done >= 4;
        let why_not = if q.sent.is_some() { Some("Moving…") } else { done.then_some("The round is done. Redo the round to go again") };
        let g = move_gate(&free, why_not, self.position_settling(m), &room);
        ui_kit::inset(ui, Tone::Neutral, |ui| {
            self.mini_jog(ui, "XYZ", &gate::can_jog(m));
            if done {
                ui_kit::done_line(ui, "Back at point 1. Measure the diagonals.", egui::TextStyle::Body);
            } else {
                ui.label(RichText::new(format!("Mark point {} now.", q.point())).family(ty::semibold()).strong());
            }
            let next = q.point() % 4 + 1;
            if Self::helper_move(ui, &format!("Move to point {next}"), &g, &room) {
                q.sent = Some(self.send_helper_move(json!({ "x": delta[0], "y": delta[1], "feed": SQUARING_FEED })));
            }
            if done && btn(ui, "Redo the round", true) {
                q.moves_done = 0;
            }
        });

        section(ui, "3 · Measure");
        ui_kit::inset(ui, Tone::Neutral, |ui| {
            for (name, diag) in [("Diagonal 1 → 3", &mut q.diag_a), ("Diagonal 2 → 4", &mut q.diag_b)] {
                ui_kit::form_row_with(ui, name, |ui, l| typed_mm(ui, diag, 1.0..=2000.0, l));
            }
            if btn(ui, "Check squareness", true) {
                self.be.fetch("squaring", "squaring_calc", json!({ "diagonal_a": q.diag_a, "diagonal_b": q.diag_b, "width": q.width, "height": q.height }));
            }
            // Read the slot first: the lock must be free before any call below.
            let got = self.be.shared.lock().unwrap().slots.get("squaring").cloned();
            if let Some(r) = got.filter(|r| r.is_object()) {
                let ok = r["square"] == json!(true);
                ui.label(RichText::new(format!("Off by {:.3}° ({:.2} mm over the height)", r["skew_degrees"].as_f64().unwrap_or(0.0), r["y_gantry_offset_mm_over_height"].as_f64().unwrap_or(0.0))).family(ty::semibold()).color(if ok { T.ok } else { T.warn }));
                ui.label(RichText::new(r["advice"].as_str().unwrap_or("")).small());
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The test machine of the window tests: homed, X and Y −300…0, Z
    /// −100…0.
    fn machine_at(mpos: [f64; 3]) -> MachineState {
        let mut m = MachineState::default();
        for (k, v) in [(130, "300"), (131, "300"), (132, "100"), (22, "1")] {
            m.settings.insert(k, v.into());
        }
        m.status.homed = true;
        m.status.mpos = mpos;
        m
    }

    #[test]
    fn room_fits_a_move_inside_the_travel() {
        assert_eq!(room_for(&machine_at([-150.0, -150.0, -50.0]), [100.0, 0.0, 0.0]), Room::Fits);
        assert_eq!(room_for(&machine_at([-150.0, -150.0, -50.0]), [0.0, -149.5, 0.0]), Room::Fits);
    }

    #[test]
    fn room_is_short_past_the_limit_or_inside_the_switch_margin() {
        let short = |mpos, delta| match room_for(&machine_at(mpos), delta) {
            Room::Short(why) => why,
            other => panic!("{other:?}"),
        };
        assert_eq!(short([-60.0, -150.0, -50.0], [100.0, 0.0, 0.0]), "Not enough room: X+ 100 mm would pass the travel limit (59.5 mm left). Jog back or choose the other direction");
        assert_eq!(short([-150.0, -150.0, -50.0], [0.0, -150.0, 0.0]), "Not enough room: Y− 150 mm would pass the travel limit (149.5 mm left). Jog back or choose the other direction");
        assert_eq!(short([-150.0, -150.0, -99.0], [0.0, 0.0, -2.0]), "Not enough room: Z− 2 mm would pass the travel limit (0.5 mm left). Jog back or choose the other direction");
    }

    #[test]
    fn room_is_unknown_without_homing_or_travel() {
        let mut m = machine_at([0.0; 3]);
        m.status.homed = false;
        assert_eq!(room_for(&m, [100.0, 0.0, 0.0]), Room::Unknown(ROOM_NOT_HOMED));
        // Without homing switches the daemon uses the travel as it is.
        m.settings.insert(22, "0".into());
        assert!(matches!(room_for(&m, [100.0, 0.0, 0.0]), Room::Short(_)));
        m.settings.remove(&131);
        assert_eq!(room_for(&m, [100.0, 0.0, 0.0]), Room::Unknown(ROOM_NO_TRAVEL));
    }

    #[test]
    fn steps_change_in_words() {
        assert_eq!(steps_change(800.0, 862.4), "800 → 862.4, +7.8 %");
        assert_eq!(steps_change(800.0, 744.0), "800 → 744, −7.0 %");
    }

    #[test]
    fn only_a_change_over_five_percent_is_big() {
        assert!(!big_steps_change(800.0, 840.0));
        assert!(!big_steps_change(800.0, 760.0));
        assert!(big_steps_change(800.0, 840.1));
        assert!(big_steps_change(800.0, 759.9));
        assert!(!big_steps_change(0.0, 10.0), "no current value: nothing to compare");
    }

    #[test]
    fn squaring_corners_follow_the_chosen_directions() {
        let mut q = Squaring { width: 100.0, height: 50.0, x: Toward::Minus, y: Toward::Plus, moves_done: 0, sent: None, diag_a: 0.0, diag_b: 0.0 };
        let mut seen = vec![];
        for _ in 0..4 {
            seen.push((q.point(), q.next_move()));
            q.moves_done += 1;
        }
        assert_eq!(seen, vec![(1, [-100.0, 0.0, 0.0]), (2, [0.0, 50.0, 0.0]), (3, [100.0, 0.0, 0.0]), (4, [0.0, -50.0, 0.0])]);
        assert_eq!(q.point(), 1, "back at point 1 after the round");
    }

    // ------------------------------------------------------------------
    // Review "Re-review safety" m4: every jog call shares the busy key, so
    // a helper jog of the pad that ended first made the running move read
    // as failed, and armed it again. The move has its own call now. (The
    // offline test backend answers at once, so the call in flight is set
    // up here, as `send_helper_move` leaves it.)

    use crate::app::Tab;
    use crate::backend::Backend;
    use egui_kittest::Harness;
    use xsender_core::state::ConnState;

    /// Tools › Calibrate on an idle machine in the middle of its travel,
    /// with `open` showing a helper.
    fn calibrate_app(open: fn(&mut App)) -> Harness<'static, App> {
        let mut m = machine_at([-150.0, -150.0, -50.0]);
        m.connection.state = ConnState::Connected;
        m.status.state = "Idle".into();
        let status = json!({ "machine": m, "file": null, "zeroed_since_home": [false, false, false], "approvals": [], "policy": {} });
        let mut h = Harness::builder().with_size(egui::vec2(1600.0, 1000.0)).build_eframe(move |cc| {
            let be = Backend::offline(cc.egui_ctx.clone());
            {
                let mut s = be.shared.lock().unwrap();
                s.status = Some(status);
                let cfg = serde_json::to_value(xsender_core::config::Config::default()).unwrap();
                s.slots.insert("config".into(), cfg.clone());
                s.slots.insert("canned:config_get".into(), cfg);
            }
            let mut app = App::with_backend(&cc.egui_ctx, be, Tab::Tools, None);
            open(&mut app);
            app
        });
        h.run_steps(3);
        h
    }

    /// A move in flight: its call, and the answer the backend holds for it.
    fn in_flight() -> (MoveCall, AnswerOnDrop) {
        let call = MoveCall::new();
        (call.clone(), AnswerOnDrop(call))
    }

    /// A helper jog of the pad starts and answers while the move runs.
    fn helper_jog_answers_first(h: &mut Harness<'static, App>) {
        h.state().be.shared.lock().unwrap().busy.insert(JOG_OP.into(), std::time::Instant::now());
        h.run_steps(2);
        {
            let mut s = h.state().be.shared.lock().unwrap();
            s.busy.remove(JOG_OP);
            note_jog_answer(&mut s);
        }
        h.run_steps(2);
    }

    fn leg(h: &Harness<'static, App>) -> Leg {
        h.state().tuning.as_ref().expect("tuning open").leg.clone()
    }

    #[test]
    fn a_helper_jog_that_ends_first_does_not_rearm_the_running_move() {
        let mut h = calibrate_app(|a| a.open_calibration(None));
        let (call, answer) = in_flight();
        h.state_mut().tuning.as_mut().expect("tuning open").leg = Leg::Sent(call.clone());
        helper_jog_answers_first(&mut h);
        assert_eq!(leg(&h), Leg::Sent(call), "the running move was armed again when a helper jog answered");
        answer.answered();
        h.run_steps(2);
        assert_eq!(leg(&h), Leg::Done, "the move's own answer counts");
    }

    #[test]
    fn a_helper_jog_that_ends_first_does_not_end_the_running_corner() {
        let mut h = calibrate_app(App::open_squaring);
        let (call, answer) = in_flight();
        h.state_mut().squaring.as_mut().expect("squaring open").sent = Some(call.clone());
        helper_jog_answers_first(&mut h);
        let q = h.state().squaring.as_ref().expect("squaring open");
        assert_eq!((q.sent.clone(), q.moves_done), (Some(call), 0), "the running corner move ended when a helper jog answered");
        answer.answered();
        h.run_steps(2);
        let q = h.state().squaring.as_ref().expect("squaring open");
        assert_eq!((q.sent.clone(), q.moves_done), (None, 1), "the corner's own answer counts");
    }

    /// The backend drops the answer of a failed jog, unrun: the move did not
    /// happen and is armed again.
    #[test]
    fn a_helper_move_whose_jog_fails_is_armed_again() {
        let mut h = calibrate_app(|a| a.open_calibration(None));
        let (call, answer) = in_flight();
        h.state_mut().tuning.as_mut().expect("tuning open").leg = Leg::Sent(call);
        h.state().be.shared.lock().unwrap().busy.insert(JOG_OP.into(), std::time::Instant::now());
        h.run_steps(2);
        drop(answer);
        h.run_steps(2);
        assert_eq!(leg(&h), Leg::Armed, "a failed move still reads as running");
    }
}
