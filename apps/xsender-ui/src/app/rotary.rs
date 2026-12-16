//! Rotary (A axis): the Rotary page, the rotary 3D view, the rotary file
//! prompt and the mode shortcut.

use super::gate::Gate;
use super::probe_start::{ProbeAt, CLIP_ON};
use super::{btn, App, Program};
use crate::theme::{section, space, ty, Tone, T};
use crate::ui_kit;
use egui::RichText;
use serde_json::{json, Value};
use std::sync::Arc;
use xsender_core::state::{ConnState, MachineState};
use xsender_gcode::Segment;

/// The rotary is on the Y port and rotary mode is on: Y carries the angle.
pub fn y_port_active(cfg: &Value, m: &MachineState) -> bool {
    let r = &cfg["rotary"];
    if !r["enabled"].as_bool().unwrap_or(false) {
        return false;
    }
    match r["port"].as_str().unwrap_or("auto") {
        "y_port" => true,
        "a_axis" => false,
        _ => !(m.connection.axes.as_deref().is_some_and(|a| a.contains('A')) || m.status.a.is_some()),
    }
}

/// Live rotary angle in degrees.
pub fn current_a(cfg: &Value, m: &MachineState) -> f64 {
    if y_port_active(cfg, m) {
        m.status.wpos[1]
    } else {
        m.status.a.unwrap_or(0.0)
    }
}

pub struct Surf {
    pub length: f64,
    pub start: f64,
    pub finish: f64,
    pub stepdown: f64,
    pub bit: f64,
    pub stepover: f64,
    pub feed: f64,
    pub rpm: f64,
}

impl Default for Surf {
    fn default() -> Self {
        Surf { length: 100.0, start: 50.0, finish: 40.0, stepdown: 2.0, bit: 6.35, stepover: 50.0, feed: 1500.0, rpm: 17000.0 }
    }
}

#[derive(Default)]
pub struct RotaryUi {
    pub surf: Surf,
    pub track_layout: Option<&'static str>,
    pub track_bit: Option<f64>,
    cache: Option<(u64, i64, i64, Arc<Vec<Segment>>)>,
    pub prompt_seen: Option<u64>,
    pub resolution: Option<f64>,
    pub max_rate: Option<f64>,
    pub probe_offset: Option<f64>,
    /// File revision the person chose to run with rotary mode off.
    pub run_without: Option<u64>,
    /// "Run without rotary…" waits for its confirm.
    pub ask_without: bool,
    /// The open part of the Rotary page.
    pub tab: RotaryTab,
}

/// Parts of the Rotary page.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum RotaryTab {
    #[default]
    Setup,
    Zero,
    Make,
}

/// A rotary file's toolpath as the view draws it (wrapped onto the
/// cylinder), and where the tool sits on it.
type RotaryScene = (Arc<Vec<Segment>>, Option<[f64; 3]>);

/// Steps per degree and max speed before anything was saved.
const DEFAULT_RESOLUTION: f64 = 19.75308642;
const DEFAULT_MAX_RATE: f64 = 8000.0;
/// Values closer than this count as saved.
const SAME: f64 = 1e-9;

/// "Before probing" lines for the rotary probes: each touches the stock (or
/// the bed) itself, with no plate between.
const STOCK_TOUCH: [&str; 2] = [CLIP_ON, "Jog the bit a few mm above the top of the stock."];
const BED_TOUCH: [&str; 3] = ["Take the stock out of the chuck.", CLIP_ON, "Jog the bit a few mm above the bed."];
const CENTRE_TOUCH: [&str; 2] = [CLIP_ON, "Jog the bit a few mm above the middle of the stock."];

/// Whether xsender's steps per degree should get the "Not on the board yet"
/// chip: the board has another value where rotary steps are written ($101
/// with rotary mode on, $103), and xsender's value is one a person chose.
/// The generic default is never pushed over a board's own value (H52).
fn steps_not_on_board(saved: f64, board_now: Option<f64>, writes: bool) -> bool {
    writes && (saved - DEFAULT_RESOLUTION).abs() > SAME && board_now.is_some_and(|v| (v - saved).abs() > SAME)
}

