//! Probe tab: probe type, routine, a plate-corner diagram, bit, settings, a
//! preview of the moves, a continuity check, a confirm step before any motion
//! and a result card with Undo.

use super::control::outline_btn;
use super::{btn, gate, App};
use crate::backend::Shared;
use crate::theme::{radius, section, space, ty, Tone, T};
use crate::ui_kit::{self, tone_btn};
use egui::{vec2, Align2, FontId, Rect, RichText, Sense, Stroke};
use serde_json::{json, Value};
use xsender_core::state::{ConnState, MachineState};

/// Undo the probe zero.
const UNDO_W: f32 = 80.0;

/// Common bit sizes: label and diameter in mm.
pub const BITS: &[(&str, f64)] = &[("1/8 in", 3.175), ("1/4 in", 6.35), ("1/2 in", 12.7), ("3 mm", 3.0), ("6 mm", 6.0), ("8 mm", 8.0), ("12 mm", 12.0)];
/// Plate corners as (key, label), laid out back row first like the table.
const CORNERS: [[(&str, &str); 2]; 2] = [[("back_left", "Back left"), ("back_right", "Back right")], [("front_left", "Front left"), ("front_right", "Front right")]];
/// Corner buttons on the plate diagram.
const CORNER_BTN: egui::Vec2 = egui::Vec2::new(96.0, 28.0);
/// Preview height, and the caption strip at its top that the path never
/// enters.
const PREVIEW_H: f32 = 120.0;
const CAPTION_H: f32 = 20.0;
/// Seconds per move while the preview plays.
const MOVE_SECS: f64 = 0.35;
/// Numbered step dots in the still preview.
const STEP_DOT: f32 = 7.0;

/// Step numbers closer than this to an earlier numbered dot are not drawn
/// (they would overprint it); the note under the preview lists them.
const STEP_MIN_GAP: f32 = 18.0;
/// A preview axis that moves less than this (mm) is drawn as not moving.
const SPAN_EPS: f64 = 1e-6;

/// Where a step number goes: up and right of its dot, or to the left when
/// that would leave the drawing.
fn step_label_rect(dot: egui::Pos2, size: egui::Vec2, area: Rect) -> Rect {
    let right = Rect::from_min_size(dot + vec2(STEP_DOT, -STEP_DOT - size.y), size);
    if right.max.x <= area.max.x && right.min.y >= area.min.y {
        return right;
    }
    let x = if right.max.x > area.max.x { dot.x - STEP_DOT - size.x } else { right.min.x };
    let y = if right.min.y < area.min.y { dot.y + STEP_DOT } else { right.min.y };
    Rect::from_min_size(egui::pos2(x, y), size)
}

/// The number of the placed dot nearest to `q`.
fn nearest(placed: &[(egui::Pos2, Rect, usize)], q: egui::Pos2) -> usize {
    placed.iter().min_by(|a, b| a.0.distance(q).total_cmp(&b.0.distance(q))).map(|p| p.2).unwrap_or(0)
}

/// "3", "3 and 5", "3–5", "2, 4 and 6".
fn step_list(steps: &[usize]) -> String {
    let mut runs: Vec<String> = vec![];
    let mut i = 0;
    while i < steps.len() {
        let mut j = i;
        while j + 1 < steps.len() && steps[j + 1] == steps[j] + 1 {
            j += 1;
        }
        runs.push(if j >= i + 2 { format!("{}–{}", steps[i], steps[j]) } else { steps[i..=j].iter().map(|s| s.to_string()).collect::<Vec<_>>().join(", ") });
        i = j + 1;
    }
    let all = runs.join(", ");
    match all.rfind(", ") {
        Some(k) => format!("{} and {}", &all[..k], &all[k + 2..]),
        None => all,
    }
}

/// The note under the preview for steps drawn without a number:
/// "Not numbered (same spot): steps 3–5 at 1; step 7 at 6." `None` when
/// every step is numbered.
fn shared_steps_note(shared: &[(usize, usize)]) -> Option<String> {
    let mut by_dot: Vec<(usize, Vec<usize>)> = vec![];
    for (k, at) in shared {
        match by_dot.iter_mut().find(|(d, _)| d == at) {
            Some((_, ks)) => ks.push(*k),
            None => by_dot.push((*at, vec![*k])),
        }
    }
    let parts: Vec<String> = by_dot
        .iter()
        .map(|(at, ks)| format!("{} {} at {at}", if ks.len() == 1 { "step" } else { "steps" }, step_list(ks)))
        .collect();
    (!parts.is_empty()).then(|| format!("Not numbered (same spot): {}.", parts.join("; ")))
}

