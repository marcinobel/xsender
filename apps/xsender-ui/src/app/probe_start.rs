//! The one probe-start step behind every probe button: the Probe tab, the
//! tool-change card, the Rotary page and Settings › Tool change's "Measure
//! tool length now". A probe button opens "Before probing" in its place: a
//! checklist, Test circuit and its result, then Start – one click after a
//! passed test, two deliberate steps without one. Without a passed test a
//! missed touch drives the bit into the plate or the tool sensor for the
//! whole search distance (hazard H45).
//!
//! A circuit test counts only for the opening of the step it was made in,
//! on the link it was made on: an answer that arrives after the step closed,
//! or a test from before a lost link, a stop, a reset or a daemon restart,
//! does not count.

use super::gate::Gate;
use super::{btn, App};
use crate::backend::Shared;
use crate::theme::{ty, Tone, T};
use crate::ui_kit::{self, icons::Icon, tone_btn};
use egui::{vec2, RichText, Sense};
use serde_json::{json, Value};
use xsender_core::state::{ConnState, MachineState};

/// Slot with the last circuit test's answer (`probe_test`), as
/// `{ "for": <tag>, "answer": <answer> }`; the tag is `circuit_tag`.
const PROBE_TEST: &str = crate::backend::PROBE_TEST_SLOT;
/// The daemon operation that reads the probe input.
const PROBE_TEST_OP: &str = "probe_test";
/// `ConnState::Connected` as the status carries it.
const CONNECTED: &str = "connected";

/// What a circuit test belongs to: the opening of the start step
/// (`App::probe_round`) and the board's count of interruptions (a stop, a
/// reset, an alarm or a lost link) when it was asked.
fn circuit_tag(round: u64, interruptions: u64) -> Value {
    json!({ "round": round, "interruptions": interruptions })
}

/// The probe button whose start step is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ProbeAt {
    /// The Probe tab's "Probe…". Its open state is `App::probe_confirm`,
    /// which the probe keys read and set too (`keys.rs`).
    Tab,
    /// A tool-change step that probes (see `step_probes`), by its helper
    /// name; `redo` for the card's "Redo previous step".
    ToolChange { step: String, redo: bool },
    /// Rotary › Zero: "Probe rotary Z".
    RotaryZ,
    /// Rotary › Zero: "Zero Z on the axis" (touches the bed).
    RotaryOnAxis,
    /// Rotary › Zero: "Find the rotary centre".
    RotaryCentre,
    /// Settings › Tool change: "Measure tool length now" (on the fixed
    /// tool sensor).
    ToolLength,
}

/// What the probe touches, for the step's words. A fixed tool sensor is
/// wired, not clipped on: its circuit is tested by pressing it by hand
/// (owner decision 2026-12-16).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Touch {
    Plate,
    Sensor,
}

impl Touch {
    fn not_tested(self) -> &'static str {
        match self {
            Touch::Plate => "! Circuit not tested yet – press Test circuit and touch the plate to the bit first.",
            Touch::Sensor => "! Circuit not tested yet – press Test circuit and press the sensor by hand first.",
        }
    }

    fn closed(self) -> &'static str {
        match self {
            Touch::Plate => "Circuit closed – the plate works",
            Touch::Sensor => "Circuit closed – the sensor works",
        }
    }

    fn open(self) -> &'static str {
        match self {
            Touch::Plate => "Circuit open – touch the plate to the bit to test",
            Touch::Sensor => "Circuit open – press the sensor by hand to test",
        }
    }

    fn untested_risk(self) -> &'static str {
        match self {
            Touch::Plate => "Start without a tested circuit? If the clip is off, the bit drives into the plate.",
            Touch::Sensor => "Start without a tested circuit? If the sensor does not switch, the bit drives into it.",
        }
    }
}

/// What the person did in the start step this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StepAnswer {
    Waiting,
    Start,
    Cancel,
}

/// Id scope of the open start step.
const STEP_SCOPE: &str = "probe_start_step";

/// Checklist lines shared by the plate routines.
pub(super) const CLIP_ON: &str = "Attach the clip to the bit.";
pub(super) const BIT_ABOVE: &str = "Jog the bit a few mm above the plate.";
/// Checklist of a probe on the fixed tool sensor; the machine moves the
/// tool over the sensor itself.
pub(super) const SENSOR_CHECKLIST: [&str; 2] = ["Clear the tool sensor: nothing on it or around it.", "Press the sensor by hand when you test the circuit."];

impl App {
    /// Whether the start step of `at` is open. The Probe tab's step wins:
    /// the probe keys open it without knowing about the others.
    pub(super) fn probe_start_open(&self, at: &ProbeAt) -> bool {
        match at {
            ProbeAt::Tab => self.probe_confirm,
            _ => !self.probe_confirm && self.probe_start.as_ref() == Some(at),
        }
    }

