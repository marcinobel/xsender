//! Window shell: the top bar (brand, connection pill, chips, Home, state
//! pill, progress chip, safety cluster, bell), the state rail, the status
//! bar, the narrow layout's bottom action bar, the connect and daemon cards,
//! file drop, the distance-mode overlay and the window title.

use super::toolchange::GoOn;
use super::{fmt_time, gate, rotary, App, Tab};
use crate::theme::{self, elevation, layout as metrics, radius, space, ty, Tone, T};
use crate::ui_kit::{self, icons::Icon, tone_btn, tone_btn_hint, tone_btn_sized, Choice, Confirm};
use egui::{vec2, Align, Align2, Color32, Id, Layout, Order, Rect, RichText, Stroke};
use serde_json::{json, Value};
use xsender_core::state::{ConnState, JobState, MachineState};

/// Below this window width the top bar drops the wordmark text and the
/// progress chip, so the safety cluster keeps its room.
const COMPACT_BAR_W: f32 = 1300.0;
/// Widest the connection pill's text gets before it is cut with "…".
const PILL_TEXT_W: f32 = 240.0;
/// Narrow action bar: height of the safety buttons.
const ACTION_BTN_H: f32 = 56.0;
/// Distance mode: height of its Hold and Stop job buttons.
const DISTANCE_BTN_H: f32 = 56.0;
/// Status bar: widest the modal-state text gets.
const MODAL_TEXT_W: f32 = 360.0;
/// Status bar: room kept for the right-hand group.
const STATUS_RIGHT_W: f32 = 420.0;
/// Width of the connect card's Connect button row and form fields.
const DAEMON_CARD_W: f32 = 440.0;
/// How many earlier targets the connect card offers.
const RECENT_TARGETS: usize = 3;
/// Command that starts the daemon by hand.
const DAEMON_CMD: &str = "xsender daemon";
/// State rail pulse in alarm: cycles per second.
const PULSE_HZ: f32 = 0.8;
/// The wordmark's square and the inset of the cross drawn in it.
const BRAND: f32 = 16.0;
const BRAND_INSET: f32 = 4.0;
/// The connection pill's status dot: its slot and radius.
const LINK_DOT: f32 = 10.0;
const LINK_DOT_R: f32 = 4.5;
/// The status bar's state dot and its icons.
const STATUS_DOT: f32 = 8.0;
const STATUS_ICON: f32 = 14.0;
/// Height of the "Drop to open" line on the drop overlay.
const DROP_TEXT_H: f32 = 40.0;

/// Connect arguments for a target, as `connect` takes them.
pub(super) fn connect_args(t: &xsender_core::Target) -> Value {
    match t {
        xsender_core::Target::Tcp { address } => json!({ "tcp": address }),
        xsender_core::Target::Serial { port, baud } => json!({ "port": port, "baud": baud }),
    }
}

/// A short name for connect arguments, for chips ("192.168.5.1:23").
fn target_name(args: &Value) -> String {
    args["tcp"].as_str().or(args["port"].as_str()).unwrap_or("").to_string()
}

/// A clickable pill (rotary and agent chips): tinted fill, tone edge, and
/// the label in `text` – like `ui_kit::badge`, the tone-coloured label is
/// below 4.5:1 on its own tint.
fn chip_btn(ui: &mut egui::Ui, text: &str, color: Color32) -> egui::Response {
    let b = egui::Button::new(RichText::new(text).text_style(egui::TextStyle::Small).strong().color(T.text))
        .fill(color.gamma_multiply(ui_kit::BADGE_TINT))
        .stroke(Stroke::new(1.0, color.gamma_multiply(ui_kit::BADGE_EDGE)))
        .corner_radius(radius::PILL)
        .min_size(vec2(0.0, metrics::current().small_h));
    ui.add(b)
}

/// Draws `add` at the right end of a horizontal row, left to right, so the
/// Tab order matches what is seen. `last_w` is the group's width from the
/// last frame (a measured spacer); it is updated here.
fn right_group(ui: &mut egui::Ui, last_w: &mut f32, add: impl FnOnce(&mut egui::Ui)) {
    let gap = ui.spacing().item_spacing.x;
    let space = (ui.available_width() - *last_w).max(0.0);
    ui.add_space(space);
    let start = ui.cursor().min.x;
    add(ui);
    *last_w = (ui.cursor().min.x - start - gap).max(0.0);
}

impl App {
    /// The derived state shown in the pill, the rail and the title.
    pub(super) fn shown_state(m: &Option<MachineState>) -> (String, Tone) {
        match m {
            Some(m) => gate::display_state(m),
            None => ("Starting".into(), Tone::Neutral),
        }
    }

