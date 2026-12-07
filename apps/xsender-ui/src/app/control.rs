//! Control tab: position read-out (DRO), zeroing, go-to, homing, jogging,
//! overrides, spindle and coolant. Also the hold-to-jog timer shared with the
//! keyboard.

use super::{btn, App};
use crate::theme::{section, T};
use egui::{vec2, Align, Layout, RichText};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use xsender_core::state::{ConnState, MachineState};

pub(super) enum HoldSource {
    Pointer,
    Key(egui::Key),
}

pub(super) struct JogHold {
    pub dirs: [f64; 4],
    pub since: Instant,
    pub continuous: bool,
    pub last_keepalive: Instant,
    pub source: HoldSource,
}

pub(super) const AXES: [&str; 4] = ["X", "Y", "Z", "A"];

impl App {
    /// xsender settings as the daemon last reported them.
    pub(super) fn cfg(&self) -> Value {
        self.be.shared.lock().unwrap().slots.get("config").cloned().unwrap_or(Value::Null)
    }

    /// Merges `patch` into xsender settings; the answer refreshes the cached copy.
    pub(super) fn cfg_set(&self, patch: Value) {
        self.be.fetch("config", "config_set", json!({ "patch": patch }));
    }

    pub(super) fn inch(&self) -> bool {
        self.cfg()["units"].as_str() == Some("inch")
    }

    /// mm per display unit.
    pub(super) fn unit(&self) -> f64 {
        if self.inch() { 25.4 } else { 1.0 }
    }

    pub(super) fn has_a(m: &MachineState) -> bool {
        m.status.a.is_some() || m.connection.axes.as_deref().is_some_and(|a| a.contains('A'))
    }

    pub(super) fn select_preset(&mut self, name: &str) {
        let c = self.cfg();
        let p = &c["jog"][name];
        if p.is_object() {
            self.step = p["xy"].as_f64().unwrap_or(self.step);
            self.z_step = p["z"].as_f64().unwrap_or(self.z_step);
            self.step_a = p["a"].as_f64().unwrap_or(self.step_a);
            self.jog_feed = p["feed"].as_f64().unwrap_or(self.jog_feed);
        }
        self.preset = name.to_string();
        self.cfg_set(json!({ "jog": { "active": name } }));
    }

    /// One step in the given directions, using the current step sizes.
    pub(super) fn jog_step(&self, d: [f64; 4]) {
        let mut a = json!({ "feed": self.jog_feed, "wait": false });
        for (i, k) in ["x", "y", "z"].iter().enumerate() {
            if d[i] != 0.0 {
                a[*k] = json!(d[i] * if i == 2 { self.z_step } else { self.step });
            }
        }
        if d[3] != 0.0 {
            a["a"] = json!(d[3] * self.step_a);
        }
        self.be.call("jog", a);
    }

    pub(super) fn start_hold(&mut self, dirs: [f64; 4], source: HoldSource) {
        if self.jog_hold.is_none() {
            self.jog_hold = Some(JogHold { dirs, since: Instant::now(), continuous: false, last_keepalive: Instant::now(), source });
        }
    }

    /// Runs every frame: short press = one step, long press = continuous jog
    /// kept alive until release.
    pub(super) fn jog_tick(&mut self, ctx: &egui::Context) {
        let delay = Duration::from_millis(self.cfg()["jog_hold_ms"].as_u64().unwrap_or(250));
        let feed = self.jog_feed;
        let be = self.be.clone();
        let Some(h) = self.jog_hold.as_mut() else { return };
        let down = ctx.input(|i| match h.source {
            HoldSource::Pointer => i.pointer.primary_down(),
            HoldSource::Key(k) => i.key_down(k),
        });
        if down {
            if !h.continuous && h.since.elapsed() >= delay {
                h.continuous = true;
                h.last_keepalive = Instant::now();
                let mut a = json!({ "feed": feed });
                for (i, k) in ["x", "y", "z", "a"].iter().enumerate() {
                    if h.dirs[i] != 0.0 {
                        a[*k] = json!(h.dirs[i]);
                    }
                }
                be.call("jog_continuous", a);
            } else if h.continuous && h.last_keepalive.elapsed() >= Duration::from_millis(200) {
                h.last_keepalive = Instant::now();
                be.call("jog_keepalive", json!({}));
            }
            ctx.request_repaint_after(Duration::from_millis(50));
        } else {
            let h = self.jog_hold.take().unwrap();
            if h.continuous {
                self.be.call("jog_stop", json!({}));
            } else {
                self.jog_step(h.dirs);
            }
        }
    }