    /// Opens the start step of `at`, closing any other, with a fresh circuit
    /// test: a test made for another button, or minutes ago, does not count.
    pub(super) fn open_probe_start(&mut self, at: ProbeAt) {
        self.probe_confirm = at == ProbeAt::Tab;
        self.probe_start = (at != ProbeAt::Tab).then_some(at);
        self.probe_untested_ask = false;
        self.forget_circuit_test();
    }

    /// Closes the open start step and forgets its circuit test.
    pub(super) fn close_probe_start(&mut self) {
        self.probe_confirm = false;
        self.probe_start = None;
        self.probe_untested_ask = false;
        self.forget_circuit_test();
    }

    /// Forgets the circuit test, also one still on its way: its answer is
    /// for the round that ends here.
    fn forget_circuit_test(&mut self) {
        self.probe_round = self.probe_round.wrapping_add(1);
        self.be.shared.lock().unwrap().slots.remove(PROBE_TEST);
    }

    /// Asks the board whether the probe circuit is closed now. The answer is
    /// kept with the round and the interruption count of this moment.
    fn test_circuit(&self, m: &MachineState) {
        let tag = circuit_tag(self.probe_round, m.interruptions);
        self.be.call_then(PROBE_TEST_OP, json!({}), None, Some(move |s: &mut Shared, v: &Value| {
            s.slots.insert(PROBE_TEST.into(), json!({ "for": tag, "answer": v }));
        }));
    }

    /// The answer of the circuit test that counts for the open step: made in
    /// this opening of the step, since the last interruption, and the link
    /// is up (`forget_unlinked` drops a test from an ended link for good).
    fn circuit_test(&self) -> Option<Value> {
        let s = self.be.shared.lock().unwrap();
        let machine = s.status.as_ref().map(|v| &v["machine"]).unwrap_or(&Value::Null);
        if machine["connection"]["state"] != json!(CONNECTED) {
            return None;
        }
        let now = circuit_tag(self.probe_round, machine["interruptions"].as_u64().unwrap_or(0));
        s.slots.get(PROBE_TEST).filter(|t| t["for"] == now).map(|t| t["answer"].clone()).filter(Value::is_object)
    }

    /// Every frame, before anything is drawn: with no daemon, or its
    /// machine link not up, forgets what held only for the link that ended –
    /// the circuit test (the clip may be off by the time the link is back)
    /// and the calibration helpers' last jog answer. A new daemon starts its
    /// counts again, so after it the count of interruptions cannot tell an
    /// old test or answer from a new one; and the pages that read them are
    /// not drawn without a machine.
    pub(super) fn forget_unlinked(&mut self, m: &Option<MachineState>) {
        if m.as_ref().is_some_and(|m| m.connection.state == ConnState::Connected) {
            return;
        }
        let mut s = self.be.shared.lock().unwrap();
        s.slots.remove(PROBE_TEST);
        super::calibrate::forget_jog_answer(&mut s);
    }

    /// Forgets an open tool-change start step (its tool change is over).
    pub(super) fn close_tool_change_probe_start(&mut self) {
        if matches!(self.probe_start, Some(ProbeAt::ToolChange { .. })) {
            self.probe_start = None;
        }
    }

    /// What the open start step's probe touches: the fixed tool sensor for
    /// "Measure tool length now" and the measuring steps of a fixed-sensor
    /// tool change (`tc_on_sensor`), a plate otherwise.
    fn open_touch(&self, m: &MachineState) -> Touch {
        match self.probe_start.as_ref().filter(|_| !self.probe_confirm) {
            Some(ProbeAt::ToolLength) => Touch::Sensor,
            Some(ProbeAt::ToolChange { step, .. }) if self.tc_on_sensor(m, step) => Touch::Sensor,
            _ => Touch::Plate,
        }
    }

    /// The last circuit test (since the start step opened) touched.
    pub(super) fn probe_circuit_ok(&self) -> bool {
        self.circuit_test().is_some_and(|t| t["triggered"].as_bool().unwrap_or(false))
    }

    /// The probe button `draw` adds – or, once it was clicked, the start step
    /// in its place. Returns true in the frame the probe should start (the
    /// step has closed by then). `gate` switches the step's Start buttons;
    /// `draw` switches the button itself.
    pub(super) fn probe_button(&mut self, ui: &mut egui::Ui, m: &MachineState, at: ProbeAt, gate: &Gate, checklist: &[&str], draw: impl FnOnce(&mut egui::Ui) -> egui::Response) -> bool {
        if at == ProbeAt::Tab && self.probe_confirm {
            // The probe keys open the tab's step directly (`keys.rs`): any
            // other step closes, so it never comes back with this one's test.
            self.probe_start = None;
        }
        if self.probe_start_open(&at) {
            return self.probe_start_step(ui, m, gate, checklist);
        }
        if draw(ui).clicked() {
            self.open_probe_start(at);
        }
        false
    }