    pub(super) fn top_bar(&mut self, ctx: &egui::Context, m: &Option<MachineState>, status: &Option<Value>) {
        let bar = self.rects.top_bar;
        let compact = bar.width() < COMPACT_BAR_W;
        let (pad_x, pad_y) = (space::M, ((bar.height() - metrics::current().safety_btn.y) / 2.0).max(space::XS));
        egui::Area::new(Id::unique("top_bar")).fixed_pos(bar.min).order(Order::Middle).accessible_name("Top bar").show(ctx, |ui| {
            egui::Frame::new().fill(T.bar).inner_margin(egui::Margin::symmetric(pad_x as i8, pad_y as i8)).show(ui, |ui| {
                ui.set_width(bar.width() - 2.0 * pad_x);
                ui.set_height(bar.height() - 2.0 * pad_y);
                ui.horizontal_centered(|ui| {
                    self.brand(ui, compact);
                    ui.add_space(space::S);
                    self.connection_pill(ui, m);
                    self.chips(ui, m, status);
                    if let Some(m) = m.as_ref().filter(|m| m.connection.state == ConnState::Connected) {
                        self.home_and_spindle(ui, m);
                    }
                    ui.add_space(space::L);
                    let mut w = self.bar_right_w;
                    right_group(ui, &mut w, |ui| {
                        let (label, tone) = Self::shown_state(m);
                        // A continuous jog from this window names its direction.
                        let label = self.jog_pill().unwrap_or(label);
                        ui_kit::state_pill(ui, &label, tone);
                        if let Some(m) = m.as_ref().filter(|m| !compact && matches!(m.job.state, JobState::Running | JobState::Paused)) {
                            ui_kit::badge(ui, &progress_text(m), T.text);
                        }
                        if !self.narrow {
                            ui.add_space(space::S);
                            let size = metrics::current().safety_btn;
                            self.safety_overlay(ctx, ui, "top_safety", m, size);
                        }
                        ui.add_space(space::S);
                        self.notice_button(ui);
                    });
                    self.bar_right_w = w;
                });
            });
            node_bounds(ui, bar);
        });
        self.disconnect_modal(ctx, m);
    }

    fn brand(&mut self, ui: &mut egui::Ui, compact: bool) {
        // Wordmark: our own, plain.
        let (r, _) = ui.allocate_exact_size(vec2(BRAND, BRAND), egui::Sense::hover());
        ui.painter().rect_filled(r, radius::SM, T.accent);
        let i = BRAND_INSET;
        ui.painter().line_segment([r.left_top() + vec2(i, i), r.right_bottom() - vec2(i, i)], Stroke::new(2.0, T.bar));
        ui.painter().line_segment([r.right_top() + vec2(-i, i), r.left_bottom() + vec2(i, -i)], Stroke::new(2.0, T.bar));
        if !compact {
            ui.label(RichText::new("xsender").text_style(ty::title()).strong());
        }
    }

    /// Status dot plus "target · firmware"; its menu holds Disconnect. When
    /// not connected it opens the machine panel, where the connect card is.
    fn connection_pill(&mut self, ui: &mut egui::Ui, m: &Option<MachineState>) {
        let connected = m.as_ref().filter(|m| m.connection.state == ConnState::Connected);
        let (r, _) = ui.allocate_exact_size(vec2(LINK_DOT, LINK_DOT), egui::Sense::hover());
        ui.painter().circle_filled(r.center(), LINK_DOT_R, if connected.is_some() { T.ok } else { T.dim });
        let Some(m) = connected else {
            let r = ui.add(egui::Button::new(RichText::new("No machine").color(T.dim)).frame(false));
            if ui_kit::tip(r, "Open the connect card in the machine panel").clicked() {
                self.panel_hidden = false;
            }
            return;
        };
        let target = m.connection.target.as_ref().map(|t| t.to_string()).unwrap_or_default();
        let fw = format!("{} {}", m.connection.firmware.map(|f| format!("{f:?}")).unwrap_or_default(), m.connection.version.clone().unwrap_or_default());
        let text = if fw.trim().is_empty() { target.clone() } else { format!("{target} · {}", fw.trim()) };
        let job_on = gate::job_active(m);
        ui.scope(|ui| {
            ui.set_max_width(PILL_TEXT_W);
            // Always this wide, so the bar never shifts when the text
            // changes; a long target or firmware string ends in "…" and the
            // tooltip has it all.
            let b = egui::Button::new(RichText::new(&text).color(T.text)).truncate().min_size(vec2(PILL_TEXT_W, 0.0));
            let r = ui_kit::tip(ui.add(b), format!("{text}\nOpen for Disconnect"));
            egui::Popup::menu(&r).show(|ui| {
                ui.label(RichText::new(format!("Connected to {target}")).small().color(T.dim));
                if ui_kit::btn_sm(ui, "Disconnect", true).clicked() {
                    // Anything but a quiet idle machine asks first: a job, a
                    // jog, homing or a probe would carry on without xsender.
                    if job_on || m.status.state != "Idle" {
                        self.confirm_disconnect = true;
                    } else {
                        self.be.call("disconnect", json!({}));
                    }
                    ui.close();
                }
            });
        });
    }