/// Work axes a probe routine sets, for the Undo of its result.
fn probed_axes(kind: &str) -> &'static [usize] {
    match kind {
        "z" => &[2],
        "xy" => &[0, 1],
        "x" => &[0],
        "y" => &[1],
        _ => &[0, 1, 2],
    }
}

/// Why probing waits for the second step without a circuit test.
pub(super) const UNTESTED: &str = "Test the circuit first, or use \"Start without testing…\"";
/// At a tool change the Z routine goes through the helper (see
/// `App::start_probe`), so it counts for Continue.
pub(super) const TC_PROBE_HINT: &str = "At a tool change the Z probe goes through the tool-change helper, with the touch plate's thickness, and counts as Set Z for the new tool. It has no Undo there.";
/// Why a 3D probe waits at a tool change: the helper sets Z with the touch
/// plate's thickness, not the probe's tip offset.
pub(super) const TC_PROBE_3D: &str = "At a tool change Z is set with the touch plate's thickness – use the plate, or zero Z by hand";
/// Thickest plate or puck the window takes (mm).
const PLATE_MAX: f64 = 50.0;

/// Slot with the status report count at the probe's answer.
pub(super) const PROBE_SEQ: &str = "probe_result_seq";

/// The last probe: its routine (which axes it set) and what Undo restores.
/// `undo` is dropped once the context changes (see `ZeroUndo`).
pub(super) struct ProbeUndo {
    pub kind: String,
    /// No Undo in a waiting job: zero may not change there by hand.
    pub offers_undo: bool,
    pub undo: Option<super::control::ZeroUndo>,
}

impl App {
    /// Whether probing may start now: a free machine, or a tool-change
    /// pause with the controller idle and no helper step still being sent
    /// – there only the Z routine (only Z may change). Any other pause takes
    /// the Z routine too; the daemon puts the modes of the job back.
    pub(super) fn probe_gate(&self, m: &MachineState) -> gate::Gate {
        let g = gate::can_probe(m);
        if !g.allowed() || m.job.state != xsender_core::state::JobState::Paused {
            return g;
        }
        if !gate::tool_change_pause(m) {
            if self.job_in_relative_moves(m) {
                return gate::Gate::closed(gate::RELATIVE_JOB_WAITS);
            }
            return if self.probe_kind == "z" { g } else { gate::Gate::closed(format!("{} – choose the Z routine", gate::ONLY_Z_WHILE_A_JOB_WAITS)) };
        }
        let busy = self.tc_probe_or_zero_gate(m);
        if !busy.allowed() {
            return busy;
        }
        if self.probe_kind != "z" {
            return gate::Gate::closed(format!("{} – choose the Z routine", gate::ONLY_Z_AT_TOOL_CHANGE));
        }
        let z = self.tc_z_gate(m);
        if !z.allowed() {
            return z;
        }
        if self.cfg()["probe"]["plate"].as_str() == Some("probe3d") {
            return gate::Gate::closed(TC_PROBE_3D);
        }
        self.tc_plate_gate(m)
    }

    /// The last circuit test (since the confirm step opened) touched.
    pub(super) fn probe_circuit_ok(&self) -> bool {
        self.be.shared.lock().unwrap().slots.get("probe_test").is_some_and(|t| t["triggered"].as_bool().unwrap_or(false))
    }

    /// Arguments for `probe` / `probe_plan` from the tab's choices.
    fn probe_args(&self) -> Value {
        let mut a = json!({ "kind": self.probe_kind });
        if self.probe_kind != "z" {
            a["corner"] = json!(self.probe_corner);
            a["bit_diameter"] = json!(self.probe_bit);
        }
        a
    }

