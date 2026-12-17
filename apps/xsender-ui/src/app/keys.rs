//! Keyboard shortcuts: maps key chords from xsender's settings to actions.
//!
//! Safety rules, so a key never does something the person did not mean:
//! - Hold, Stop job and Stop now bound to a chord with a modifier or an F-key
//!   work while typing, before the settings load, and with shortcuts off –
//!   except the text-editing chords (cut, copy, paste, select all, undo),
//!   which stay with the text box while typing. The hold toggle gets this
//!   only for its hold half: resuming goes through the normal checks.
//! - Other shortcuts wait while a text box has the keyboard or a dialog is
//!   open. Chords without Ctrl, Alt or Cmd (letters, Shift+letter) also
//!   wait for `TYPED_GRACE` after a text box lets go of the keyboard, so
//!   "G0 F500" typed just after leaving the console cannot fire Shift+F
//!   (pause and view keys excepted: they change nothing on the machine).
//! - Escape belongs to an open menu, dialog or focused control first. A bare
//!   Escape stops the job only when pressed twice within a second.
//! - A bare Space or Enter belongs to the focused control – except Space
//!   while a job runs, which always pauses.
//! - Space only pauses; it never resumes.
//! - One key press runs one action (the safety action first when a key is
//!   bound twice), and capturing a key that is already bound is refused.
//! - A key that ran a shortcut is taken, so no control also reacts to it.

use super::control::HoldSource;
use super::gate;
use super::probe_start::ProbeAt;
use super::toolchange::GoOn;
use super::trust::{Axis, Move};
use super::{App, Tab};
use crate::keymap::{self, jog_dirs};
use crate::viewport::View;
use egui::{Key, Modifiers};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use xsender_core::state::{JobState, MachineState};

/// Actions that stop or pause motion.
const SAFETY_ACTIONS: [&str; 4] = ["feed_hold", "hold_toggle", "soft_reset", "job_stop"];
/// A bare Escape stops the job only with a second press within this time.
const ESCAPE_AGAIN: Duration = Duration::from_secs(1);
/// The toast after the first Escape.
pub const ESCAPE_AGAIN_TEXT: &str = "Press Escape again to stop the job";
/// The key hint for a bare Escape on Stop job: it needs two presses.
pub const ESCAPE_TWICE_HINT: &str = "Esc ×2";
/// Why cycle start does nothing on a paused job while something moves.
const WAIT_FOR_STOP: &str = "Wait until the machine stops, then resume";
/// Said once per cooldown when it held a shortcut back.
pub const TYPED_SKIPPED: &str = "Shortcut skipped – you were just typing. Press it again in a moment.";
/// How long after a text box had the keyboard typed-looking chords wait.
pub const TYPED_GRACE: Duration = Duration::from_millis(1500);

/// Where the keyboard is this frame, for deciding which shortcuts may run.
#[derive(Clone, Copy)]
struct KeyContext {
    /// A text box has (or just had) the keyboard.
    typing: bool,
    /// A text box had the keyboard less than `TYPED_GRACE` ago.
    typed_recently: bool,
    /// Any control has (or just had) the keyboard focus.
    focus: bool,
    /// A modal dialog is open.
    modal: bool,
    /// A menu, combo box, window or dialog that Escape should close is open.
    overlay: bool,
    /// The hold toggle would resume now (something is paused).
    resumes: bool,
    /// A job is running (Space pauses even over a focused control).
    running: bool,
}

/// The chord uses a modifier or an F-key, so it cannot be typed by accident.
fn deliberate(want: Modifiers, key: Key) -> bool {
    let f_key = key.name().strip_prefix('F').is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    want.any() || f_key
}

/// The platform's cut, copy, paste, select-all, undo or redo chord (Ctrl on
/// Windows and Linux, Cmd on macOS), which belongs to a text box.
fn text_editing(mods: Modifiers, key: Key) -> bool {
    mods.command && matches!(key, Key::X | Key::C | Key::V | Key::A | Key::Z | Key::Y)
}

/// A key that types a character (a letter, digit, punctuation or Space), so
/// with no modifier or only Shift it may be text meant for a text box.
fn typeable(key: Key) -> bool {
    let s = key.symbol_or_name();
    matches!(key, Key::Space | Key::Minus) || (s.chars().count() == 1 && s.is_ascii())
}