    /// The disconnect-while-busy dialog; Keep connected has the focus. The
    /// text says what is going on: a running job, a paused job, or a move.
    fn disconnect_modal(&mut self, ctx: &egui::Context, m: &Option<MachineState>) {
        if !self.confirm_disconnect {
            return;
        }
        let (title, body) = match m.as_ref().map(|m| (m.job.state, m.status.state.as_str())) {
            Some((JobState::Running | JobState::Stopping, _)) => (
                "Disconnect while a job runs?",
                "A job is running. Disconnecting stops sending G-code: the machine finishes the few lines it already has and then stops, mid-cut.",
            ),
            Some((JobState::Paused, _)) => (
                "Disconnect from a paused job?",
                "A job is paused. Disconnecting ends it: it cannot be resumed afterwards, and the spindle state is left as it is.",
            ),
            _ => (
                "Disconnect while the machine moves?",
                "The machine is not idle (jogging, homing or probing). After a disconnect xsender cannot stop it: a jog may run on to the end of travel.",
            ),
        };
        let c = Confirm { id: "disconnect", title, body, safe: "Keep connected", risky: "Disconnect anyway", risky_tone: Tone::Danger };
        match ui_kit::confirm_modal(ctx, &c) {
            Choice::Open => {}
            Choice::Safe => self.confirm_disconnect = false,
            Choice::Risky => {
                self.confirm_disconnect = false;
                self.be.call("disconnect", json!({}));
            }
        }
    }

    /// Rotary and agent warnings; each opens the page that changes it.
    fn chips(&mut self, ui: &mut egui::Ui, m: &Option<MachineState>, status: &Option<Value>) {
        let cfg = self.cfg();
        if let Some(m) = m.as_ref().filter(|_| cfg["rotary"]["enabled"].as_bool().unwrap_or(false)) {
            let port = if rotary::y_port_active(&cfg, m) { "Y port" } else { "A axis" };
            let r = chip_btn(ui, &format!("Rotary on · {port}"), T.warn);
            if ui_kit::tip(r, "Rotary mode is on. Open the Rotary page").clicked() {
                self.panel_hidden = false;
                self.switch_tab(Tab::Tools);
                self.tool_page = "Rotary";
            }
        }
        let ask = status.as_ref().and_then(|s| s["policy"]["agent_confirm_motion"].as_bool()).unwrap_or(true);
        if !ask {
            let r = chip_btn(ui, "Agents may move", T.warn);
            if ui_kit::tip(r, "Agents can move the machine without asking. Open Settings › Safety").clicked() {
                self.panel_hidden = false;
                self.switch_tab(Tab::Settings);
                if self.tab == Tab::Settings {
                    self.settings_page = "Safety";
                }
            }
        }
    }

    fn home_and_spindle(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        // Kept apart from the often-clicked connection pill: one click homes.
        ui.add_space(space::L);
        // Homing is how an alarm 11 is cleared, so it stays allowed in alarm.
        let alarm = m.status.state == "Alarm" && !gate::job_active(m);
        let g = gate::machine_free(m);
        let needs_home = alarm && m.alarm.as_ref().is_some_and(|a| a.code == 11);
        let r = tone_btn(ui, "Home", if needs_home { Tone::Primary } else { Tone::Neutral }, g.allowed() || alarm);
        let r = if alarm { r } else { g.explain(r) };
        if r.clicked() {
            self.be.call("home", json!({}));
        }
        let a = &m.status.accessories;
        if a.spindle_cw || a.spindle_ccw {
            let laser = m.settings.get(&32).is_some_and(|v| v == "1");
            let what = if laser { "Laser" } else { "Spindle" };
            ui_kit::badge(ui, &format!("{what} {:.0}", m.status.spindle_rpm), T.warn);
        }
    }

    /// The one Hold behind every Hold button and the hold half of the hold
    /// toggle: a feed hold, which stops at once and is always safe to send.
    pub(super) fn hold(&self) {
        self.be.call("feed_hold", json!({}));
    }

    /// Draws the safety cluster on its own layer above every dialog's
    /// backdrop, where the cursor of `ui` is, and keeps its room in `ui`. A
    /// modal dialog blocks clicks to everything under it; Stop job and Stop
    /// now must never be under it.
    fn safety_overlay(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, id: &str, m: &Option<MachineState>, size: egui::Vec2) {
        let row = ui.max_rect();
        let at = egui::pos2(ui.cursor().min.x, row.center().y - size.y / 2.0);
        let spacing = ui.spacing().clone();
        let r = egui::Area::new(Id::unique(("safety_overlay", id)))
            .order(Order::Tooltip)
            .fixed_pos(at)
            .accessible_name("Safety buttons")
            .show(ctx, |ui| {
                *ui.spacing_mut() = spacing;
                ui.horizontal(|ui| self.safety_cluster(ui, m, size)).response.rect
            });
        ui.allocate_exact_size(r.inner.size(), egui::Sense::hover());
    }