    /// "Before probing": the checklist, Test circuit with its result, and
    /// Start or the two-step start without a test, then Cancel. Returns true
    /// in the frame the person starts the probe; the step is closed then.
    pub(super) fn probe_start_step(&mut self, ui: &mut egui::Ui, m: &MachineState, gate: &Gate, checklist: &[&str]) -> bool {
        // Ids of its own: widgets above it come and go (the probe preview's
        // Play button), and a click from a screen reader must reach the same
        // Test circuit and Start buttons in the next frame. One step is open
        // at a time (`probe_start_open`), so the id is unique.
        let scope = egui::UiBuilder::new().scope_id(egui::Id::unique(STEP_SCOPE));
        let answer = ui.scope_builder(scope, |ui| ui_kit::inset(ui, Tone::Primary, |ui| self.probe_start_body(ui, m, gate, checklist)).inner).inner;
        if answer != StepAnswer::Waiting {
            self.close_probe_start();
        }
        answer == StepAnswer::Start
    }

    /// The content of `probe_start_step`, and what the person answered.
    fn probe_start_body(&mut self, ui: &mut egui::Ui, m: &MachineState, gate: &Gate, checklist: &[&str]) -> StepAnswer {
        let connected = m.connection.state == ConnState::Connected;
        let passed = self.probe_circuit_ok();
        let touch = self.open_touch(m);
        ui.label(RichText::new("Before probing").family(ty::semibold()).strong());
        for line in checklist {
            ui.label(RichText::new(format!("• {line}")).text_style(egui::TextStyle::Small));
        }
        if btn(ui, "Test circuit", connected) {
            self.test_circuit(m);
        }
        self.circuit_line(ui, touch);
        let mut answer = StepAnswer::Waiting;
        if !passed && self.probe_untested_ask {
            // On a line of its own above the buttons, not wrapped around them.
            ui.add(egui::Label::new(RichText::new(touch.untested_risk()).text_style(egui::TextStyle::Small).color(T.err)).wrap());
        }
        ui.horizontal_wrapped(|ui| {
            if passed {
                if gate.explain(ui_kit::main_btn(ui, "probe_start", "Start probing", gate.allowed())).clicked() {
                    answer = StepAnswer::Start;
                }
            } else if !self.probe_untested_ask {
                let r = ui_kit::tip(ui_kit::btn_sm(ui, "Start without testing…", gate.allowed()), "The circuit is not tested: asks once more before probing");
                if gate.explain(r).clicked() {
                    self.probe_untested_ask = true;
                }
            } else if gate.explain(tone_btn(ui, "Yes, start probing", Tone::Warn, gate.allowed())).clicked() {
                answer = StepAnswer::Start;
            }
            if btn(ui, "Cancel", true) {
                answer = StepAnswer::Cancel;
            }
        });
        if !gate.allowed() && connected {
            ui_kit::off_line(ui, "Probing is off", gate.reason());
        }
        answer
    }

    /// The circuit test's state on a line of its own that wraps in a narrow
    /// card (plan F5): passed, failed (or the board hides its probe input),
    /// or not tested yet, in the words of what the probe `touch`es.
    fn circuit_line(&self, ui: &mut egui::Ui, touch: Touch) {
        let tested = self.circuit_test();
        let small = |t: &str| RichText::new(t).text_style(egui::TextStyle::Small);
        let r = match &tested {
            Some(t) if t["triggered"].as_bool().unwrap_or(false) => ui
                .horizontal(|ui| {
                    let size = egui::TextStyle::Small.resolve(ui.style()).size;
                    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
                    ui_kit::icons::paint(ui.painter(), rect, Icon::Check, T.ok);
                    ui.add(egui::Label::new(small(touch.closed()).color(T.ok)).wrap())
                })
                .inner,
            Some(t) => match t["note"].as_str().filter(|_| t["board_reports_probe"] == json!(false)) {
                Some(note) => ui.add(egui::Label::new(small(note).color(T.warn)).wrap()),
                None => ui.add(egui::Label::new(small(touch.open()).color(T.warn)).wrap()),
            },
            None => ui.add(egui::Label::new(small(touch.not_tested()).color(T.warn)).wrap()),
        };
        ui_kit::a11y::live(&r, false);
    }
}