/// The rotary sits (or would sit, in rotary mode) on the Y port.
fn rotary_on_y_port(cfg: &Value, m: &MachineState) -> bool {
    let has_a = m.connection.axes.as_deref().is_some_and(|a| a.contains('A')) || m.status.a.is_some();
    match cfg["rotary"]["port"].as_str().unwrap_or("auto") {
        "y_port" => true,
        "a_axis" => false,
        _ => !has_a,
    }
}

/// How a loaded file fits the rotary setup.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum RotaryFit {
    /// Not a rotary file, or rotary mode is on and fits it.
    Fine,
    /// The file turns A but rotary mode is off.
    RotaryOff,
    /// The file moves A and Y together but the rotary is on the Y port.
    FourAxisOnYPort,
}

/// A neutral button whose long label wraps in the room left instead of
/// running past the card edge (the kit's buttons never wrap), at the
/// control height. Its accessible name is the whole label.
fn wrapping_btn(ui: &mut egui::Ui, text: &str, g: &Gate) -> egui::Response {
    let room = (ui.available_width() - 2.0 * ui.spacing().button_padding.x).max(0.0);
    let font = egui::TextStyle::Button.resolve(ui.style());
    // The button's own text colour when on; the kit's dim when off.
    let color = if g.allowed() { egui::Color32::PLACEHOLDER } else { T.dim };
    let label = ui.painter().layout(text.to_string(), font, color, room);
    g.explain(ui_kit::btn_h(ui, label, g.allowed(), crate::theme::layout::current().control_h))
}

impl App {
    /// The toolpath to draw for a rotary file, and where the tool sits.
    pub(super) fn rotary_scene(&mut self, prog: &Program, status: &Option<Value>, m: &Option<MachineState>) -> Option<RotaryScene> {
        if !prog.segments.iter().any(|s| s.a != [0.0, 0.0]) {
            return None;
        }
        let cfg = self.cfg();
        let info = status.as_ref().map(|s| s["file"]["info"].clone()).unwrap_or(Value::Null);
        let dia = info["cylinder_diameter"].as_f64();
        let shift = match dia {
            Some(d) if cfg["rotary"]["diameter_offset"].as_bool().unwrap_or(false) && !info["y_used"].as_bool().unwrap_or(false) => d / 2.0,
            _ => 0.0,
        };
        let a = m.as_ref().map(|m| current_a(&cfg, m)).unwrap_or(0.0);
        let key = (prog.revision, (a * 10.0).round() as i64, (shift * 100.0).round() as i64);
        let segs = match &self.rot.cache {
            Some((r, ka, ks, s)) if (*r, *ka, *ks) == key => s.clone(),
            _ => {
                let s = Arc::new(crate::viewport::rotary_segments(&prog.segments, a, shift));
                self.rot.cache = Some((key.0, key.1, key.2, s.clone()));
                s
            }
        };
        let tool = m.as_ref().filter(|m| m.connection.state == ConnState::Connected).map(|m| {
            let w = m.status.wpos;
            let y = if y_port_active(&cfg, m) { 0.0 } else { w[1] };
            [w[0], y, w[2] + shift]
        });
        Some((segs, tool))
    }

    /// How the loaded file fits the rotary setup.
    pub(super) fn rotary_fit(&self, file: &Value, m: Option<&MachineState>) -> RotaryFit {
        let info = &file["info"];
        if !info["a_used"].as_bool().unwrap_or(false) {
            return RotaryFit::Fine;
        }
        let cfg = self.cfg();
        let on = cfg["rotary"]["enabled"].as_bool().unwrap_or(false);
        let four = info["y_used"].as_bool().unwrap_or(false);
        // Where the rotary would sit with rotary mode on.
        let y_port = m.is_some_and(|m| {
            let mut c = (*cfg).clone();
            c["rotary"]["enabled"] = json!(true);
            y_port_active(&c, m)
        });
        if four && y_port {
            RotaryFit::FourAxisOnYPort
        } else if !on {
            RotaryFit::RotaryOff
        } else {
            RotaryFit::Fine
        }
    }