    pub(super) fn tab_probe(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let connected = m.connection.state == ConnState::Connected;
        let free = self.probe_gate(m);
        let cfg = self.cfg();
        let pc = cfg["probe"].clone();
        if !self.probe_corner_synced {
            // The corner chosen last time, when the settings kept it.
            self.probe_corner_synced = true;
            if let Some(c) = pc["corner"].as_str().filter(|c| CORNERS.iter().flatten().any(|(k, _)| k == c)) {
                self.probe_corner = c.to_string();
            }
        }
        let plate = pc["plate"].as_str().unwrap_or("standard").to_string();

        section(ui, "Probe type");
        let mut p = plate.clone();
        if ui_kit::segmented(ui, &mut p, &[("standard".to_string(), "Touch plate"), ("z_only".to_string(), "Z puck"), ("probe3d".to_string(), "3D probe")]) {
            self.cfg_set(json!({ "probe": { "plate": p } }));
            if p == "z_only" {
                self.probe_kind = "z".into();
            }
        }

        section(ui, "Routine");
        ui.horizontal(|ui| {
            for k in ["z", "xyz", "xy", "x", "y"] {
                let allowed = plate != "z_only" || k == "z";
                let r = ui_kit::choice_btn(ui, self.probe_kind == k, k.to_uppercase(), allowed, vec2(0.0, crate::theme::layout::current().small_h));
                let r = if allowed { r } else { ui_kit::tip(r, "A Z puck only probes Z") };
                if r.clicked() {
                    self.probe_kind = k.to_string();
                }
            }
        });
        if self.probe_kind != "z" {
            self.corner_diagram(ui);
            if plate == "probe3d" {
                ui.horizontal(|ui| {
                    let l = ui.label("Tip diameter");
                    let mut t = pc["tip_diameter"].as_f64().unwrap_or(2.0);
                    if ui.add(egui::DragValue::new(&mut t).range(0.1..=20.0).speed(0.0).max_decimals(3).suffix(" mm")).labelled_by(l.id).changed() {
                        self.cfg_set(json!({ "probe": { "tip_diameter": t } }));
                    }
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    let l = ui.label("Bit");
                    for (l, d) in BITS {
                        if ui_kit::choice(ui, (self.probe_bit - d).abs() < 1e-6, l).clicked() {
                            self.probe_bit = *d;
                        }
                    }
                    ui.add(egui::DragValue::new(&mut self.probe_bit).range(0.1..=50.0).speed(0.0).max_decimals(3).suffix(" mm")).labelled_by(l.id);
                });
            }
        }
        // Plate sizes: typed, never dragged – a stray drag would silently
        // move Z zero by the change. A value that is not the default says so.
        let defaults = serde_json::to_value(xsender_core::config::ProbeConfig::default()).unwrap_or(Value::Null);
        ui.horizontal_wrapped(|ui| {
            let num = |ui: &mut egui::Ui, label: &str, key: &str, range: std::ops::RangeInclusive<f64>| {
                let l = ui.label(RichText::new(label).text_style(egui::TextStyle::Small).color(T.dim));
                let dflt = defaults[key].as_f64().unwrap_or(0.0);
                let mut v = pc[key].as_f64().unwrap_or(dflt);
                if ui.add(egui::DragValue::new(&mut v).range(range).speed(0.0).max_decimals(3).suffix(" mm")).labelled_by(l.id).changed() {
                    self.cfg_set(json!({ "probe": { key: v } }));
                }
                if (v - dflt).abs() > 1e-9 {
                    let r = ui_kit::badge(ui, "changed", T.warn);
                    ui_kit::tip(r, format!("{label} is not the default ({dflt} mm)"));
                }
            };
            match plate.as_str() {
                "probe3d" => num(ui, "Z offset", "z_offset", -PLATE_MAX..=PLATE_MAX),
                "z_only" => num(ui, "Puck height", "z_thickness", 0.0..=PLATE_MAX),
                _ => {
                    num(ui, "Z thickness", "z_thickness", 0.0..=PLATE_MAX);
                    num(ui, "XY wall", "xy_thickness", 0.0..=PLATE_MAX);
                }
            }
        });
        egui::CollapsingHeader::new("Probe settings").id_salt("probe_settings").show(ui, |ui| {
            egui::Grid::new("probe_settings_grid").num_columns(2).spacing(vec2(space::S, space::XXS)).show(ui, |ui| {
                for (label, key, sfx, max) in [
                    ("Fast find feed", "fast_feed", " mm/min", 2000.0),
                    ("Slow find feed", "slow_feed", " mm/min", 1000.0),
                    ("Search distance", "distance", " mm", 200.0),
                    ("Back-off between touches", "retract", " mm", 20.0),
                    ("Move speed (0 = rapid)", "travel_feed", " mm/min", 10000.0),
                    ("Final Z lift", "final_retract", " mm", 100.0),
                    ("Side clearance", "xy_clearance", " mm", 100.0),
                    ("Drop beside plate", "xy_depth", " mm", 50.0),
                ] {
                    let l = ui.label(RichText::new(label).text_style(egui::TextStyle::Small));
                    let mut v = pc[key].as_f64().unwrap_or(0.0);
                    let r = ui.add(egui::DragValue::new(&mut v).range(0.0..=max).speed(0.0).max_decimals(3).suffix(sfx)).labelled_by(l.id);
                    if r.changed() {
                        self.cfg_set(json!({ "probe": { key: v } }));
                    }
                    ui.end_row();
                }
            });
        });

        // Preview: fetch the plan when the choices change, then play it once.
        let key = format!("{}|{}", self.probe_args(), pc);
        if self.probe_plan_key != key && self.be.connected() {
            self.probe_plan_key = key;
            self.be.fetch("probe_plan", "probe_plan", self.probe_args());
            self.probe_play_from = Some(ui.input(|i| i.time));
        }
        let plan = self.be.shared.lock().unwrap().slots.get("probe_plan").cloned().unwrap_or(Value::Null);
        self.probe_preview(ui, &plan);

        // Run: always through a confirm step.
        let pin_on = m.status.pins.contains('P');
        let tested = self.be.shared.lock().unwrap().slots.get("probe_test").cloned().filter(|t| t.is_object());
        let passed = tested.as_ref().is_some_and(|t| t["triggered"].as_bool().unwrap_or(false));
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("Probe input: {}", if pin_on { "on" } else { "off" })).text_style(egui::TextStyle::Small).color(if pin_on { T.warn } else { T.dim }));
            if btn(ui, "Test circuit", connected) {
                self.be.fetch("probe_test", "probe_test", json!({}));
            }
            if let Some(t) = &tested {
                if t["triggered"].as_bool().unwrap_or(false) {
                    ui_kit::done_line(ui, "Circuit closed – the plate works", egui::TextStyle::Small);
                } else if let Some(note) = t["note"].as_str().filter(|_| t["board_reports_probe"] == json!(false)) {
                    ui.label(RichText::new(note).text_style(egui::TextStyle::Small).color(T.warn));
                } else {
                    ui.label(RichText::new("Circuit open – touch the plate to the bit to test").text_style(egui::TextStyle::Small).color(T.warn));
                }
            }
        });
        if !self.probe_confirm {
            if free.explain(tone_btn(ui, "Probe…", Tone::Primary, free.allowed())).clicked() {
                self.probe_confirm = true;
                self.probe_untested_ask = false;
                // Each confirm starts with a fresh circuit test.
                self.be.shared.lock().unwrap().slots.remove("probe_test");
            }
            if !free.allowed() && connected {
                ui_kit::off_line(ui, "Probing is off", free.reason());
            }
            // Where a probe here goes at a tool change (code M2).
            if gate::tool_change_pause(m) {
                ui_kit::help(ui, TC_PROBE_HINT);
            }
        } else {
            self.probe_confirm_panel(ui, m, &free, passed);
        }
        self.probe_result_card(ui, m);
        if let Some(p) = &m.probe {
            ui.label(RichText::new(format!("Last touch: {:.3} {:.3} {:.3} ({})", p.mpos[0], p.mpos[1], p.mpos[2], if p.ok { "contact" } else { "no contact" })).text_style(egui::TextStyle::Small));
        }
    }

    /// Four corner buttons around a drawing of the stock; the plate sits on
    /// the chosen one.
    fn corner_diagram(&mut self, ui: &mut egui::Ui) {
        ui_kit::a11y::group(ui, "Plate corner", |ui| {
            ui.label(RichText::new("Plate corner").text_style(egui::TextStyle::Small).color(T.dim));
            let gap = space::S;
            let w = 2.0 * CORNER_BTN.x + gap;
            let h = 2.0 * CORNER_BTN.y + gap;
            let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            // The stock, behind the buttons.
            let stock = rect.shrink2(vec2(CORNER_BTN.x / 2.0, CORNER_BTN.y / 2.0));
            ui.painter().rect(stock, radius::SM, T.field, Stroke::new(1.0, T.control_border), egui::StrokeKind::Inside);
            for (r, row) in CORNERS.iter().enumerate() {
                for (c, (key, label)) in row.iter().enumerate() {
                    let min = rect.min + vec2(c as f32 * (CORNER_BTN.x + gap), r as f32 * (CORNER_BTN.y + gap));
                    let at = Rect::from_min_size(min, CORNER_BTN);
                    let on = self.probe_corner == *key;
                    let name = format!("Plate corner: {}", label.to_lowercase());
                    let resp = ui.put(at, |ui: &mut egui::Ui| ui_kit::choice_btn(ui, on, *label, true, CORNER_BTN));
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &name));
                    if resp.clicked() && !on {
                        self.probe_corner = key.to_string();
                        self.cfg_set(json!({ "probe": { "corner": key } }));
                    }
                }
            }
        });
    }

    /// The checklist before probing, the circuit test state and Start.
    fn probe_confirm_panel(&mut self, ui: &mut egui::Ui, m: &MachineState, free: &gate::Gate, passed: bool) {
        ui_kit::inset(ui, Tone::Primary, |ui| {
            ui.label(RichText::new("Before probing").strong());
            let corner = self.probe_corner.replace('_', " ");
            let place = if self.probe_kind == "z" { "under the bit".to_string() } else { format!("on the {corner} corner of the stock") };
            for line in [format!("Place the plate {place}."), "Attach the clip to the bit.".into(), "Jog the bit a few mm above the plate.".into()] {
                ui.label(RichText::new(format!("• {line}")).text_style(egui::TextStyle::Small));
            }
            if passed {
                ui_kit::done_line(ui, "Circuit tested", egui::TextStyle::Small);
            } else {
                ui.label(RichText::new("! Circuit not tested yet – press Test circuit and touch the plate to the bit first.").text_style(egui::TextStyle::Small).color(T.warn));
            }
            // Without a passed circuit test a missed touch drives the bit
            // into the plate for the whole search distance: starting then
            // takes a second, deliberate step.
            let start = |me: &mut App| {
                me.probe_confirm = false;
                me.probe_untested_ask = false;
                me.start_probe(m);
            };
            ui.horizontal_wrapped(|ui| {
                if passed {
                    if free.explain(tone_btn(ui, "Start probing", Tone::Primary, free.allowed())).clicked() {
                        start(self);
                    }
                } else if !self.probe_untested_ask {
                    let r = ui_kit::tip(ui_kit::btn_sm(ui, "Start without testing…", free.allowed()), "The circuit is not tested: asks once more before probing");
                    if free.explain(r).clicked() {
                        self.probe_untested_ask = true;
                    }
                } else {
                    ui.label(RichText::new("Start without a tested circuit? If the clip is off, the bit drives into the plate.").text_style(egui::TextStyle::Small).color(T.err));
                    if free.explain(tone_btn(ui, "Yes, start probing", Tone::Warn, free.allowed())).clicked() {
                        start(self);
                    }
                }
                if btn(ui, "Cancel", true) {
                    self.probe_confirm = false;
                    self.probe_untested_ask = false;
                }
            });
        });
    }

    /// Runs the probe and keeps the work position from before it, so the
    /// result card can offer Undo.
    /// At a tool change only the Z routine may run (see `probe_gate`): it
    /// goes through the helper, so the card counts it as Set Z for the new
    /// tool, and it offers no Undo – an undo would leave the step ticked
    /// (code M2, H2).
    pub(super) fn start_probe(&mut self, m: &MachineState) {
        if gate::tool_change_pause(m) {
            self.probe_before = None;
            self.tc_probe_plate(true);
            return;
        }
        self.offsets_changed_here();
        let axes = probed_axes(&self.probe_kind).to_vec();
        // The probe moves and retracts: its position is taken once it ends.
        let undo = super::control::ZeroUndo::new(m, axes, None, false);
        let offers_undo = !m.job_active();
        self.probe_before = Some(ProbeUndo { kind: self.probe_kind.clone(), offers_undo, undo: Some(undo) });
        {
            let mut sh = self.be.shared.lock().unwrap();
            sh.slots.remove("probe_result");
            sh.slots.remove(PROBE_SEQ);
        }
        self.be.call_then("probe", self.probe_args(), Some("probe_result".into()), Some(|s: &mut Shared, _: &Value| {
            // The status report count when the probe answered: the machine
            // position counts only from a report after this one.
            let seq = s.status.as_ref().and_then(|v| v["machine"]["status"]["seq"].as_u64()).unwrap_or(0);
            s.slots.insert(PROBE_SEQ.into(), json!(seq));
            s.toast_ok("Probing done; work zero set".to_string())
        }));
    }

    /// "Zero set: X … Y … Z … · Undo" after a probe that worked.
    fn probe_result_card(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let Some(kind) = self.probe_before.as_ref().map(|p| p.kind.clone()) else { return };
        if !self.be.shared.lock().unwrap().slots.contains_key("probe_result") {
            return;
        }
        let axes = probed_axes(&kind);
        let text: Vec<String> = axes.iter().map(|i| format!("{} {:.3}", ["X", "Y", "Z"][*i], m.status.wpos[*i])).collect();
        let undo = self.probe_before.as_ref().and_then(|p| p.undo.clone());
        // Undo restores the offset from before the probe; it goes once the
        // machine moves or the offset changes, and waits while zero may not
        // change.
        let g = match &undo {
            Some(_) => gate::can_set_zero(m),
            None => gate::Gate::closed("Undo is no longer possible: the machine moved or the work offset changed"),
        };
        ui_kit::inset(ui, Tone::Ok, |ui| {
            let r = ui.label(RichText::new(format!("Zero set: {}", text.join(" "))).color(T.ok));
            ui_kit::a11y::live(&r, false);
            let offers_undo = self.probe_before.as_ref().is_some_and(|p| p.offers_undo);
            ui.horizontal(|ui| {
                if offers_undo {
                    let r = outline_btn(ui, Some(crate::ui_kit::icons::Icon::Undo), "Undo", "Undo the probe zero", T.accent, vec2(UNDO_W, crate::theme::layout::current().small_h), g.allowed());
                    if g.explain(r).clicked() {
                        if let Some(z) = &undo {
                            self.undo_zero(z, m);
                        }
                        self.probe_before = None;
                    }
                }
                if ui_kit::btn_sm(ui, "Dismiss", true).clicked() {
                    self.probe_before = None;
                }
            });
        });
    }

    /// Side view (X/Z or Y/Z) of the planned moves. It plays once (a dot
    /// walks the path), then rests on numbered step dots; "Play preview" runs
    /// it again. With reduce motion it never plays.
    fn probe_preview(&mut self, ui: &mut egui::Ui, plan: &Value) {
        let path: Vec<[f64; 3]> = plan["path"].as_array().map(|a| a.iter().filter_map(|p| serde_json::from_value(p.clone()).ok()).collect()).unwrap_or_default();
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), PREVIEW_H), Sense::hover());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, radius::MD, T.field);
        let small = FontId::proportional(ty::SMALL);
        if path.len() < 2 {
            p.text(rect.center(), Align2::CENTER_CENTER, "Preview appears when connected", small, T.dim);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Probe preview: not available yet"));
            return;
        }
        // Use the axis with more motion as the horizontal one.
        let span = |i: usize| path.iter().map(|q| q[i]).fold(f64::MIN, f64::max) - path.iter().map(|q| q[i]).fold(f64::MAX, f64::min);
        let h = if span(0) >= span(1) { 0 } else { 1 };
        let (lo, hi) = (
            [path.iter().map(|q| q[h]).fold(f64::MAX, f64::min), path.iter().map(|q| q[2]).fold(f64::MAX, f64::min)],
            [path.iter().map(|q| q[h]).fold(f64::MIN, f64::max), path.iter().map(|q| q[2]).fold(f64::MIN, f64::max)],
        );
        // The path stays below the caption strip and fills the rest: each
        // axis is scaled on its own (a schematic, not to scale), and an axis
        // that does not move sits in the middle.
        let area = Rect::from_min_max(rect.min + vec2(0.0, CAPTION_H), rect.max);
        let inner = area.shrink(space::M + 2.0);
        let fit = |lo: f64, hi: f64, from: f32, len: f32| -> Box<dyn Fn(f64) -> f32> {
            if hi - lo < SPAN_EPS {
                Box::new(move |_| from + len / 2.0)
            } else {
                let s = len as f64 / (hi - lo);
                Box::new(move |v| from + ((v - lo) * s) as f32)
            }
        };
        let fx = fit(lo[0], hi[0], inner.left(), inner.width());
        let fz = fit(lo[1], hi[1], inner.top(), inner.height());
        // Z up: the highest point is at the top.
        // A Z-only routine has nothing to show sideways: its moves are laid
        // out left to right in order, so down, back off and touch again read
        // as separate steps.
        let in_order = hi[0] - lo[0] < SPAN_EPS;
        let step_w = inner.width() / (path.len() - 1).max(1) as f32;
        let pts: Vec<egui::Pos2> = path
            .iter()
            .enumerate()
            .map(|(k, q)| {
                let x = if in_order { inner.left() + step_w * k as f32 } else { fx(q[h]) };
                egui::pos2(x, inner.top() + inner.bottom() - fz(q[2]))
            })
            .collect();
        p.add(egui::Shape::line(pts.clone(), Stroke::new(1.2, T.view_cut.gamma_multiply(0.7))));
        let n = pts.len() - 1;
        let now = ui.input(|i| i.time);
        // Play once from when the plan arrived (or Play was pressed).
        let playing = self.probe_play_from.filter(|t0| !crate::theme::reduce_motion() && now - t0 < MOVE_SECS * n as f64);
        if self.probe_play_from.is_some() && playing.is_none() {
            self.probe_play_from = None;
        }
        let mut notes = None;
        let caption = match playing {
            Some(t0) => {
                let f = (now - t0) / MOVE_SECS;
                let i = (f.floor() as usize).min(n - 1);
                let dot = pts[i].lerp(pts[i + 1], (f - i as f64).clamp(0.0, 1.0) as f32);
                p.circle_filled(dot, 4.5, T.warn);
                self.probe_preview_step = i + 1;
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
                format!("Preview: move {} of {n}", i + 1)
            }
            None => {
                // Still: every move end gets a dot; a number only where it
                // has room. Ends that land on an earlier numbered dot are
                // listed under the preview instead of overprinting it.
                self.probe_preview_step = 0;
                let mut placed: Vec<(egui::Pos2, Rect, usize)> = vec![];
                let mut shared: Vec<(usize, usize)> = vec![];
                for (k, q) in pts.iter().enumerate().skip(1) {
                    p.circle_filled(*q, STEP_DOT / 2.0, T.warn);
                    if let Some((_, _, at)) = placed.iter().find(|(d, ..)| d.distance(*q) < STEP_MIN_GAP) {
                        shared.push((k, *at));
                        continue;
                    }
                    let galley = p.layout_no_wrap(k.to_string(), small.clone(), T.dim);
                    let label = step_label_rect(*q, galley.size(), area);
                    if placed.iter().any(|(_, r, _)| r.intersects(label)) {
                        shared.push((k, nearest(&placed, *q)));
                        continue;
                    }
                    p.galley(label.min, galley, T.dim);
                    placed.push((*q, label, k));
                }
                notes = shared_steps_note(&shared);
                format!("{n} moves")
            }
        };
        p.text(rect.left_top() + vec2(space::S, space::XS), Align2::LEFT_TOP, &caption, small.clone(), T.dim);
        let view = if in_order {
            "Z moves, in order"
        } else if h == 0 {
            "side view (X, Z)"
        } else {
            "side view (Y, Z)"
        };
        p.text(rect.right_top() + vec2(-space::S, space::XS), Align2::RIGHT_TOP, view, small, T.dim);
        let summary = format!("Probe preview: {n} moves, {view}");
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &summary));
        if let Some(t) = notes {
            ui_kit::help(ui, &t);
        }
        if playing.is_none() && ui_kit::btn_sm(ui, "Play preview", !crate::theme::reduce_motion()).clicked() {
            self.probe_play_from = Some(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_lists_read_as_words() {
        assert_eq!(step_list(&[3]), "3");
        assert_eq!(step_list(&[3, 5]), "3 and 5");
        assert_eq!(step_list(&[3, 4]), "3 and 4");
        assert_eq!(step_list(&[2, 3, 4]), "2–4");
        assert_eq!(step_list(&[2, 3, 4, 7, 9]), "2–4, 7 and 9");
    }

    #[test]
    fn shared_steps_are_grouped_by_the_dot_they_sit_on() {
        assert_eq!(shared_steps_note(&[]), None);
        assert_eq!(shared_steps_note(&[(3, 1), (4, 1), (5, 1), (7, 6)]).as_deref(), Some("Not numbered (same spot): steps 3–5 at 1; step 7 at 6."));
    }
}