    /// A jog button: tap = step, press and hold = continuous.
    fn jog_button(&mut self, ui: &mut egui::Ui, label: RichText, dirs: [f64; 4], size: egui::Vec2, enabled: bool) {
        let r = ui.add_enabled(enabled, egui::Button::new(label).min_size(size));
        if r.is_pointer_button_down_on() {
            self.start_hold(dirs, HoldSource::Pointer);
        } else if r.clicked() && self.jog_hold.is_none() {
            // Keyboard or screen-reader activation has no press phase.
            self.jog_step(dirs);
        }
    }

    pub(super) fn zero_request(&mut self, axes: Option<&str>) {
        if self.cfg()["confirm_zero"].as_bool().unwrap_or(false) {
            self.confirm_zero = Some(axes.unwrap_or("").to_string());
        } else {
            self.be.call("zero", axes.map(|a| json!({ "axes": a })).unwrap_or(json!({})));
        }
    }

    pub(super) fn tab_control(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let connected = m.connection.state == ConnState::Connected;
        let idle = connected && m.status.state == "Idle";
        let unit = self.unit();
        let inch = self.inch();
        let cfg = self.cfg();
        let dec = cfg["dro_decimals"].as_u64().unwrap_or(3).clamp(1, 4) as usize;
        let has_a = Self::has_a(m);

        // DRO header: work offset, units, home mode.
        let wcs = xsender_core::service::active_wcs(m).unwrap_or_else(|| "G54".into());
        ui.horizontal(|ui| {
            section(ui, "Position");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                egui::ComboBox::from_label("Work offset").selected_text(&wcs).width(70.0).show_ui(ui, |ui| {
                    for (i, n) in ["G54", "G55", "G56", "G57", "G58", "G59"].iter().enumerate() {
                        if ui.selectable_label(wcs == *n, *n).clicked() {
                            self.be.call("wcs_select", json!({ "wcs": i + 1 }));
                        }
                    }
                });
                if ui.selectable_label(self.home_mode, "Home axes").on_hover_text("Show a Home button on each axis").clicked() {
                    self.home_mode = !self.home_mode;
                }
                let u = if inch { "in" } else { "mm" };
                if ui.button(RichText::new(u).small()).on_hover_text("Switch units (mm / inch)").clicked() {
                    self.cfg_set(json!({ "units": if inch { "mm" } else { "inch" } }));
                }
            });
        });
        egui::Frame::new().fill(T.field).corner_radius(6).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
            let n = if has_a { 4 } else { 3 };
            for i in 0..n {
                let ax = AXES[i];
                let (w, mp, scale) = if i == 3 {
                    let a = m.status.a.unwrap_or(0.0);
                    (a, a, 1.0)
                } else {
                    (m.status.wpos[i], m.status.mpos[i], unit)
                };
                ui.horizontal(|ui| {
                    ui.label(RichText::new(ax).size(16.0).strong().color(T.axis[i.min(2)]));
                    let editing = self.dro_edit.as_ref().is_some_and(|(k, _)| *k == i);
                    if editing {
                        let (_, text) = self.dro_edit.as_mut().unwrap();
                        let r = ui.add(egui::TextEdit::singleline(text).desired_width(110.0).font(egui::TextStyle::Monospace).id_salt(("dro_edit", i)));
                        r.request_focus();
                        if ui.input(|inp| inp.key_pressed(egui::Key::Enter)) {
                            let text = text.clone();
                            if let Ok(v) = text.trim().parse::<f64>() {
                                let mut a = json!({});
                                a[ax.to_lowercase()] = json!(v * scale);
                                self.be.call("set_position", a);
                            }
                            self.dro_edit = None;
                        } else if ui.input(|inp| inp.key_pressed(egui::Key::Escape)) {
                            self.dro_edit = None;
                        }
                    } else {
                        let r = ui.add_sized(
                            vec2(118.0, 26.0),
                            egui::Label::new(RichText::new(format!("{:>9.*}", dec, w / scale)).monospace().size(21.0)).sense(egui::Sense::click()),
                        );
                        if r.on_hover_text(format!("Click to type a new {ax} position")).clicked() && connected {
                            self.dro_edit = Some((i, format!("{:.*}", dec, w / scale)));
                        }
                    }
                    ui.label(RichText::new(format!("{:.*}", dec, mp / scale)).monospace().size(10.5).color(T.dim));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.home_mode && i < 3 {
                            if ui.add_enabled(connected, egui::Button::new(format!("Home {ax}")).small()).clicked() {
                                self.be.call("home", json!({ "axes": ax }));
                            }
                        } else {
                            if ui.add_enabled(idle, egui::Button::new("→0").small()).on_hover_text(format!("Go to work {ax}0")).clicked() {
                                self.be.call("goto_zero", json!({ "axes": ax }));
                            }
                            if ui.add_enabled(connected, egui::Button::new(format!("Zero {ax}")).small()).clicked() {
                                self.zero_request(Some(ax));
                            }
                        }
                    });
                });
            }
        });
        if let Some(axes) = self.confirm_zero.clone() {
            ui.horizontal(|ui| {
                let what = if axes.is_empty() { "all axes".to_string() } else { axes.clone() };
                ui.label(RichText::new(format!("Set work zero for {what} here?")).color(T.warn));
                if ui.button("Yes, set zero").clicked() {
                    self.be.call("zero", if axes.is_empty() { json!({}) } else { json!({ "axes": axes }) });
                    self.confirm_zero = None;
                }
                if ui.button("Cancel").clicked() {
                    self.confirm_zero = None;
                }
            });
        }
        ui.horizontal(|ui| {
            if btn(ui, "Zero all", connected) {
                self.zero_request(None);
            }
            if btn(ui, "Go to XY zero", idle) {
                self.be.call("goto_zero", json!({ "axes": "XY" }));
            }
            if btn(ui, "Go to…", idle) {
                self.goto_open = !self.goto_open;
            }
            if btn(ui, "Park", idle) {
                self.be.call("park", json!({}));
            }
        });
        if self.goto_open {
            egui::Frame::new().fill(T.field).corner_radius(6).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (i, ax) in ["X", "Y", "Z"].iter().enumerate() {
                        let l = ui.label(RichText::new(format!("Go to {ax}")).small().color(T.axis[i]));
                        ui.add(egui::TextEdit::singleline(&mut self.goto_vals[i]).desired_width(46.0).hint_text("–").id_salt(("goto", i))).labelled_by(l.id);
                    }
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.goto_relative, "Relative to here");
                    if btn(ui, "Go", idle) {
                        let mut a = json!({ "relative": self.goto_relative });
                        for (i, k) in ["x", "y", "z"].iter().enumerate() {
                            if let Ok(v) = self.goto_vals[i].trim().parse::<f64>() {
                                a[*k] = json!(v * unit);
                            }
                        }
                        self.be.call("goto", a);
                    }
                });
            });
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Corners").small().color(T.dim));
            for (c, l) in [("back_left", "Back left"), ("back_right", "Back right"), ("front_left", "Front left"), ("front_right", "Front right")] {
                if ui.add_enabled(idle && m.status.homed, egui::Button::new(RichText::new(l).size(11.0)).small()).on_hover_text("Rapid to this machine corner at safe height").clicked() {
                    self.be.call("goto_corner", json!({ "corner": c }));
                }
            }
        });

        // Jog.
        ui.horizontal(|ui| {
            section(ui, "Jog");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for p in ["precise", "normal", "rapid"] {
                    let label = format!("{}{}", p[..1].to_uppercase(), &p[1..]);
                    if ui.selectable_label(self.preset == p, label).clicked() {
                        self.select_preset(p);
                    }
                }
            });
        });
        let u = if inch { "in" } else { "mm" };
        ui.horizontal(|ui| {
            let step = |ui: &mut egui::Ui, label: &str, v: &mut f64, unit: f64, sfx: &str| {
                ui.label(RichText::new(label).small().color(T.dim));
                let r = ui.small_button("−").on_hover_text(format!("Smaller {label} step"));
                let name = format!("Smaller {label} step");
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
                if r.clicked() {
                    *v = (*v / 10.0).max(0.001);
                }
                let mut d = *v / unit;
                if ui.add(egui::DragValue::new(&mut d).range(0.001..=1000.0).speed(0.1).max_decimals(3).suffix(sfx)).changed() {
                    *v = d * unit;
                }
                let r = ui.small_button("+").on_hover_text(format!("Bigger {label} step"));
                let name = format!("Bigger {label} step");
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
                if r.clicked() {
                    *v = (*v * 10.0).min(1000.0);
                }
            };
            step(ui, "XY", &mut self.step, unit, &format!(" {u}"));
            step(ui, "Z", &mut self.z_step, unit, &format!(" {u}"));
        });
        ui.horizontal(|ui| {
            if has_a {
                ui.label(RichText::new("A").small().color(T.dim));
                ui.add(egui::DragValue::new(&mut self.step_a).range(0.01..=360.0).speed(0.5).suffix("°"));
            }
            ui.label(RichText::new("Feed").small().color(T.dim));
            let mut f = self.jog_feed / unit;
            if ui.add(egui::DragValue::new(&mut f).range(0.4..=10000.0).speed(10).suffix(format!(" {u}/min"))).changed() {
                self.jog_feed = f * unit;
            }
        });
        let can_jog = connected && matches!(m.status.state.as_str(), "Idle" | "Jog");
        ui.horizontal(|ui| {
            let sz = vec2(44.0, 36.0);
            egui::Grid::new("jogpad").spacing(vec2(4.0, 4.0)).show(ui, |ui| {
                let cells: [[(&str, f64, f64); 3]; 3] = [
                    [("↖", -1.0, 1.0), ("Y+", 0.0, 1.0), ("↗", 1.0, 1.0)],
                    [("X−", -1.0, 0.0), ("·", 0.0, 0.0), ("X+", 1.0, 0.0)],
                    [("↙", -1.0, -1.0), ("Y−", 0.0, -1.0), ("↘", 1.0, -1.0)],
                ];
                for row in cells {
                    for (label, x, y) in row {
                        if label == "·" {
                            if ui.add_enabled(connected, egui::Button::new(RichText::new("Stop").size(11.0)).min_size(sz)).on_hover_text("Stop jogging").clicked() {
                                self.jog_hold = None;
                                self.be.call("jog_stop", json!({}));
                            }
                        } else {
                            self.jog_button(ui, RichText::new(label).strong(), [x, y, 0.0, 0.0], sz, can_jog);
                        }
                    }
                    ui.end_row();
                }
            });
            ui.add_space(10.0);
            ui.vertical(|ui| {
                self.jog_button(ui, RichText::new("Z+").strong().color(T.axis[2]), [0.0, 0.0, 1.0, 0.0], vec2(52.0, 36.0), can_jog);
                self.jog_button(ui, RichText::new("Z−").strong().color(T.axis[2]), [0.0, 0.0, -1.0, 0.0], vec2(52.0, 36.0), can_jog);
            });
            if has_a {
                ui.vertical(|ui| {
                    self.jog_button(ui, RichText::new("A+").strong(), [0.0, 0.0, 0.0, 1.0], vec2(44.0, 36.0), can_jog);
                    self.jog_button(ui, RichText::new("A−").strong(), [0.0, 0.0, 0.0, -1.0], vec2(44.0, 36.0), can_jog);
                });
            }
        });

        // Overrides.
        section(ui, "Overrides");
        for (label, target, value) in [("Feed", "feed", m.status.overrides.feed), ("Spindle", "spindle", m.status.overrides.spindle)] {
            ui.horizontal(|ui| {
                ui.add_sized(vec2(52.0, 20.0), egui::Label::new(RichText::new(label).small().color(T.dim)));
                // Drag to the percent you want; sent on release.
                let mut v = self.ovr_drag.get(target).copied().unwrap_or(value as f64);
                let r = ui.add_enabled(connected, egui::Slider::new(&mut v, 10.0..=200.0).show_value(false).step_by(1.0));
                r.widget_info(|| egui::WidgetInfo::slider(connected, v, format!("{label} override")));
                if r.dragged() || r.changed() {
                    self.ovr_drag.insert(target, v);
                }
                if r.drag_stopped() || (r.changed() && !r.dragged()) {
                    self.ovr_drag.remove(target);
                    self.be.call("override", json!({ "target": target, "value": v.round() as u32 }));
                }
                ui.add_sized(vec2(44.0, 20.0), egui::Label::new(RichText::new(format!("{value}%")).monospace()));
            });
            ui.horizontal(|ui| {
                ui.add_space(56.0);
                for (t, a) in [("-10", "minus10"), ("-1", "minus1"), ("100", "reset"), ("+1", "plus1"), ("+10", "plus10")] {
                    if ui.add_enabled(connected, egui::Button::new(RichText::new(t).size(11.0)).min_size(vec2(32.0, 20.0))).clicked() {
                        self.be.call("override", json!({ "target": target, "action": a }));
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            ui.add_sized(vec2(52.0, 20.0), egui::Label::new(RichText::new("Rapid").small().color(T.dim)));
            ui.add_sized(vec2(44.0, 20.0), egui::Label::new(RichText::new(format!("{}%", m.status.overrides.rapid)).monospace()));
            for v in ["25", "50", "100"] {
                if ui.add_enabled(connected, egui::Button::new(RichText::new(v).size(11.0)).min_size(vec2(40.0, 20.0))).clicked() {
                    self.be.call("override", json!({ "target": "rapid", "action": v }));
                }
            }
        });

        // Spindle and coolant.
        section(ui, "Spindle and coolant");
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut self.rpm).range(0.0..=60000.0).speed(100).suffix(" rpm"));
            let a = &m.status.accessories;
            if ui.add_enabled(connected, egui::Button::new("CW").selected(a.spindle_cw)).clicked() {
                self.be.call("spindle", json!({ "state": "cw", "rpm": self.rpm }));
            }
            if ui.add_enabled(connected, egui::Button::new("CCW").selected(a.spindle_ccw)).clicked() {
                self.be.call("spindle", json!({ "state": "ccw", "rpm": self.rpm }));
            }
            if ui.add_enabled(connected, egui::Button::new("Off")).clicked() {
                self.be.call("spindle", json!({ "state": "off" }));
            }
        });
        ui.horizontal(|ui| {
            let a = &m.status.accessories;
            if ui.add_enabled(connected, egui::Button::new("Flood").selected(a.flood)).clicked() {
                self.be.call("coolant", json!({ "flood": !a.flood }));
            }
            if ui.add_enabled(connected, egui::Button::new("Mist").selected(a.mist)).clicked() {
                self.be.call("coolant", json!({ "mist": !a.mist }));
            }
        });
    }
}