    /// Hold ⇄ Resume, Stop job (only while a job is active), a 16 px gap,
    /// then Stop now – the same order in every state and layout. In Shop
    /// floor each label has its key chord under it.
    pub(super) fn safety_cluster(&mut self, ui: &mut egui::Ui, m: &Option<MachineState>, size: egui::Vec2) {
        let connected = m.as_ref().filter(|m| m.connection.state == ConnState::Connected);
        let st = connected.map(|m| m.status.state.as_str()).unwrap_or("");
        let js = connected.map(|m| m.job.state).unwrap_or(JobState::None);
        let gap = ui.spacing().item_spacing.x;
        let shop_floor = theme::density() == theme::Density::ShopFloor;
        let keys = |actions: &[&str]| if shop_floor { self.key_hint(actions) } else { None };
        let (k_toggle, k_cycle, k_hold, k_stop, k_reset) =
            (keys(&["hold_toggle"]), keys(&["hold_toggle", "cycle_start"]), keys(&["hold_toggle", "feed_hold"]), keys(&["job_stop"]), keys(&["soft_reset"]));
        // Hold or Resume (Continue job at a tool change): the same branch as
        // the run row and the keys, all through `resume`.
        let go_on = connected.map(|m| (m, self.go_on(m)));
        match go_on {
            Some((m, GoOn::ToolChange(g))) => {
                let r = g.explain(tone_btn_hint(ui, "Continue job", k_toggle.as_deref(), Tone::Ok, g.allowed(), size)).on_hover_text("Leave the tool change and go on with the job");
                if r.clicked() {
                    self.resume(m);
                }
            }
            Some((m, go @ (GoOn::Job(_) | GoOn::Cycle(_) | GoOn::Skip { .. }))) => {
                let hint = match &go {
                    GoOn::Skip { line, .. } => format!("Line {line} was rejected: asks before skipping it"),
                    _ if js == JobState::Paused => "Resume the job".to_string(),
                    _ => "Resume from the hold (cycle start)".to_string(),
                };
                let k = if matches!(go, GoOn::Cycle(_)) { k_cycle } else { k_toggle };
                let g = go.gate().cloned().unwrap_or_else(gate::Gate::open);
                let r = tone_btn_hint(ui, "Resume", k.as_deref(), Tone::Ok, g.allowed(), size);
                let r = if g.allowed() { r.on_hover_text(hint) } else { g.explain(r) };
                if r.clicked() {
                    self.resume(m);
                }
            }
            _ => {
                // A feed hold is always safe to send, also in the gap
                // between a move starting and the next status report. At
                // rest it keeps the quiet look.
                let moving = matches!(st, "Run" | "Jog" | "Home") || js == JobState::Running;
                let k = k_hold;
                let tone = if moving { Tone::Warn } else { Tone::Neutral };
                let r = tone_btn_hint(ui, "Hold", k.as_deref(), tone, connected.is_some(), size);
                let r = if connected.is_some() { r.on_hover_text("Feed hold: slow down and pause") } else { ui_kit::tip(r, "Connect a machine first") };
                if r.clicked() {
                    self.hold();
                }
            }
        }
        if let Some(m) = connected.filter(|m| gate::job_active(m)) {
            // At least `space::M` between Hold and Stop job: a slip must not
            // end the job.
            ui.add_space((space::M - gap).max(0.0));
            let stopping = m.job.state == JobState::Stopping;
            let r = tone_btn_hint(ui, "Stop job", k_stop.as_deref(), Tone::Danger, !stopping, size);
            let r = if stopping { ui_kit::tip(r, "The job is stopping") } else { r.on_hover_text("Stop the job and lift clear") };
            if r.clicked() {
                self.be.call("job_stop", json!({}));
            }
        }
        ui.add_space((space::L - gap).max(0.0));
        let loud = matches!(st, "Alarm" | "Door");
        let r = tone_btn_hint(ui, "Stop now", k_reset.as_deref(), if loud { Tone::Danger } else { Tone::DangerOutline }, connected.is_some(), size);
        let r = if connected.is_some() { r.on_hover_text("Soft reset: stops all motion at once. Zero may need setting again.") } else { ui_kit::tip(r, "Connect a machine first") };
        if r.clicked() {
            self.be.call("soft_reset", json!({}));
        }
    }