/// Takes a pressed key out of this frame's input, so the focused control
/// does not also react to it.
fn consume(ctx: &egui::Context, key: Key, mods: Modifiers) {
    ctx.input_mut(|i| {
        i.events.retain(|e| !matches!(e, egui::Event::Key { key: k, pressed: true, modifiers, .. } if *k == key && *modifiers == mods));
    });
}

impl App {
    /// Reads key presses for this frame and runs bound actions (see the
    /// module notes for when a shortcut is skipped).
    pub(super) fn handle_keys(&mut self, ctx: &egui::Context, m: &Option<MachineState>) {
        if self.key_capture.is_some() {
            self.capture_key(ctx);
            return;
        }
        let cfg = self.cfg();
        let loaded = cfg.is_object();
        // Before the settings load, the safety keys still work with their
        // default chords.
        let map: Vec<(String, String)> = if loaded {
            cfg["shortcuts"].as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string())).collect()).unwrap_or_default()
        } else {
            xsender_core::config::default_shortcuts().into_iter().collect()
        };
        let enabled = cfg["shortcuts_enabled"].as_bool().unwrap_or(true);
        let disabled: Vec<String> = serde_json::from_value(cfg["shortcuts_disabled"].clone()).unwrap_or_default();
        let kc = KeyContext {
            typing: ctx.text_edit_focused() || self.typing,
            typed_recently: self.typed_until.is_some_and(|t| Instant::now() < t),
            focus: ctx.memory(|mem| mem.focused().is_some()) || self.focus_last,
            modal: ctx.memory(|mem| mem.top_modal_layer().is_some()) || self.confirm_zero.is_some() || self.run_from_confirm || self.spindle_stop_ask,
            overlay: egui::Popup::is_any_open(ctx) || self.notices_open || self.editor.is_some() || self.key_map_open,
            resumes: m.as_ref().is_some_and(|m| self.toggle_resumes(m)),
            running: m.as_ref().is_some_and(|m| m.job.state == JobState::Running),
        };
        let pressed: Vec<(Key, Modifiers)> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } => Some((*key, *modifiers)),
                    _ => None,
                })
                .collect()
        });
        for (key, mods) in pressed {
            // One press runs one action. If a key is bound twice (from an
            // older settings file), the safety action wins.
            let mut hits: Vec<&String> = map
                .iter()
                .filter(|(action, chord)| {
                    let Some((want, k)) = keymap::parse_chord(chord) else { return false };
                    let off = disabled.contains(action) && action.as_str() != "shortcuts_toggle";
                    k == key && keymap::matches(want, mods) && !off && Self::key_allowed(action, want, key, loaded, enabled, &kc) && !(kc.typing && text_editing(mods, key))
                })
                .map(|(action, _)| action)
                .collect();
            hits.sort_by_key(|a| !SAFETY_ACTIONS.contains(&a.as_str()));
            if let Some(action) = hits.first().map(|a| a.to_string()) {
                consume(ctx, key, mods);
                self.run_action(&action, m, Some(key));
            } else if kc.typed_recently && self.typed_told != self.typed_until {
                // A shortcut the typing cooldown held back says so once per
                // cooldown, so a deliberate Shift+letter is not silently lost.
                let after = KeyContext { typed_recently: false, ..kc };
                let held = map.iter().any(|(action, chord)| {
                    let Some((want, k)) = keymap::parse_chord(chord) else { return false };
                    let off = disabled.contains(action) && action.as_str() != "shortcuts_toggle";
                    k == key && keymap::matches(want, mods) && !off && Self::key_allowed(action, want, key, loaded, enabled, &after)
                });
                if held {
                    self.typed_told = self.typed_until;
                    self.be.shared.lock().unwrap().toast(TYPED_SKIPPED, false);
                }
            }
        }
    }

    /// The chord of the first of `actions` that a key press would run when
    /// nothing has the keyboard, as text for a key hint ("Ctrl+X"). Unbound
    /// and switched-off actions are skipped; with shortcuts off, only the
    /// safety actions on a deliberate chord still count.
    pub(super) fn key_hint(&self, actions: &[&str]) -> Option<String> {
        let cfg = self.cfg();
        let enabled = cfg["shortcuts_enabled"].as_bool().unwrap_or(true);
        let disabled: Vec<String> = serde_json::from_value(cfg["shortcuts_disabled"].clone()).unwrap_or_default();
        let defaults = xsender_core::config::default_shortcuts();
        actions.iter().find_map(|action| {
            if disabled.iter().any(|d| d == action) && *action != "shortcuts_toggle" {
                return None;
            }
            let chord = match cfg["shortcuts"].as_object() {
                Some(map) => map.get(*action).and_then(Value::as_str).unwrap_or("").to_string(),
                None => defaults.get(*action).cloned().unwrap_or_default(),
            };
            let (want, key) = keymap::parse_chord(&chord)?;
            let runs = enabled || (SAFETY_ACTIONS.contains(action) && deliberate(want, key));
            // A bare Escape stops the job only on a second press.
            let twice = *action == "job_stop" && key == Key::Escape && !want.any();
            runs.then(|| if twice { ESCAPE_TWICE_HINT.to_string() } else { keymap::format_chord(want, key) })
        })
    }

    /// Whether a matched shortcut may run in this keyboard context.
    fn key_allowed(action: &str, want: Modifiers, key: Key, loaded: bool, enabled: bool, kc: &KeyContext) -> bool {
        // The hold toggle bypasses the checks only to hold; when it would
        // resume, it waits like any other shortcut.
        let holds = action != "hold_toggle" || !kc.resumes;
        let strong_safety = SAFETY_ACTIONS.contains(&action) && deliberate(want, key) && holds;
        if !strong_safety {
            if kc.typing || !loaded {
                return false;
            }
            // Text typed just after leaving a text box. Pausing and the
            // view change nothing on the machine, so they need no wait.
            let harmless = action == "job_pause" || action.starts_with("view_");
            if kc.typed_recently && !harmless && typeable(key) && !(want.ctrl || want.alt || want.command || want.mac_cmd) {
                return false;
            }
            // The on/off toggle itself always works.
            if !enabled && action != "shortcuts_toggle" {
                return false;
            }
            if kc.modal {
                return false;
            }
        }
        // Escape closes the open menu or dialog, or leaves the control.
        if key == Key::Escape && (kc.overlay || kc.modal || kc.focus) {
            return false;
        }
        // A bare Space or Enter presses the focused control – but while a
        // job runs, Space (pause) wins over a focused slider or button.
        let pause_wins = action == "job_pause" && kc.running && key == Key::Space;
        if matches!(key, Key::Space | Key::Enter) && !want.any() && kc.focus && !pause_wins {
            return false;
        }
        true
    }

    /// Records the next chord as the binding being set; Escape cancels.
    fn capture_key(&mut self, ctx: &egui::Context) {
        let Some(action) = self.key_capture.clone() else { return };
        let got = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                _ => None,
            })
        });
        if let Some((k, mods)) = got {
            if k != Key::Escape || mods.any() {
                let chord = keymap::format_chord(mods, k);
                match self.chord_owner(&chord, &action) {
                    Some(other) => self.refuse(&format!("{chord} is already the key for {other}. Remove it there first.")),
                    None => self.cfg_set(json!({ "shortcuts": { action: chord } })),
                }
            }
            self.key_capture = None;
        }
    }

    /// The action (in plain words) other than `action` that `chord` already
    /// runs, if any.
    fn chord_owner(&self, chord: &str, action: &str) -> Option<String> {
        let norm = |c: &str| keymap::parse_chord(c).map(|(m, k)| keymap::format_chord(m, k));
        let want = norm(chord)?;
        let cfg = self.cfg();
        let (id, _) = cfg["shortcuts"].as_object()?.iter().find(|(id, c)| id.as_str() != action && norm(c.as_str().unwrap_or("")).as_deref() == Some(want.as_str()))?;
        Some(match id.strip_prefix("macro:") {
            Some(name) => format!("the macro {name}"),
            None => keymap::ACTIONS.iter().find(|a| a.id == id).map(|a| a.label.to_string()).unwrap_or_else(|| id.clone()),
        })
    }

    /// Refuses a file action while a job is being sent.
    fn file_action_allowed(&self, m: &Option<MachineState>) -> bool {
        let busy = m.as_ref().is_some_and(gate::job_active);
        if busy {
            self.be.shared.lock().unwrap().toast(super::job::LOAD_BUSY, true);
        }
        !busy
    }

    /// Says why a shortcut did nothing.
    fn refuse(&self, why: &str) {
        self.be.shared.lock().unwrap().toast(why, true);
    }

    /// Runs the action when the gate is open; otherwise says why in a toast.
    fn gated(&self, g: gate::Gate) -> bool {
        if !g.allowed() {
            self.refuse(g.reason());
        }
        g.allowed()
    }

    /// Runs one bindable action (also used by tests and the shortcut table).
    /// Actions that move the machine, change zero or load a file ask the
    /// same gates as their buttons.
    pub fn run_action(&mut self, action: &str, m: &Option<MachineState>, key: Option<egui::Key>) {
        let free = || m.as_ref().map(gate::machine_free).unwrap_or_else(|| gate::Gate::closed("Connect a machine first"));
        if let Some(name) = action.strip_prefix("macro:") {
            if self.gated(free()) {
                self.be.call("macro_run", json!({ "name": name }));
            }
            return;
        }
        if let Some(d) = jog_dirs(action) {
            let g = m.as_ref().map(gate::can_jog).unwrap_or_else(|| gate::Gate::closed("Connect a machine first"));
            if self.gated(g) {
                match key {
                    Some(k) => self.start_hold(d, HoldSource::Key(k)),
                    None => self.jog_step(d),
                }
            }
            return;
        }
        let call = |s: &Self, op: &str, a: serde_json::Value| s.be.call(op, a);
        match action {
            "probe_start" => {
                // Through `switch_tab` (unapplied firmware settings ask
                // first) and with the panel shown (UX-L11); the step opens
                // as the Probe… button's does, with a fresh circuit test.
                self.panel_hidden = false;
                self.switch_tab(Tab::Probe);
                if self.tab == Tab::Probe {
                    self.open_probe_start(ProbeAt::Tab);
                }
            }
            "probe_confirm" => {
                // The same start and checks as the button, so the result
                // card and its Undo belong to this probe.
                if let Some(m) = m.as_ref().filter(|_| self.probe_confirm && self.tab == Tab::Probe)
                    && self.gated(self.probe_gate(m))
                {
                    if self.probe_circuit_ok() || self.probe_untested_ask {
                        // Closes the step as its Start button does.
                        self.close_probe_start();
                        self.start_probe(m);
                    } else {
                        self.refuse(super::probe::UNTESTED);
                    }
                }
            }
            "jog_stop" => {
                self.jog_hold = None;
                call(self, "jog_stop", json!({}));
            }
            "jog_preset_rapid" => self.select_preset("rapid"),
            "jog_preset_normal" => self.select_preset("normal"),
            "jog_preset_precise" => self.select_preset("precise"),
            "jog_preset_next" => {
                let next = match self.preset.as_str() {
                    "rapid" => "normal",
                    "normal" => "precise",
                    _ => "rapid",
                };
                self.select_preset(next);
            }
            "zero_x" | "zero_y" | "zero_z" | "zero_a" | "zero_all" => {
                let axes = match action {
                    "zero_x" => Some("X"),
                    "zero_y" => Some("Y"),
                    "zero_z" => Some("Z"),
                    "zero_a" => Some("A"),
                    _ => None,
                };
                match m.as_ref() {
                    Some(m) => self.zero_request(m, axes),
                    None => self.refuse("Connect a machine first"),
                }
            }
            "goto_zero_x" | "goto_zero_y" | "goto_zero_z" | "goto_zero_xy" => {
                let axes = action.trim_start_matches("goto_zero_").to_uppercase();
                // The same gate as the Go to buttons: X and Y wait for a
                // trusted position and a known safe height.
                let mv = Axis::from_letter(&axes).map_or(Move::GotoXY, Move::GotoAxis);
                let g = m.as_ref().map(|m| self.move_gate(m, mv)).unwrap_or_else(|| gate::Gate::closed("Connect a machine first"));
                if self.gated(g) {
                    call(self, "goto_zero", json!({ "axes": axes }));
                }
            }
            "goto_zero_a" if self.gated(free()) => call(self, "console_send", json!({ "line": "G90 G0 A0" })),
            "home" => {
                // Homing clears some alarms; the same rule as every Home button.
                let g = m.as_ref().map(gate::can_home).unwrap_or_else(|| gate::Gate::closed("Connect a machine first"));
                if self.gated(g) {
                    call(self, "home", json!({}));
                }
            }
            "unlock" => call(self, "unlock", json!({})),
            "soft_reset" => call(self, "soft_reset", json!({})),
            "status_report" => self.be.fetch("status_full", "status_full", json!({})),
            "feed_hold" => self.hold(),
            "cycle_start" => self.cycle_start_key(m.as_ref()),
            "job_run" => {
                if let Some(m) = m.as_ref()
                    && self.gated(self.run_gate(m))
                {
                    self.start_run();
                }
            }
            "job_pause" => {
                // Space pauses a running job. It never resumes: a stray
                // press must not restart the spindle and motion.
                if let Some(m) = m.as_ref() {
                    if m.job.state == JobState::Running {
                        call(self, "job_pause", json!({}));
                    } else if !matches!(self.go_on(m), GoOn::Nothing) {
                        let key = self.key_hint(&["hold_toggle"]).map(|k| format!(" or {k}")).unwrap_or_default();
                        self.be.shared.lock().unwrap().toast(format!("Space only pauses. Resume with the Resume button{key}."), false);
                    }
                }
            }
            "job_stop" => {
                if key == Some(Key::Escape) {
                    self.escape_stop(m);
                } else {
                    call(self, "job_stop", json!({}));
                }
            }
            "spindle_cw" if self.gated(free()) => call(self, "spindle", json!({ "state": "cw", "rpm": self.rpm })),
            "spindle_ccw" if self.gated(free()) => call(self, "spindle", json!({ "state": "ccw", "rpm": self.rpm })),
            "spindle_off" => self.stop_spindle_request(m.as_ref()),
            "coolant_mist" => call(self, "coolant", json!({ "mist": true })),
            "coolant_flood" => call(self, "coolant", json!({ "flood": true })),
            "coolant_off" => call(self, "coolant", json!({ "flood": false, "mist": false })),
            "hold_toggle" => {
                // One key for hold and go on, for jobs, jogs and manual
                // moves: exactly one call – resume what is paused, else hold.
                match m.as_ref() {
                    Some(m) if self.toggle_resumes(m) => self.resume_key(m),
                    _ => self.hold(),
                }
            }
            "clear_error" => {
                self.job_summary = None;
                if m.as_ref().is_some_and(|m| m.status.state == "Alarm") {
                    call(self, "unlock", json!({}));
                }
                self.be.shared.lock().unwrap().toasts.retain(|t| !t.error);
            }
            "file_open" if self.file_action_allowed(m) => self.open_file_dialog(),
            "file_unload" if self.file_action_allowed(m) => call(self, "file_unload", json!({})),
            "feed_plus_10" => call(self, "override", json!({ "target": "feed", "action": "plus10" })),
            "feed_minus_10" => call(self, "override", json!({ "target": "feed", "action": "minus10" })),
            "feed_plus_1" => call(self, "override", json!({ "target": "feed", "action": "plus1" })),
            "feed_minus_1" => call(self, "override", json!({ "target": "feed", "action": "minus1" })),
            "spindle_plus_1" => call(self, "override", json!({ "target": "spindle", "action": "plus1" })),
            "spindle_minus_1" => call(self, "override", json!({ "target": "spindle", "action": "minus1" })),
            "rapid_100" => call(self, "override", json!({ "target": "rapid", "action": "100" })),
            "rapid_50" => call(self, "override", json!({ "target": "rapid", "action": "50" })),
            "rapid_25" => call(self, "override", json!({ "target": "rapid", "action": "25" })),
            "feed_reset" => call(self, "override", json!({ "target": "feed", "action": "reset" })),
            "spindle_plus_10" => call(self, "override", json!({ "target": "spindle", "action": "plus10" })),
            "spindle_minus_10" => call(self, "override", json!({ "target": "spindle", "action": "minus10" })),
            "spindle_reset" => call(self, "override", json!({ "target": "spindle", "action": "reset" })),
            "view_3d" => self.view.set_view(View::Iso),
            "view_top" => self.view.set_view(View::Top),
            "view_front" => self.view.set_view(View::Front),
            "view_right" => self.view.set_view(View::Right),
            "view_left" => self.view.set_view(View::Left),
            "rotary_toggle" => self.toggle_rotary(m),
            "tool_change_ack" => {
                if m.as_ref().is_some_and(|m| m.status.state == "Tool") {
                    self.be.call("toolchange_ack", json!({}));
                }
            }
            "view_cycle" => self.view.cycle(),
            "view_zoom_in" => self.view.zoom_by(1.25),
            "view_zoom_out" => self.view.zoom_by(1.0 / 1.25),
            "view_fit" => {
                self.view.follow_fit = true;
                let v = self.view.current;
                self.view.set_view(v);
            }
            "view_lightweight" => self.view.lightweight = !self.view.lightweight,
            "tab_control" => self.switch_tab(Tab::Control),
            "tab_probe" => self.switch_tab(Tab::Probe),
            "tab_macros" => self.switch_tab(Tab::Macros),
            "tab_tools" => self.switch_tab(Tab::Tools),
            "tab_settings" => self.switch_tab(Tab::Settings),
            "tab_info" => self.switch_tab(Tab::Info),
            "toggle_console" => self.console_open = !self.console_open,
            "shortcuts_toggle" => {
                let on = self.cfg()["shortcuts_enabled"].as_bool().unwrap_or(true);
                self.cfg_set(json!({ "shortcuts_enabled": !on }));
            }
            _ => {}
        }
    }

    /// The hold toggle would resume now: something is paused and nothing
    /// moves. While a jog or a move runs it holds, even during a paused job
    /// (a jog at a tool change).
    pub(super) fn toggle_resumes(&self, m: &MachineState) -> bool {
        !gate::moving(m) && !matches!(self.go_on(m), GoOn::Nothing)
    }

    /// A bound cycle start key. A paused or stopping job goes on only
    /// through the one resume function and its checks – never by a raw
    /// cycle start, which the daemon turns into a resume. That holds while
    /// the controller still reads Run or Jog too: the moves queued before a
    /// rejected line keep running, and the snapshot can read Jog for a
    /// moment after a jog ends. A raw cycle start goes out only when the
    /// snapshot is known and nothing is paused (a plain feed hold is
    /// resumed through the resume function as well). Without a connected
    /// machine it refuses (code L4).
    fn cycle_start_key(&mut self, m: Option<&MachineState>) {
        let Some(m) = m.filter(|m| m.connection.state == xsender_core::state::ConnState::Connected) else {
            self.refuse("Connect a machine first");
            return;
        };
        match m.job.state {
            JobState::Stopping => self.refuse("The job is stopping"),
            _ if m.stopping => self.refuse("The machine is stopping"),
            JobState::Paused if gate::moving(m) => self.refuse(WAIT_FOR_STOP),
            JobState::Paused => self.resume_key(m),
            _ if self.toggle_resumes(m) => self.resume_key(m),
            _ => self.be.call("cycle_start", json!({})),
        }
    }

    /// Resumes from the keyboard through the one resume function; when it
    /// may not go on now (steps not done, alarm, door) it says why instead.
    fn resume_key(&mut self, m: &MachineState) {
        if let Some(g) = self.go_on(m).gate()
            && !g.allowed()
        {
            self.refuse(g.reason());
            return;
        }
        self.resume(m);
    }

    /// A bare Escape stops the job only when pressed again within a second
    /// (it is the reflex key for "close"); the first press says so. With no
    /// job it does nothing.
    fn escape_stop(&mut self, m: &Option<MachineState>) {
        if !m.as_ref().is_some_and(gate::job_active) {
            self.escape_at = None;
            return;
        }
        let now = Instant::now();
        if self.escape_at.is_some_and(|t| now.duration_since(t) <= ESCAPE_AGAIN) {
            self.escape_at = None;
            self.be.call("job_stop", json!({}));
        } else {
            self.escape_at = Some(now);
            self.be.shared.lock().unwrap().toast(ESCAPE_AGAIN_TEXT, false);
        }
    }
}