    /// Whether the rotary setup lets the loaded file run. A rotary file with
    /// rotary mode off runs only after "Run without rotary…" was confirmed
    /// for this file.
    pub(super) fn rotary_run_gate(&self, file: &Value, m: Option<&MachineState>) -> Gate {
        match self.rotary_fit(file, m) {
            RotaryFit::Fine => Gate::open(),
            RotaryFit::RotaryOff if self.rot.run_without.is_some() && self.rot.run_without == file["revision"].as_u64() => Gate::open(),
            // Read after "Run is off:" – no second colon (UX-L8).
            RotaryFit::RotaryOff => Gate::closed("This is a rotary file – turn rotary mode on, or choose Run without rotary"),
            RotaryFit::FourAxisOnYPort => Gate::closed("The program moves A and Y together; with the rotary on the Y port it cannot run"),
        }
    }

    /// A rotary file does not fit the rotary setup: say so, and offer to
    /// turn rotary mode on or, once confirmed, to run without it.
    pub(super) fn rotary_prompt(&mut self, ui: &mut egui::Ui, file: &Value, m: Option<&MachineState>) {
        let rev = file["revision"].as_u64();
        if rev.is_none() || self.rot.prompt_seen == rev {
            return;
        }
        let fit = self.rotary_fit(file, m);
        let (title, text) = match fit {
            RotaryFit::FourAxisOnYPort => ("4-axis file loaded", "The program moves A and Y together. With the rotary on the Y port it cannot run."),
            RotaryFit::RotaryOff => ("Rotary file loaded", "The program turns the A axis. Turn rotary mode on if the rotary is fitted."),
            RotaryFit::Fine => return,
        };
        let free = m.map(super::gate::machine_free).unwrap_or_else(|| Gate::closed("Connect a machine first"));
        ui_kit::inset(ui, Tone::Warn, |ui| {
            ui.label(RichText::new(title).family(ty::semibold()).color(T.warn));
            ui.label(RichText::new(text).small());
            if fit == RotaryFit::FourAxisOnYPort {
                if btn(ui, "Close", true) {
                    self.rot.prompt_seen = rev;
                }
                return;
            }
            if self.rot.ask_without {
                ui.label(RichText::new("Run it with rotary mode off? The A moves go to the controller as written.").small().color(T.warn));
                ui.horizontal(|ui| {
                    if btn(ui, "Keep it blocked", true) {
                        self.rot.ask_without = false;
                    }
                    if btn(ui, "Yes, run without rotary", true) {
                        self.rot.ask_without = false;
                        self.rot.run_without = rev;
                        self.rot.prompt_seen = rev;
                    }
                });
                return;
            }
            ui.horizontal(|ui| {
                if super::control::gated_btn(ui, "Turn rotary mode on", &free).clicked() {
                    self.be.call_toast("rotary_mode", json!({ "on": true }), "Rotary mode on");
                    self.rot.prompt_seen = rev;
                }
                if btn(ui, "Run without rotary…", true) {
                    self.rot.ask_without = true;
                }
            });
        });
    }

    pub(super) fn toggle_rotary(&mut self, m: &Option<MachineState>) {
        // Rotary mode rewrites axis settings: not while a job is being sent.
        if m.as_ref().is_some_and(|m| super::gate::machine_free(m).allowed()) {
            let on = !self.cfg()["rotary"]["enabled"].as_bool().unwrap_or(false);
            self.be.call_toast("rotary_mode", json!({ "on": on }), if on { "Rotary mode on" } else { "Rotary mode off" });
        }
    }