    /// The 4 px band under the top bar in the state colour. It pulses only
    /// in alarm, and never with reduce motion.
    pub(super) fn state_rail(&mut self, ctx: &egui::Context, m: &Option<MachineState>) {
        let (_, tone) = Self::shown_state(m);
        let mut c = ui_kit::tone_color(tone);
        self.rail_color = c;
        if tone == Tone::Danger && !theme::reduce_motion() {
            let t = ctx.input(|i| i.time) as f32;
            let k = 0.75 + 0.25 * (t * PULSE_HZ * std::f32::consts::TAU).sin();
            c = c.gamma_multiply(k);
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        let painter = ctx.layer_painter(egui::LayerId::new(Order::Middle, Id::unique("state_rail")));
        painter.rect_filled(self.rects.rail, 0.0, c);
    }

    pub(super) fn status_bar(&mut self, ctx: &egui::Context, status: &Option<Value>, m: &Option<MachineState>) {
        let bar = self.rects.status_bar;
        egui::Area::new(Id::unique("status_bar")).fixed_pos(bar.min).order(Order::Middle).show(ctx, |ui| {
            egui::Frame::new().fill(T.bar).inner_margin(egui::Margin::symmetric(space::M as i8, space::XS as i8)).show(ui, |ui| {
                ui.set_width(bar.width() - 2.0 * space::M);
                ui.set_height(bar.height() - 2.0 * space::XS);
                ui.horizontal_centered(|ui| {
                    let Some(m) = m.as_ref() else {
                        ui.label(RichText::new("Starting…").small().color(T.dim));
                        return;
                    };
                    let caption = |ui: &mut egui::Ui, t: &str| {
                        ui.label(RichText::new(t).small().color(T.dim));
                    };
                    let value = |ui: &mut egui::Ui, t: String| {
                        ui.label(RichText::new(t).monospace().small().color(T.text));
                    };
                    let st = if m.connection.state == ConnState::Connected { m.status.state.as_str() } else { "Disconnected" };
                    // The dot takes the derived state's colour (the same as
                    // the pill and the rail), so a paused job never shows a
                    // green dot next to an amber pill.
                    let (_, tone) = gate::display_state(m);
                    let (r, _) = ui.allocate_exact_size(vec2(STATUS_DOT, STATUS_DOT), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), STATUS_DOT / 2.0, ui_kit::tone_color(tone));
                    caption(ui, "Controller");
                    ui.label(RichText::new(st).small().color(T.text));
                    ui.separator();
                    let p = m.status.mpos;
                    let pos = format!("{:.3} {:.3} {:.3}", p[0], p[1], p[2]);
                    if m.connection.state == ConnState::Connected {
                        caption(ui, "MPos");
                        value(ui, pos);
                    } else {
                        // The last report before the link dropped: dimmed and said so.
                        caption(ui, &format!("MPos ({})", super::control::LAST_KNOWN.to_lowercase()));
                        let r = ui.label(RichText::new(&pos).monospace().small().color(T.dim));
                        let name = format!("Last known machine position {pos}");
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &name));
                    }
                    ui.separator();
                    caption(ui, "F");
                    value(ui, format!("{:.0}", m.status.feed));
                    caption(ui, "S");
                    value(ui, format!("{:.0}", m.status.spindle_rpm));
                    if let Some(modal) = m.modal.as_ref() {
                        let room = (ui.available_width() - STATUS_RIGHT_W).min(MODAL_TEXT_W);
                        if room > 60.0 {
                            ui.separator();
                            ui.scope(|ui| {
                                ui.set_max_width(room);
                                ui.add(egui::Label::new(RichText::new(modal).monospace().small().color(T.text)).truncate());
                            });
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let ask = status.as_ref().map(|s| s["policy"]["agent_confirm_motion"].as_bool().unwrap_or(true)).unwrap_or(true);
                        let (txt, c) = if ask { ("Agents ask before moving", T.text) } else { ("Agents move without asking", T.warn) };
                        ui.label(RichText::new(txt).small().color(c));
                        let (r, _) = ui.allocate_exact_size(vec2(STATUS_ICON, STATUS_ICON), egui::Sense::hover());
                        crate::ui_kit::icons::paint(ui.painter(), r, Icon::Shield, c);
                        // Protective rules that are off, in warn; a click opens Settings › Safety.
                        let off = super::rules_off(status.as_ref().map(|s| &s["policy"]).filter(|_| m.connection.state == ConnState::Connected), &self.cfg());
                        if !off.is_empty() {
                            ui.separator();
                            let text = format!("Off: {}", off.join(", "));
                            let r = ui.add(egui::Label::new(RichText::new(&text).small().color(T.warn)).sense(egui::Sense::click()));
                            let name = format!("Safety rules off: {}. Open Safety settings", off.join(", "));
                            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
                            let (ir, _) = ui.allocate_exact_size(vec2(STATUS_ICON, STATUS_ICON), egui::Sense::hover());
                            crate::ui_kit::icons::paint(ui.painter(), ir, Icon::Warning, T.warn);
                            if crate::ui_kit::tip(r, "Safety rules that are turned off. Click to open Settings › Safety").clicked() {
                                self.switch_tab(Tab::Settings);
                                if self.tab == Tab::Settings {
                                    self.settings_search.clear();
                                    self.go_settings_page("Safety");
                                }
                            }
                        }
                        if let Some((free, size)) = m.status.buffer {
                            ui.separator();
                            value(ui, format!("{free} free · RX {size}"));
                            caption(ui, "Planner");
                        }
                    });
                });
            });
        });
    }

    /// Narrow layout: state pill on the left, the safety cluster at 56 px on
    /// the right, pinned above the status bar.
    pub(super) fn action_bar(&mut self, ctx: &egui::Context, m: &Option<MachineState>) {
        let rect = self.rects.action_bar;
        if !rect.is_positive() {
            return;
        }
        egui::Area::new(Id::unique("action_bar")).fixed_pos(rect.min).order(Order::Middle).accessible_name("Safety actions").show(ctx, |ui| {
            let pad = space::M;
            egui::Frame::new().fill(T.bar).stroke(Stroke::new(1.0, T.border)).inner_margin(egui::Margin::symmetric(pad as i8, space::XS as i8)).show(ui, |ui| {
                ui.set_width(rect.width() - 2.0 * pad);
                ui.set_height(rect.height() - 2.0 * space::XS);
                ui.horizontal_centered(|ui| {
                    if let Some(m) = m.as_ref().filter(|m| matches!(m.job.state, JobState::Running | JobState::Paused)) {
                        ui.label(RichText::new(progress_text(m)).small().color(T.text));
                    }
                    let h = ACTION_BTN_H.min(rect.height() - 2.0 * space::XS);
                    let size = vec2(metrics::current().safety_btn.x, h);
                    let mut w = self.action_right_w;
                    right_group(ui, &mut w, |ui| self.safety_overlay(ctx, ui, "action_safety", m, size));
                    self.action_right_w = w;
                });
            });
            node_bounds(ui, rect);
        });
    }

    /// "Connect a machine" card at the top of the machine panel while
    /// disconnected.
    pub(super) fn connect_card(&mut self, ui: &mut egui::Ui) {
        ui_kit::inset(ui, Tone::Primary, |ui| {
            let t = ui.label(RichText::new("Connect a machine").text_style(ty::title()));
            ui_kit::a11y::heading_named(&t, 2, "Connect a machine");
            ui.add_space(space::XS);
            ui_kit::segmented(ui, &mut self.use_tcp, &[(true, "Network"), (false, "USB")]);
            ui.add_space(space::XS);
            if self.use_tcp {
                ui_kit::form_row(ui, "Address", |ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.tcp).desired_width(ui.available_width()).hint_text("host:port"));
                });
            } else {
                self.port_picker(ui);
            }
            let busy = self.be.busy("connect");
            let w = ui.available_width();
            if tone_btn_sized(ui, if busy { "Connecting…" } else { "Connect" }, Tone::Primary, !busy, vec2(w, metrics::current().motion_h)).clicked() {
                let args = if self.use_tcp { json!({ "tcp": self.tcp }) } else { json!({ "port": self.port, "baud": self.baud }) };
                self.connect(args);
            }
            self.recent_target_chips(ui);
            let cfg = self.cfg();
            let mut auto = cfg["auto_reconnect"].as_bool().unwrap_or(false);
            if ui.checkbox(&mut auto, "Reconnect on start").on_hover_text("Connect to the last machine when xsender starts").changed() {
                self.cfg_set(json!({ "auto_reconnect": auto }));
            }
            ui.label(RichText::new("No machine? Run xsender sim, then connect to 127.0.0.1:23000.").small().color(T.dim));
        });
        ui.add_space(space::S);
    }

    fn port_picker(&mut self, ui: &mut egui::Ui) {
        let ports = self.be.shared.lock().unwrap().slots.get("ports").and_then(|v| v.as_array().cloned());
        if ports.is_none() && !self.be.busy("ports_list") && !self.ports_asked {
            self.ports_asked = true;
            self.be.fetch("ports", "ports_list", json!({}));
        }
        let ports = ports.unwrap_or_default();
        let (cnc, other): (Vec<&Value>, Vec<&Value>) = ports.iter().partition(|p| p["recognized"].as_bool().unwrap_or(false));
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_label("Port").selected_text(if self.port.is_empty() { "Choose port" } else { &self.port }).width(190.0).show_ui(ui, |ui| {
                if ports.is_empty() {
                    ui.label(RichText::new("No ports found").color(T.dim));
                }
                for p in &cnc {
                    let name = p["port"].as_str().unwrap_or("").to_string();
                    ui.selectable_value(&mut self.port, name.clone(), name).on_hover_text(p["description"].as_str().unwrap_or(""));
                }
                if !other.is_empty() {
                    ui.separator();
                    ui.label(RichText::new("Other ports").small().color(T.dim));
                    for p in &other {
                        let name = p["port"].as_str().unwrap_or("").to_string();
                        ui.selectable_value(&mut self.port, name.clone(), RichText::new(&name).color(T.dim)).on_hover_text(p["description"].as_str().unwrap_or(""));
                    }
                }
            });
            if ui_kit::btn_sm(ui, "Refresh", true).on_hover_text("Look for ports again").clicked() {
                self.be.fetch("ports", "ports_list", json!({}));
            }
            egui::ComboBox::from_label("Baud").selected_text(self.baud.to_string()).width(80.0).show_ui(ui, |ui| {
                for b in [9600, 57600, 115200, 230400, 250000] {
                    ui.selectable_value(&mut self.baud, b, b.to_string());
                }
            });
        });
    }

    /// Up to three earlier targets: the saved last one, then this session's.
    fn recent_target_chips(&mut self, ui: &mut egui::Ui) {
        let saved = serde_json::from_value::<xsender_core::Target>(self.cfg()["last_target"].clone()).ok().map(|t| connect_args(&t));
        let mut list: Vec<Value> = saved.into_iter().collect();
        for t in self.recent_targets.iter().rev() {
            if !list.contains(t) {
                list.push(t.clone());
            }
        }
        list.truncate(RECENT_TARGETS);
        if list.is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Recent").small().color(T.dim));
            for args in list {
                let name = target_name(&args);
                let r = chip_btn(ui, &name, T.accent);
                if ui_kit::tip(r, format!("Connect to {name}")).clicked() {
                    self.connect(args);
                }
            }
        });
    }

    /// Connects and remembers the target for the Recent chips.
    pub(super) fn connect(&mut self, args: Value) {
        self.recent_targets.retain(|t| *t != args);
        self.recent_targets.push(args.clone());
        self.be.call("connect", args);
    }

    /// While the daemon cannot be reached: what is happening, the command to
    /// start it by hand, and Retry.
    pub(super) fn daemon_card(&mut self, ctx: &egui::Context) {
        let Some(err) = self.be.shared.lock().unwrap().daemon_error.clone() else { return };
        let frame = theme::card_frame().shadow(elevation::e3()).inner_margin(egui::Margin::same(space::L as i8));
        egui::Area::new(Id::unique("daemon")).anchor(Align2::CENTER_CENTER, egui::Vec2::ZERO).order(Order::Foreground).accessible_name("Daemon status").show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_max_width(DAEMON_CARD_W);
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new());
                    let t = ui.label(RichText::new("Waiting for the xsender daemon").text_style(ty::heading()));
                    ui_kit::a11y::heading_named(&t, 2, "Waiting for the xsender daemon");
                });
                ui.label("The window talks to the machine through a background service, the daemon. xsender starts it by itself; if it does not come up, start it in a terminal:");
                ui.label(RichText::new(DAEMON_CMD).monospace().color(T.text));
                ui.horizontal(|ui| {
                    if ui_kit::btn_sm(ui, "Copy command", true).clicked() {
                        ui.ctx().copy_text(DAEMON_CMD.to_string());
                    }
                    if tone_btn(ui, "Retry", Tone::Primary, true).clicked() {
                        self.be.retry_daemon();
                    }
                });
                ui.label(RichText::new(err).small().color(T.dim));
            });
        });
    }

    /// Files dragged over the window: an overlay says what a drop does; a
    /// drop loads the file unless a job is active.
    pub(super) fn file_drop(&mut self, ctx: &egui::Context, m: &Option<MachineState>) {
        let (hovered, dropped) = ctx.input(|i| (i.raw.hovered_files.clone(), i.raw.dropped_files.clone()));
        let busy = m.as_ref().is_some_and(gate::job_active);
        const REFUSED: &str = "Stop the job before opening another program";
        if let Some(path) = dropped.iter().map(|f| f.path().to_path_buf()).find(|p| !p.as_os_str().is_empty()) {
            if busy {
                self.be.shared.lock().unwrap().toast(REFUSED, true);
            } else {
                self.be.call("file_load", json!({ "path": path.to_string_lossy() }));
            }
        }
        if hovered.is_empty() {
            return;
        }
        let name = hovered.iter().find_map(|f| f.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string())).unwrap_or_else(|| "the file".into());
        let (text, c) = if busy { (REFUSED.to_string(), T.err) } else { (format!("Drop to open {name}"), T.accent) };
        let view = self.rects.view;
        egui::Area::new(Id::unique("drop_overlay")).fixed_pos(view.min).order(Order::Foreground).interactable(false).show(ctx, |ui| {
            let r = view.shrink(space::M);
            ui.painter().rect(r, radius::LG, T.panel.gamma_multiply(0.85), Stroke::new(2.0, c), egui::StrokeKind::Inside);
            ui.put(Rect::from_center_size(r.center(), vec2(r.width(), DROP_TEXT_H)), egui::Label::new(RichText::new(text).text_style(ty::heading()).color(c)));
        });
    }

    /// Distance mode: big percent, time left and Hold / Stop job, centred
    /// in the view, readable from across the shop.
    pub(super) fn distance_overlay(&mut self, ctx: &egui::Context, m: &Option<MachineState>) {
        let Some(m) = m.as_ref().filter(|m| self.big_progress && matches!(m.job.state, JobState::Running | JobState::Paused)) else { return };
        let (left, right) = self.view_column();
        let at = egui::pos2((left + right) / 2.0, self.rects.view.center().y);
        let frame = theme::card_frame().shadow(elevation::e2()).inner_margin(egui::Margin::same(space::L as i8));
        egui::Area::new(Id::unique("distance")).fixed_pos(at).pivot(Align2::CENTER_CENTER).order(Order::Middle).accessible_name("Distance view").show(ctx, |ui| {
            let r = frame.show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    let total = m.job.total_lines.max(1);
                    let f = m.job.current_line.min(total) as f32 / total as f32;
                    let rem = m.job.remaining_seconds.map(fmt_time).unwrap_or_else(|| "–".into());
                    ui.label(RichText::new(format!("{:.0}%", f * 100.0)).text_style(ty::display()).strong().color(T.accent));
                    ui.label(RichText::new(format!("{} left · {} run", rem, fmt_time(m.job.elapsed_seconds))).text_style(ty::title()));
                    ui.add_space(space::S);
                    ui.horizontal(|ui| {
                        let size = vec2(metrics::current().safety_btn.x, DISTANCE_BTN_H);
                        // The same go-on as the top bar: Resume after a
                        // pause or a feed hold, Continue at a tool change.
                        match self.go_on(m) {
                            GoOn::Nothing => {
                                if tone_btn_sized(ui, "Hold", Tone::Warn, true, size).clicked() {
                                    self.hold();
                                }
                            }
                            go => {
                                let label = if matches!(go, GoOn::ToolChange(_)) { "Continue job" } else { "Resume" };
                                let g = go.gate().cloned().unwrap_or_else(gate::Gate::open);
                                if g.explain(tone_btn_sized(ui, label, Tone::Ok, g.allowed(), size)).clicked() {
                                    self.resume(m);
                                }
                            }
                        }
                        ui.add_space(space::L);
                        if tone_btn_sized(ui, "Stop job", Tone::Danger, m.job.state != JobState::Stopping, size).clicked() {
                            self.be.call("job_stop", json!({}));
                        }
                    });
                    // After a rejected line, the skip question shows here too.
                    if let (true, GoOn::Skip { line, .. }) = (self.skip_ask, self.go_on(m)) {
                        ui.add_space(space::S);
                        ui.label(RichText::new(format!("Skip line {line}? The next moves run without it.")).color(T.warn));
                        ui.horizontal(|ui| {
                            if tone_btn(ui, "Yes, skip it", Tone::Warn, true).clicked() {
                                self.skip_line(m);
                            }
                            if ui_kit::btn_sm(ui, "Cancel", true).clicked() {
                                self.skip_ask = false;
                            }
                        });
                    }
                });
            });
            node_bounds(ui, r.response.rect);
        });
    }

    /// Window title: "{file} – {state} – xsender".
    pub(super) fn window_title(&mut self, ctx: &egui::Context, status: &Option<Value>, m: &Option<MachineState>) {
        let (label, _) = Self::shown_state(m);
        let file = status.as_ref().and_then(|s| s["file"]["name"].as_str());
        let title = match file {
            Some(f) => format!("{f} – {label} – xsender"),
            None => format!("{label} – xsender"),
        };
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}

/// Gives an area's named node its bounds, so assistive tools (and tests) can
/// find where it is.
fn node_bounds(ui: &egui::Ui, r: Rect) {
    ui.ctx().accesskit_node_builder(ui.unique_id(), |n| {
        n.set_bounds(egui::accesskit::Rect { x0: r.min.x.into(), y0: r.min.y.into(), x1: r.max.x.into(), y1: r.max.y.into() });
    });
}

/// "62 % · 00:03:10 left" for the progress chip.
fn progress_text(m: &MachineState) -> String {
    let total = m.job.total_lines.max(1);
    let pct = m.job.current_line.min(total) * 100 / total;
    match m.job.remaining_seconds {
        Some(s) => format!("{pct} % · {} left", fmt_time(s)),
        None => format!("{pct} %"),
    }
}
