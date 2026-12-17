//! Control tab: the jog panel (presets, step ladders, feed, the jog pad) and
//! the feed, spindle and rapid overrides.

use super::control::{outline_btn, right_aligned, HoldSource};
use super::gate;
use super::App;
use crate::theme::{self, layout as metrics, radius, section, space, ty, Density, T};
use crate::ui_kit::{self, icons::{self, Dir, Icon}};
use egui::{pos2, vec2, Color32, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use serde_json::json;
use xsender_core::state::{ConnState, MachineState};

/// Step ladder in mm.
const STEPS_MM: [f64; 7] = [0.01, 0.1, 0.5, 1.0, 5.0, 10.0, 50.0];
/// Steps this long (mm) or longer are long moves: set apart and in the
/// semibold face.
const BIG_STEP_MM: f64 = 10.0;
/// Width of the label column in the jog and override rows.
const ROW_LABEL_W: f32 = 52.0;
/// Width of the label column of the step ladders ("XY", "Z"): short labels,
/// so the steps keep the room.
const LADDER_LABEL_W: f32 = 24.0;
/// Arrow size on the diagonal jog keys.
const ARROW: f32 = 18.0;
/// Width of the override value column ("100 %").
const OVR_VALUE_W: f32 = 52.0;
/// Height of the axis bar under a jog key's label.
const AXIS_BAR_H: f32 = 2.0;
/// The centre key's words, its icon size, and the least room around them.
const STOP_JOG: &str = "Stop jog";
const STOP_ICON: f32 = 14.0;
const STOP_KEY_PAD: f32 = 4.0;
/// Values closer than this count as the same step.
const SAME: f64 = 1e-9;

/// What a jog key shows.
#[derive(Clone, Copy)]
enum Face {
    Text(&'static str),
    Arrow(Dir),
}

/// One key of the jog pad.
struct Key {
    dirs: [f64; 4],
    face: Face,
}

/// The pad, row by row; `None` is the centre Stop jog key.
const PAD: [[Option<Key>; 3]; 3] = [
    [Some(Key { dirs: [-1.0, 1.0, 0.0, 0.0], face: Face::Arrow(Dir::NW) }), Some(Key { dirs: [0.0, 1.0, 0.0, 0.0], face: Face::Text("Y+") }), Some(Key { dirs: [1.0, 1.0, 0.0, 0.0], face: Face::Arrow(Dir::NE) })],
    [Some(Key { dirs: [-1.0, 0.0, 0.0, 0.0], face: Face::Text("X−") }), None, Some(Key { dirs: [1.0, 0.0, 0.0, 0.0], face: Face::Text("X+") })],
    [Some(Key { dirs: [-1.0, -1.0, 0.0, 0.0], face: Face::Arrow(Dir::SW) }), Some(Key { dirs: [0.0, -1.0, 0.0, 0.0], face: Face::Text("Y−") }), Some(Key { dirs: [1.0, -1.0, 0.0, 0.0], face: Face::Arrow(Dir::SE) })],
];
const Z_KEYS: [Key; 2] = [Key { dirs: [0.0, 0.0, 1.0, 0.0], face: Face::Text("Z+") }, Key { dirs: [0.0, 0.0, -1.0, 0.0], face: Face::Text("Z−") }];
const A_KEYS: [Key; 2] = [Key { dirs: [0.0, 0.0, 0.0, 1.0], face: Face::Text("A+") }, Key { dirs: [0.0, 0.0, 0.0, -1.0], face: Face::Text("A−") }];

/// "Jog X minus, Y plus", with the rotary called `a_name` ("A", or
/// "A (Y port)").
fn jog_name_as(dirs: [f64; 4], a_name: &str) -> String {
    let parts: Vec<String> = ["X", "Y", "Z", a_name]
        .iter()
        .zip(dirs)
        .filter(|(_, d)| *d != 0.0)
        .map(|(ax, d)| format!("{ax} {}", if d > 0.0 { "plus" } else { "minus" }))
        .collect();
    format!("Jog {}", parts.join(", "))
}

/// "5" for 5.0, "0.01" for 0.01: the shortest text for a ladder value.
fn short(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The fixed width of the step button for `v`: its label with room for the
/// corner check badge, and never under the density's step width.
fn step_chip_w(ui: &Ui, v: f64) -> f32 {
    ui_kit::step_min_w(ui, &short(v), &egui::TextStyle::Button).max(metrics::current().step_w).ceil()
}

/// The short steps, then the long ones (`BIG_STEP_MM` and up).
fn split_ladder(ladder: &[f64]) -> (Vec<f64>, Vec<f64>) {
    ladder.iter().partition(|v| **v < BIG_STEP_MM)
}

/// The width of one step ladder on one row: its label, the short steps,
/// the wider gap and the long steps.
fn ladder_w(ui: &Ui, ladder: &[f64]) -> f32 {
    let gap = metrics::current().step_gap;
    let (short_steps, long_steps) = split_ladder(ladder);
    // `step_ladder` draws its steps with `space::XS` side padding: measure
    // them so from any `ui`.
    let extra_pad = 2.0 * (ui.spacing().button_padding.x - space::XS);
    let chip = |v: f64| (ui_kit::step_min_w(ui, &short(v), &egui::TextStyle::Button) - extra_pad).max(metrics::current().step_w).ceil();
    let chips = |steps: &[f64]| steps.iter().map(|v| chip(*v)).sum::<f32>() + steps.len().saturating_sub(1) as f32 * gap;
    LADDER_LABEL_W + gap + chips(&short_steps) + space::M + chips(&long_steps)
}

/// A pad key for a rotary on the Y port: the Y part turns A instead (the
/// daemon sends A as Y), with "A+"/"A−" on the straight keys.
fn y_port_key(k: &Key) -> Key {
    if k.dirs[1] == 0.0 {
        return Key { dirs: k.dirs, face: k.face };
    }
    let face = match k.face {
        Face::Text(_) => Face::Text(if k.dirs[1] > 0.0 { "A+" } else { "A−" }),
        f => f,
    };
    Key { dirs: [k.dirs[0], 0.0, k.dirs[2], k.dirs[1]], face }
}

/// A row's name in the fixed label column, as tall as the row's controls
/// (`h`) and centred on them, so it sits level with the chips or fields.
fn row_label(ui: &mut Ui, text: &str, h: f32) {
    row_label_w(ui, text, h, ROW_LABEL_W);
}

/// `row_label` with its own column width.
fn row_label_w(ui: &mut Ui, text: &str, h: f32, w: f32) {
    ui.allocate_ui_with_layout(vec2(w, h), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_size(vec2(w, h));
        ui.label(RichText::new(text).text_style(egui::TextStyle::Small).color(T.dim));
    });
}

/// The colours of the 2 px bar under a key: one per axis it moves, A in
/// its own colour (plan E8c).
fn bar_colors(dirs: [f64; 4]) -> Vec<Color32> {
    (0..4).filter(|i| dirs[*i] != 0.0).map(theme::axis_color).collect()
}

impl App {
    pub(super) fn jog_panel(&mut self, ui: &mut Ui, m: &MachineState) {
        let cfg = self.cfg();
        let y_port = super::rotary::y_port_active(&cfg, m);
        let has_a = Self::has_a(m) || y_port;
        ui.horizontal(|ui| {
            section(ui, "Jog");
            right_aligned(ui, "jog_header", |ui| {
                // A preset whose values were changed by hand reads "Custom".
                let p = &cfg["jog"][&self.preset];
                let same = |k: &str, v: f64| p[k].as_f64().is_none_or(|c| (c - v).abs() < SAME);
                let custom = !(same("xy", self.step) && same("z", self.z_step) && same("feed", self.jog_feed));
                if custom {
                    let r = ui_kit::badge(ui, "Custom", T.dim);
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, "Jog preset changed by hand"));
                }
                let mut chosen = if custom { String::new() } else { self.preset.clone() };
                let opts = [("rapid".to_string(), "Rapid"), ("normal".to_string(), "Normal"), ("precise".to_string(), "Precise")];
                if ui_kit::segmented(ui, &mut chosen, &opts) {
                    self.select_preset(&chosen);
                }
            });
        });
        // Shop floor drops the finest step, so a ladder of glove-sized
        // steps stays on one row (VD-13); Custom still takes any value.
        let ladder = if theme::density() == Density::ShopFloor { &STEPS_MM[1..] } else { &STEPS_MM[..] };
        // Where the row has room for both ladders (the stacked layout), Z
        // sits beside XY, so the jog pad starts higher (plan B2b).
        if 2.0 * ladder_w(ui, ladder) + space::L <= ui.available_width() {
            ui.horizontal(|ui| {
                ui.vertical(|ui| self.step_ladder(ui, "XY", false, ladder));
                ui.add_space(space::L);
                ui.vertical(|ui| self.step_ladder(ui, "Z", true, ladder));
            });
        } else {
            for (label, is_z) in [("XY", false), ("Z", true)] {
                self.step_ladder(ui, label, is_z, ladder);
            }
        }
        // Why jogging is off is said under the pad (`off_reasons`), so the
        // pad does not move when a jog or a job starts (plan A4).
        self.jog_pad(ui, m, gate::can_jog(m).allowed(), has_a && !y_port, y_port);
    }

    /// The custom steps and the jog feed. Any other value: typed, never
    /// dragged (a drag on a step is a surprise move later). Under the pad,
    /// so the pad stays high.
    pub(super) fn jog_fields(&mut self, ui: &mut Ui, m: &MachineState) {
        let has_a = Self::has_a(m) || super::rotary::y_port_active(&self.cfg(), m);
        ui.horizontal_wrapped(|ui| {
            row_label(ui, "Custom", ui.spacing().interact_size.y);
            for (name, is_z) in [("XY step", false), ("Z step", true)] {
                let v = if is_z { &mut self.z_step } else { &mut self.step };
                let mut d = *v;
                let r = ui.add(egui::DragValue::new(&mut d).range(0.001..=1000.0).speed(0.0).max_decimals(3).suffix(" mm"));
                r.widget_info(|| egui::WidgetInfo::slider(true, d, format!("Custom {name}")));
                if r.changed() {
                    *v = d;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            row_label(ui, "Feed", ui.spacing().interact_size.y);
            let mut f = self.jog_feed.round();
            let r = ui.add(egui::DragValue::new(&mut f).range(0.4..=10000.0).speed(0.0).max_decimals(0).suffix(" mm/min"));
            r.widget_info(|| egui::WidgetInfo::slider(true, f, "Jog feed"));
            if r.changed() {
                self.jog_feed = f.round();
            }
            if has_a {
                ui.label(RichText::new("A").text_style(egui::TextStyle::Small).color(T.dim));
                let r = ui.add(egui::DragValue::new(&mut self.step_a).range(0.01..=360.0).speed(0.0).max_decimals(2).suffix("°"));
                let a = self.step_a;
                r.widget_info(|| egui::WidgetInfo::slider(true, a, "A step"));
            }
        });
    }

    /// One step ladder: the short steps, then – after a wider gap – the long
    /// ones in the semibold face. Each step has a fixed width (`step_chip_w`):
    /// at least the density's step width (32 / 44) and room for its label
    /// with the check mark, so nothing moves when the selection changes, and
    /// the XY and Z ladders (the same values) line up by column. One width
    /// for all, sized for "0.01", left no room for the short row in the
    /// fixed-width card. The density's step gap between steps (Shop floor:
    /// wide, so a gloved finger cannot pick 50 for 5). The long steps move
    /// to a second row, under the short ones, when the row has no room for
    /// them; a row that still does not fit wraps at the ladder's indent.
    fn step_ladder(&mut self, ui: &mut Ui, label: &str, is_z: bool, ladder: &[f64]) {
        let h = metrics::current().small_h;
        let gap = metrics::current().step_gap;
        let (short_steps, long_steps) = split_ladder(ladder);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.spacing_mut().button_padding.x = space::XS;
            let indent = LADDER_LABEL_W + gap;
            let one_row = ladder_w(ui, ladder) <= ui.available_width();
            ui.horizontal(|ui| {
                row_label_w(ui, label, h, LADDER_LABEL_W);
                ui.horizontal_wrapped(|ui| {
                    self.step_buttons(ui, label, is_z, &short_steps);
                    if one_row {
                        ui.add_space(space::M - gap);
                        self.step_buttons(ui, label, is_z, &long_steps);
                    }
                });
            });
            if !one_row {
                ui.horizontal(|ui| {
                    ui.add_space(indent);
                    ui.horizontal_wrapped(|ui| self.step_buttons(ui, label, is_z, &long_steps));
                });
            }
        });
    }

    /// The step buttons, in the text colour: a step at rest is a choice,
    /// not a disabled control (plan E4b). A long step is marked by weight,
    /// not amber: amber is kept for what needs action (plan E3a).
    fn step_buttons(&mut self, ui: &mut Ui, label: &str, is_z: bool, steps: &[f64]) {
        let cur = if is_z { self.z_step } else { self.step };
        for &mm in steps {
            let on = (cur - mm).abs() < SAME * mm.max(1.0);
            let long = mm >= BIG_STEP_MM;
            let size = vec2(step_chip_w(ui, mm), metrics::current().small_h);
            let r = ui
                .scope(|ui| {
                    if long {
                        // The button text's size, in the semibold face.
                        let size = egui::TextStyle::Button.resolve(ui.style()).size;
                        ui.style_mut().override_font_id = Some(egui::FontId::new(size, ty::semibold()));
                    }
                    ui_kit::step_choice(ui, on, &short(mm), T.text, size)
                })
                .inner;
            let name = format!("{label} step {} mm", short(mm));
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &name));
            let tip = if long { format!("{name} – a long move; check the path is clear") } else { name.clone() };
            if ui_kit::tip(r, tip).clicked() {
                if is_z { self.z_step = mm } else { self.step = mm }
            }
        }
    }

    /// Nine keys for X and Y (Stop jog in the middle), then Z and A columns.
    /// With a Y-port rotary on, the pad's Y keys turn A and there is no
    /// separate A column. Where the card has no room for an A column
    /// (Shop floor's gloved keys), A+ and A− go under Z+ and Z− (plan B2c).
    fn jog_pad(&mut self, ui: &mut Ui, m: &MachineState, can_jog: bool, has_a: bool, y_port: bool) {
        let size = metrics::current().jog_key;
        // At least `space::M` around Stop jog (in the middle of the X/Y
        // keys): missing it by a few pixels must not start another jog
        // (UX-M8). The Z and A columns keep the tight gap.
        let pad_gap = space::M;
        let gap = space::XS;
        // X/Y grid, `space::M`, Z, the item gap, A.
        let a_column = has_a && 5.0 * size.x + 3.0 * pad_gap + ui.spacing().item_spacing.x <= ui.available_width();
        // Stop jog works while a jog runs, from here or from anywhere else.
        let jogging = m.connection.state == ConnState::Connected && (m.status.state == "Jog" || self.jog_hold.is_some());
        let pad = ui.horizontal(|ui| {
            egui::Grid::new("jogpad").spacing(vec2(pad_gap, pad_gap)).show(ui, |ui| {
                for row in &PAD {
                    for key in row {
                        match key {
                            Some(k) if y_port => self.jog_key(ui, &y_port_key(k), size, can_jog, super::control::Y_PORT_A),
                            Some(k) => self.jog_key(ui, k, size, can_jog, "A"),
                            None => self.stop_jog_key(ui, size, jogging),
                        }
                    }
                    ui.end_row();
                }
            });
            // `space::M` before the Z column, item spacing included.
            ui.add_space(space::M - ui.spacing().item_spacing.x);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = gap;
                for k in &Z_KEYS {
                    self.jog_key(ui, k, size, can_jog, "A");
                }
                if has_a && !a_column {
                    ui.add_space(pad_gap - gap);
                    for k in &A_KEYS {
                        self.jog_key(ui, k, size, can_jog, "A");
                    }
                }
            });
            if a_column {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = gap;
                    for k in &A_KEYS {
                        self.jog_key(ui, k, size, can_jog, "A");
                    }
                });
            }
        });
        // Asked for by the alarm banner's "Unlock and jog away" (plan B2):
        // the next step is a jog, so the pad scrolls into view once.
        if std::mem::take(&mut self.reveal_jog_pad) {
            ui.scroll_to_rect(pad.response.rect, None);
        }
    }

    /// One jog key: tap = step, press and hold = continuous while the pointer
    /// stays on it (painted warn while it jogs).
    fn jog_key(&mut self, ui: &mut Ui, k: &Key, size: Vec2, enabled: bool, a_name: &str) {
        let sense = if enabled { Sense::click() } else { Sense::hover() };
        let (rect, r) = ui.allocate_exact_size(size, sense);
        let live = self.jog_hold.as_ref().is_some_and(|h| h.continuous && h.dirs == k.dirs && matches!(h.source, HoldSource::Pointer(_)));
        if ui.is_rect_visible(rect) {
            let (fill, fg) = match (enabled, live, r.is_pointer_button_down_on(), r.hovered()) {
                (false, ..) => (Color32::TRANSPARENT, ui_kit::disabled_look().1),
                (true, true, ..) => (T.warn_fill, T.on_warn),
                (true, false, true, _) => (T.pressed, T.text),
                (true, false, false, true) => (T.hover, T.text),
                _ => (T.header, T.text),
            };
            let p = ui.painter();
            if enabled {
                p.rect(rect, radius::SM, fill, Stroke::new(metrics::current().control_stroke, T.control_border), StrokeKind::Inside);
            } else {
                ui_kit::disabled_edge(p, rect);
            }
            match k.face {
                Face::Text(t) => {
                    let font = ty::button_lg().resolve(ui.style());
                    p.text(rect.center(), egui::Align2::CENTER_CENTER, t, font, fg);
                }
                Face::Arrow(d) => icons::paint(p, Rect::from_center_size(rect.center(), vec2(ARROW, ARROW)), Icon::Arrow(d), fg),
            }
            // The axis colour as a 2 px bar along the bottom, split for a diagonal.
            if enabled {
                let colors = bar_colors(k.dirs);
                let inner = rect.shrink2(vec2(space::S, space::XS));
                let w = inner.width() / colors.len().max(1) as f32;
                for (n, c) in colors.iter().enumerate() {
                    let x = inner.min.x + w * n as f32;
                    p.rect_filled(Rect::from_min_max(pos2(x, inner.max.y - AXIS_BAR_H), pos2(x + w, inner.max.y)), 1, *c);
                }
            }
        }
        let name = jog_name_as(k.dirs, a_name);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &name));
        let tip = self.jog_tip(k.dirs);
        let r = ui_kit::tip(r, tip);
        // A pointer press is a hold: `jog_tick` (earlier this frame) sends
        // its step on release, so that click must not step again. A click
        // without a press phase of its own – keyboard, screen reader, or a
        // press and release within one frame – steps here.
        if r.is_pointer_button_down_on() {
            self.start_hold(k.dirs, HoldSource::Pointer(rect));
        } else if r.clicked() && self.jog_hold.is_none() && !self.jog_released {
            self.jog_step(k.dirs);
        }
    }

    /// "X+ 5.0 mm at 3000 mm/min".
    fn jog_tip(&self, dirs: [f64; 4]) -> String {
        let what = Self::dir_text(dirs);
        if dirs[3] != 0.0 {
            return format!("{what} {:.1}° at {:.0} mm/min", self.step_a, self.jog_feed);
        }
        let step = if dirs[2] != 0.0 { self.z_step } else { self.step };
        format!("{what} {} mm at {:.0} mm/min", short(step), self.jog_feed)
    }

    /// The centre key: Stop jog, a red outline, live only while jogging.
    /// The words go under the icon when they fit with room to spare;
    /// otherwise the key shows them on two lines without the icon, so the
    /// label never touches the icon or the key's edges.
    fn stop_jog_key(&mut self, ui: &mut Ui, size: Vec2, jogging: bool) {
        let r = outline_btn(ui, None, "", "Stop jog", T.err, size, jogging);
        if ui.is_rect_visible(r.rect) {
            let c = if jogging { T.err } else { T.dim };
            let font = egui::TextStyle::Small.resolve(ui.style());
            let p = ui.painter();
            let inner = r.rect.shrink(STOP_KEY_PAD);
            let one = p.layout_no_wrap(STOP_JOG.to_string(), font.clone(), c);
            let gap = space::XXS;
            if one.size().x <= inner.width() && STOP_ICON + gap + one.size().y <= inner.height() {
                let top = r.rect.center().y - (STOP_ICON + gap + one.size().y) / 2.0;
                icons::paint(p, Rect::from_center_size(pos2(r.rect.center().x, top + STOP_ICON / 2.0), vec2(STOP_ICON, STOP_ICON)), Icon::Stop, c);
                p.galley(pos2(r.rect.center().x - one.size().x / 2.0, top + STOP_ICON + gap), one, c);
            } else {
                // One word per line, each centred.
                let lines: Vec<_> = STOP_JOG.split(' ').map(|w| p.layout_no_wrap(w.to_string(), font.clone(), c)).collect();
                let mut y = r.rect.center().y - lines.iter().map(|g| g.size().y).sum::<f32>() / 2.0;
                for g in lines {
                    let (w, h) = (g.size().x, g.size().y);
                    p.galley(pos2(r.rect.center().x - w / 2.0, y), g, c);
                    y += h;
                }
            }
        }
        let r = ui_kit::tip(r, if jogging { "Stop the jog now" } else { "Nothing is jogging" });
        if r.clicked() {
            self.jog_hold = None;
            self.be.call("jog_stop", json!({}));
        }
    }

    /// Feed and spindle overrides as [label | value | slider] with −10,
    /// 100 % and +10 below (±1 behind "Fine" at the desk), then rapid.
    pub(super) fn overrides_panel(&mut self, ui: &mut Ui, m: &MachineState) {
        let connected = m.connection.state == ConnState::Connected;
        let desk = theme::density() == Density::Comfortable;
        ui.horizontal(|ui| {
            section(ui, "Overrides");
            if desk {
                right_aligned(ui, "ovr_header", |ui| {
                    let r = ui_kit::choice(ui, self.ovr_fine, "Fine");
                    if ui_kit::tip(r, "Show ±1 % steps").clicked() {
                        self.ovr_fine = !self.ovr_fine;
                    }
                });
            }
        });
        let fine = desk && self.ovr_fine;
        let step = metrics::current().override_step;
        for (label, target, value) in [("Feed", "feed", m.status.overrides.feed), ("Spindle", "spindle", m.status.overrides.spindle)] {
            let dragging = self.ovr_drag.get(target).copied();
            let shown = dragging.unwrap_or(value as f64).round();
            ui.horizontal(|ui| {
                ui.add_sized(vec2(ROW_LABEL_W, 0.0), egui::Label::new(RichText::new(label).text_style(egui::TextStyle::Small).color(T.dim)));
                let color = if dragging.is_some() { T.accent } else if shown != 100.0 { T.warn } else { T.text };
                ui.add_sized(vec2(OVR_VALUE_W, 0.0), egui::Label::new(RichText::new(format!("{shown:.0} %")).monospace().color(color)));
                // Drag to the percent you want; sent on release.
                let mut v = dragging.unwrap_or(value as f64);
                ui.spacing_mut().slider_width = (ui.available_width() - space::S).max(60.0);
                let r = ui.add_enabled(connected, egui::Slider::new(&mut v, 10.0..=200.0).show_value(false).step_by(1.0));
                r.widget_info(|| egui::WidgetInfo::slider(connected, v, format!("{label} override")));
                if r.dragged() || r.changed() {
                    self.ovr_drag.insert(target, v);
                }
                if r.drag_stopped() || (r.changed() && !r.dragged()) {
                    self.ovr_drag.remove(target);
                    self.be.call("override", json!({ "target": target, "value": v.round() as u32 }));
                }
            });
            ui.horizontal(|ui| {
                ui.add_space(ROW_LABEL_W + ui.spacing().item_spacing.x);
                let b = |ui: &mut Ui, text: &str, name: String, action: &str, w: f32| {
                    let r = ui_kit::btn_sized(ui, text, connected, vec2(w, step.y));
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, connected, &name));
                    if r.clicked() {
                        self.be.call("override", json!({ "target": target, "action": action }));
                    }
                    r
                };
                b(ui, "−10", format!("{label} −10 %"), "minus10", step.x);
                if fine {
                    b(ui, "−1", format!("{label} −1 %"), "minus1", step.x);
                }
                ui.add_space(space::M - ui.spacing().item_spacing.x);
                let r = b(ui, "100 %", format!("{label} back to 100 %"), "reset", step.x + space::L);
                let _ = ui_kit::tip(r, "Back to 100 %");
                ui.add_space(space::M - ui.spacing().item_spacing.x);
                if fine {
                    b(ui, "+1", format!("{label} +1 %"), "plus1", step.x);
                }
                b(ui, "+10", format!("{label} +10 %"), "plus10", step.x);
            });
        }
        ui.horizontal(|ui| {
            ui.add_sized(vec2(ROW_LABEL_W, 0.0), egui::Label::new(RichText::new("Rapid").text_style(egui::TextStyle::Small).color(T.dim)));
            let rapid = m.status.overrides.rapid;
            let color = if rapid != 100 { T.warn } else { T.text };
            ui.add_sized(vec2(OVR_VALUE_W, 0.0), egui::Label::new(RichText::new(format!("{rapid} %")).monospace().color(color)));
            let mut v = rapid;
            ui.add_enabled_ui(connected, |ui| {
                if ui_kit::segmented(ui, &mut v, &[(25, "25"), (50, "50"), (100, "100")]) {
                    self.be.call("override", json!({ "target": "rapid", "action": v.to_string() }));
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_short_values() {
        assert_eq!(jog_name_as([-1.0, 1.0, 0.0, 0.0], "A"), "Jog X minus, Y plus");
        assert_eq!(jog_name_as([0.0, 0.0, 1.0, 0.0], "A"), "Jog Z plus");
        let k = y_port_key(&Key { dirs: [1.0, 1.0, 0.0, 0.0], face: Face::Arrow(Dir::NE) });
        assert_eq!(jog_name_as(k.dirs, "A (Y port)"), "Jog X plus, A (Y port) plus");
        assert_eq!(short(0.01), "0.01");
        assert_eq!(short(10.0), "10");
        assert_eq!(short(0.5), "0.5");
    }
}