    /// The Rotary page in Tools: the mode and angle on top, then Setup, Zero
    /// and Make a job.
    pub(super) fn rotary_page(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let cfg = self.cfg();
        let on = cfg["rotary"]["enabled"].as_bool().unwrap_or(false);
        let free = super::gate::machine_free(m);
        section(ui, "Rotary");
        ui_kit::inset(ui, if on { Tone::Ok } else { Tone::Neutral }, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(if on { "Rotary mode is on" } else { "Rotary mode is off" }).family(ty::semibold()).color(if on { T.ok } else { T.text }));
                super::control::right_aligned(ui, "rotary_mode_btn", |ui| {
                    if super::control::gated_btn(ui, if on { "Turn rotary mode off" } else { "Turn rotary mode on" }, &free).clicked() {
                        self.be.call_toast("rotary_mode", json!({ "on": !on }), if on { "Rotary mode off" } else { "Rotary mode on" });
                    }
                });
            });
            let a = current_a(&cfg, m);
            let r = ui.label(RichText::new(format!("A {a:.2}°")).monospace().size(ty::HEADING));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("Rotary angle {a:.2} degrees")));
        });
        ui.add_space(space::XS);
        let mut tab = self.rot.tab;
        if ui_kit::segmented_fill(ui, &mut tab, &[(RotaryTab::Setup, "Setup"), (RotaryTab::Zero, "Zero"), (RotaryTab::Make, "Make a job")]) {
            self.rot.tab = tab;
        }
        match self.rot.tab {
            RotaryTab::Setup => self.rotary_setup(ui, m, &cfg),
            RotaryTab::Zero => self.rotary_zero(ui, m, &cfg),
            RotaryTab::Make => self.rotary_make(ui, m),
        }
    }

    /// Setup: wiring, steps per degree and speed (held until saved, with an
    /// Unsaved chip and Revert), limits, the 3D view option.
    fn rotary_setup(&mut self, ui: &mut egui::Ui, m: &MachineState, cfg: &Value) {
        let r = &cfg["rotary"];
        let on = r["enabled"].as_bool().unwrap_or(false);
        let port = r["port"].as_str().unwrap_or("auto").to_string();
        let y_port = rotary_on_y_port(cfg, m);
        // Saving writes steps per degree to the board ($101 or $103) except
        // for a Y-port rotary with rotary mode off, which only keeps them
        // for later: a write needs a quiet machine (no paused job either).
        let writes = on || !y_port;
        let save = if writes { super::gate::machine_quiet(m) } else { super::gate::Gate::open() };

        section(ui, "Wiring");
        ui_kit::inset(ui, Tone::Neutral, |ui| {
            ui_kit::form_row(ui, "Wiring", |ui| {
                let mut p = port.clone();
                let opts = [("auto".to_string(), "Auto"), ("a_axis".to_string(), "A axis"), ("y_port".to_string(), "Y port")];
                let changed = ui.add_enabled_ui(!on, |ui| ui_kit::segmented(ui, &mut p, &opts)).inner;
                if changed {
                    self.cfg_set(json!({ "rotary": { "port": p } }));
                }
            });
            if on {
                ui_kit::help(ui, "Turn rotary mode off to change the wiring.");
            }
            if y_port {
                for (k, t) in [("force_soft_limits", "Keep soft limits on in rotary mode ($20)"), ("force_hard_limits", "Keep hard limits on in rotary mode ($21)")] {
                    let mut v = r[k].as_bool().unwrap_or(false);
                    if ui.add_enabled(!on, egui::Checkbox::new(&mut v, t)).changed() {
                        self.cfg_set(json!({ "rotary": { k: v } }));
                    }
                }
            }
        });
        ui_kit::about(
            ui,
            "the wiring",
            if y_port {
                "Rotary on the Y port. In rotary mode xsender puts the rotary values into $101/$111 and sends A moves as Y; it puts your values back when you turn it off. Auto uses A when the board reports it."
            } else {
                "The board has its own A axis (for example TwoTrees TTC450 Ultra or TTC6050). A moves go to A; Y is never used for the rotary. Auto uses A when the board reports it."
            },
        );

        section(ui, "Rotary settings");
        // A board with its own A axis that reports $103 and $113: its values
        // are the ones in use (the core keeps them; hazard H52), so they are
        // the baseline here too, not xsender's stored ones.
        let board = if y_port { None } else { m.setting_f64(103).zip(m.setting_f64(113)).filter(|(r, x)| *r > 0.0 && *x > 0.0) };
        let saved_res = board.map_or_else(|| r["resolution"].as_f64().unwrap_or(DEFAULT_RESOLUTION), |b| b.0);
        let saved_max = board.map_or_else(|| r["max_rate"].as_f64().unwrap_or(DEFAULT_MAX_RATE), |b| b.1);
        let mut res = self.rot.resolution.unwrap_or(saved_res);
        let mut max = self.rot.max_rate.unwrap_or(saved_max);
        ui_kit::inset(ui, Tone::Neutral, |ui| {
            super::prefs::field_id(ui, "Steps per degree", |ui, l| ui.add(egui::DragValue::new(&mut res).range(0.001..=100000.0).speed(0.01).max_decimals(5)).labelled_by(l));
            super::prefs::field_id(ui, "Max speed", |ui, l| ui.add(egui::DragValue::new(&mut max).range(1.0..=1_000_000.0).speed(10.0).suffix(" °/min")).labelled_by(l));
            let fw = m.setting_f64(if y_port { 101 } else { 103 });
            ui_kit::help(ui, &match fw {
                _ if board.is_some() => "The board's own values ($103, $113). Saving writes new ones to the board.".into(),
                Some(v) if !y_port || on => format!("Board now: {v} steps/°"),
                // A axis: rotary mode writes nothing (H52); only Save does.
                None if !y_port => "Saving writes these to the board ($103, $113).".into(),
                _ => "Written to the board when rotary mode is on.".into(),
            });
            // Values saved while not connected that the board does not have.
            let in_use = board.or_else(|| if on && y_port { m.setting_f64(101).zip(m.setting_f64(111)) } else { None });
            if let Some((res_now, max_now)) = in_use {
                let waits = |k: &str, now: f64, unit: &str| r["unwritten"][k].as_f64().filter(|v| (v - now).abs() > SAME).map(|v| format!("{} {unit}", xsender_gcode::fmt_num(v)));
                let list: Vec<String> = [waits("resolution", res_now, "steps/°"), waits("max_rate", max_now, "°/min")].into_iter().flatten().collect();
                if !list.is_empty() {
                    let it = if list.len() > 1 { "them" } else { "it" };
                    ui_kit::help(ui, &format!("Saved while not connected, not on the board: {}. Enter {it} and save to write {it}.", list.join(", ")));
                }
            }
            let unsaved = (res - saved_res).abs() > SAME || (max - saved_max).abs() > SAME;
            let not_on_board = steps_not_on_board(saved_res, fw, writes);
            ui.horizontal(|ui| {
                if save.explain(ui_kit::btn_h(ui, "Save rotary settings", save.allowed(), crate::theme::layout::current().control_h)).clicked() {
                    // Only what the person changed: a value nobody entered must
                    // not reach the board. With no change, save both as shown.
                    let mut args = json!({});
                    let (res_new, max_new) = ((res - saved_res).abs() > SAME, (max - saved_max).abs() > SAME);
                    if res_new || !max_new {
                        args["resolution"] = json!(res);
                    }
                    if max_new || !res_new {
                        args["max_rate"] = json!(max);
                    }
                    let saved = args.clone();
                    self.be.call_then("rotary_settings", args, None, Some(move |s: &mut crate::backend::Shared, v: &Value| {
                        // The saved values are the new baseline for the Unsaved chip.
                        if let Some(c) = s.slots.get_mut("config") {
                            for (k, v) in saved.as_object().into_iter().flatten() {
                                c["rotary"][k] = v.clone();
                            }
                            // An older daemon does not send its settings back.
                            if v["config"].is_object() {
                                c["rotary"] = v["config"].clone();
                            }
                        }
                        s.toast_ok("Rotary settings saved".to_string());
                    }));
                }
                if not_on_board && !unsaved {
                    let r = ui_kit::badge(ui, "Not on the board yet – Save", T.warn);
                    ui_kit::tip(r, "The board uses other steps per degree than the ones saved here; Save writes these");
                }
                if unsaved {
                    ui_kit::badge(ui, "Unsaved", T.warn);
                    let r = ui_kit::btn_sm(ui, "Revert", true);
                    if ui_kit::tip(r, "Back to the saved values").clicked() {
                        res = saved_res;
                        max = saved_max;
                    }
                }
            });
        });
        if !save.allowed() {
            ui_kit::off_line(ui, "Saving is off", save.reason());
        }
        // Only edits are kept, so a late config load or a save moves the baseline.
        self.rot.resolution = ((res - saved_res).abs() > SAME).then_some(res);
        self.rot.max_rate = ((max - saved_max).abs() > SAME).then_some(max);

        section(ui, "Options");
        ui_kit::inset(ui, Tone::Neutral, |ui| {
            let mut d = r["diameter_offset"].as_bool().unwrap_or(false);
            if ui.checkbox(&mut d, "3D view: files zeroed on the stock surface").on_hover_text("Uses the \"Cylinder Dia:\" comment in the file to draw it around the axis. Default: off").changed() {
                self.cfg_set(json!({ "rotary": { "diameter_offset": d } }));
            }
            // The page switch lives in Settings › Machine only (plan D5).
        });
    }

    /// Zero: three numbered steps – test turn, Z on the axis, the centre.
    fn rotary_zero(&mut self, ui: &mut egui::Ui, m: &MachineState, cfg: &Value) {
        let r = &cfg["rotary"];
        let on = r["enabled"].as_bool().unwrap_or(false);
        let y_port = rotary_on_y_port(cfg, m);
        let free = super::gate::machine_free(m);
        let probe = if !free.allowed() {
            free.clone()
        } else if y_port && !on {
            Gate::closed("Turn rotary mode on first: the rotary is on the Y port")
        } else {
            Gate::open()
        };
        let centre = if !free.allowed() {
            free.clone()
        } else if on && y_port {
            Gate::closed("Turn rotary mode off first: Y must move the gantry")
        } else {
            Gate::open()
        };

        section(ui, "1 · Test turn");
        ui_kit::inset(ui, Tone::Neutral, |ui| {
            ui_kit::help(ui, "Turn the rotary a little to check the direction and that nothing is in the way.");
            ui.horizontal(|ui| {
                for (t, v) in [("A −10°", -10.0), ("A +10°", 10.0)] {
                    let resp = free.explain(ui_kit::motion_btn(ui, t, free.allowed()));
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, free.allowed(), format!("Jog A {v:+}°")));
                    if resp.clicked() {
                        self.be.call("jog", json!({ "a": v, "feed": 1000 }));
                    }
                }
            });
        });

        section(ui, "2 · Zero Z on the axis");
        let off = *self.rot.probe_offset.get_or_insert(r["probe_z_offset"].as_f64().unwrap_or(39.0));
        let mut off2 = off;
        ui_kit::inset(ui, Tone::Neutral, |ui| {
            // Typed, never dragged: a stray drag would move Z zero by the
            // change (hazard H45, plan A2).
            super::prefs::field_id(ui, "Surface above the axis", |ui, l| {
                ui.add(egui::DragValue::new(&mut off2).range(0.0..=500.0).speed(0.0).min_decimals(1).max_decimals(3).suffix(" mm"))
                    .labelled_by(l)
                    .on_hover_text("For round stock: half its diameter. The touch sets Z so 0 is the rotation axis.");
            });
            if self.probe_button(ui, m, ProbeAt::RotaryZ, &probe, &STOCK_TOUCH, |ui| super::control::gated_btn(ui, "Probe rotary Z", &probe)) {
                self.be.call_toast("rotary_probe_z", json!({ "offset": off2 }), "Rotary Z set");
            }
            if let Some(h) = xsender_core::profiles::get(cfg["machine_profile"].as_str().unwrap_or("")).and_then(|p| p.rotary).and_then(|r| r.axis_height) {
                ui_kit::help(ui, "Or, with nothing in the chuck:");
                let t = format!("Zero Z on the axis: touch the bed ({h} mm below the axis)");
                if self.probe_button(ui, m, ProbeAt::RotaryOnAxis, &probe, &BED_TOUCH, |ui| wrapping_btn(ui, &t, &probe)) {
                    self.be.call_toast("rotary_probe_z", json!({ "offset": -h }), "Rotary Z set");
                }
            }
        });
        self.rot.probe_offset = Some(off2);

        section(ui, "3 · Find the centre");
        ui_kit::inset(ui, Tone::Neutral, |ui| {
            ui_kit::help(ui, "Start above the middle of the stock. The probe touches the back and the front, sets Y 0 halfway and Z 0 on the axis.");
            if self.probe_button(ui, m, ProbeAt::RotaryCentre, &centre, &CENTRE_TOUCH, |ui| super::control::gated_btn(ui, "Find the rotary centre (Y and Z)", &centre)) {
                self.be.call_toast("rotary_find_center", json!({ "offset": off2 }), "Rotary centre set");
            }
            if on && y_port {
                ui.label(RichText::new("Turn rotary mode off first: Y must move the gantry.").small().color(T.warn));
            }
        });
    }

    /// Make a job: rotary surfacing and the track mounting holes.
    fn rotary_make(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let load = super::job::load_gate(Some(m));
        section(ui, "Rotary surfacing");
        ui_kit::inset(ui, Tone::Neutral, |ui| {
            ui_kit::help(ui, "Turns square stock round along X. Zero X at the stock end and Z on the axis first.");
            let s = &mut self.rot.surf;
            for (label, v, range, suffix) in [
                ("Length (X)", &mut s.length, 1.0..=5000.0, " mm"),
                ("Start diameter", &mut s.start, 1.0..=500.0, " mm"),
                ("Final diameter", &mut s.finish, 1.0..=500.0, " mm"),
                ("Stepdown", &mut s.stepdown, 0.05..=50.0, " mm"),
                ("Bit diameter", &mut s.bit, 0.1..=50.0, " mm"),
                ("Stepover", &mut s.stepover, 1.0..=100.0, " %"),
                ("Feed", &mut s.feed, 1.0..=20000.0, " mm/min"),
                ("Spindle speed", &mut s.rpm, 0.0..=60000.0, " rpm"),
            ] {
                super::prefs::field_id(ui, label, |ui, l| ui.add(egui::DragValue::new(v).range(range).speed(0.1).suffix(suffix)).labelled_by(l));
            }
            if self.rot.surf.finish > self.rot.surf.start {
                ui_kit::field_warning(ui, "The final diameter is larger than the start: nothing is cut");
            }
            if super::control::gated_btn(ui, "Make and load the surfacing job", &load).clicked() {
                let s = &self.rot.surf;
                self.be.call_toast(
                    "rotary_surfacing_generate",
                    json!({ "length": s.length, "start_diameter": s.start, "final_diameter": s.finish, "stepdown": s.stepdown, "bit_diameter": s.bit, "stepover": s.stepover, "feed": s.feed, "spindle_rpm": s.rpm }),
                    "Rotary surfacing job loaded",
                );
            }
        });

        section(ui, "Track mounting holes");
        ui_kit::inset(ui, Tone::Neutral, |ui| {
            ui_kit::help(ui, "Bores 12 mm holes for a rotary track (Sienci layout). Zero X/Y on the first hole and Z on the bed.");
            let layout = *self.rot.track_layout.get_or_insert("six_holes");
            ui.horizontal_wrapped(|ui| {
                for (v, t) in [("single_pair", "One pair"), ("six_holes", "6 holes"), ("ten_holes400", "10 holes (400 mm extension)"), ("ten_holes460", "10 holes (460 mm extension)")] {
                    if ui_kit::choice(ui, layout == v, t).clicked() {
                        self.rot.track_layout = Some(v);
                    }
                }
            });
            let bit = *self.rot.track_bit.get_or_insert(6.35);
            ui_kit::form_row(ui, "Bit", |ui| {
                for (v, t) in [(6.35, "1/4\""), (3.175, "1/8\"")] {
                    if ui_kit::choice(ui, bit == v, t).clicked() {
                        self.rot.track_bit = Some(v);
                    }
                }
            });
            if super::control::gated_btn(ui, "Make and load the hole job", &load).clicked() {
                let l = self.rot.track_layout.unwrap_or("six_holes");
                self.be.call_toast("rotary_track_holes_generate", json!({ "layout": l, "bit_diameter": self.rot.track_bit.unwrap_or(6.35) }), "Track hole job loaded");
            }
        });
    }
}
