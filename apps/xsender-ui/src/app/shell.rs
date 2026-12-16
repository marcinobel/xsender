//! Window shell: the top bar (brand, connection pill, chips, Home, state
//! pill, progress chip, safety cluster, bell), the state rail, the status
//! bar, the narrow layout's bottom action bar, the connect and daemon cards,
//! file drop, the distance-mode overlay and the window title.

use super::toolchange::GoOn;
use super::{fmt_time, gate, rotary, App, Tab};
use crate::backend::DAEMON_GONE;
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
/// The connection pill shrinks to this before the chips fold into one.
const PILL_MIN_W: f32 = 120.0;
/// Narrowest the connection pill gets (only its menu caret; the tooltip
/// has it all).
const PILL_FLOOR_W: f32 = 32.0;
/// Room kept for the state pill before its width is measured.
const STATE_PILL_MIN_W: f32 = 120.0;
/// Narrow action bar: height of the safety buttons.
const ACTION_BTN_H: f32 = 56.0;
/// Distance mode: height of its Hold and Stop job buttons.
const DISTANCE_BTN_H: f32 = 56.0;
/// Status bar: widest the modal-state text gets.
const MODAL_TEXT_W: f32 = 360.0;
/// Status bar: below this room the modal-state text is left out.
const MODAL_MIN_W: f32 = 60.0;
/// Status bar: width a separator takes (egui's default, made explicit so
/// the measure in `status_left` and the drawing agree).
const STATUS_SEPARATOR: f32 = 6.0;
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
/// Line width of the link ring while no machine is connected.
const LINK_RING_W: f32 = 1.5;
/// The connection pill's menu caret.
const CARET: f32 = 12.0;
/// The status bar's state dot and its icons.
const STATUS_DOT: f32 = 8.0;
const STATUS_ICON: f32 = 14.0;
/// Height of the "Drop to open" line on the drop overlay.
const DROP_TEXT_H: f32 = 40.0;

/// The folded chips' label.
/// The folded chip: "modes", not "warnings", which the program card uses
/// for the fit check (VD L-2).
fn fold_text(n: usize) -> String {
    format!("{n} modes on")
}

/// "Spindle 18000" or "Laser 800" for the top bar.
fn spindle_badge_text(m: &MachineState) -> String {
    let laser = m.settings.get(&32).is_some_and(|v| v.trim() == "1");
    format!("{} {:.0}", if laser { "Laser" } else { "Spindle" }, m.status.spindle_rpm)
}

/// The spindle or laser badge, while it turns.
fn spindle_badge(ui: &mut egui::Ui, m: &MachineState) {
    let a = &m.status.accessories;
    if a.spindle_cw || a.spindle_ccw {
        ui_kit::badge(ui, &spindle_badge_text(m), T.warn);
    }
}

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

/// Chip tint under the pointer and while pressed (at rest: `BADGE_TINT`).
const CHIP_TINT_HOVER: f32 = 0.28;
const CHIP_TINT_DOWN: f32 = 0.38;

/// A clickable pill (rotary and agent chips): tinted fill, tone edge, and
/// the label in `text` – like `ui_kit::badge`, the tone-coloured label is
/// below 4.5:1 on its own tint. The tint deepens on hover and press, like
/// every other button (VD L-2).
fn chip_btn(ui: &mut egui::Ui, text: &str, color: Color32) -> egui::Response {
    let rich = RichText::new(text).text_style(egui::TextStyle::Small).family(ty::semibold()).color(T.text);
    let galley = egui::WidgetText::from(rich).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Small);
    let size = vec2(galley.size().x + 2.0 * ui.spacing().button_padding.x, metrics::current().small_h.max(galley.size().y));
    let (rect, r) = ui.allocate_exact_size(size, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let tint = if r.is_pointer_button_down_on() {
            CHIP_TINT_DOWN
        } else if r.hovered() {
            CHIP_TINT_HOVER
        } else {
            ui_kit::BADGE_TINT
        };
        let p = ui.painter();
        p.rect(rect, radius::PILL, color.gamma_multiply(tint), Stroke::new(1.0, color.gamma_multiply(ui_kit::BADGE_EDGE)), egui::StrokeKind::Inside);
        p.galley(rect.center() - galley.size() / 2.0, galley, T.text);
    }
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    r
}

/// Width of the safety cluster with buttons of `size`: three slots (Stop
/// job's is kept when no job runs), `space::M` after the first and
/// `space::L` before Stop now.
pub(super) fn cluster_w(size: egui::Vec2) -> f32 {
    3.0 * size.x + space::M + space::L
}

/// Width of a text in a style, as a widget lays it out on one line.
fn text_w(ui: &egui::Ui, text: RichText, style: egui::TextStyle) -> f32 {
    egui::WidgetText::from(text).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, style).size().x
}

/// Width of a `chip_btn`.
fn chip_w(ui: &egui::Ui, text: &str) -> f32 {
    text_w(ui, RichText::new(text).text_style(egui::TextStyle::Small).family(ty::semibold()), egui::TextStyle::Small) + 2.0 * ui.spacing().button_padding.x
}

/// A warning chip in the top bar and the page it opens.
struct Chip {
    text: String,
    tip: &'static str,
    opens: ChipPage,
}

#[derive(Clone, Copy)]
enum ChipPage {
    Rotary,
    Safety,
}

/// What the left side of the top bar shows in the room it has.
struct LeftFit {
    pill_w: f32,
    fold_chips: bool,
    spindle_badge: bool,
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
    /// The derived state shown in the pill, the rail and the title, with
    /// the window's "position not trusted" mark.
    pub(super) fn shown_state(&self, m: &Option<MachineState>) -> (String, Tone) {
        match m {
            Some(m) => self.shown_of(m),
            None if self.daemon_ended() => ("Not connected".into(), Tone::Neutral),
            None => ("Starting".into(), Tone::Neutral),
        }
    }

    /// `shown_state` of a known machine.
    fn shown_of(&self, m: &MachineState) -> (String, Tone) {
        self.with_trust(gate::display_state(m))
    }

    /// The daemon was there and has ended: only Retry starts it again.
    pub(super) fn daemon_ended(&self) -> bool {
        self.be.shared.lock().unwrap().daemon_error.as_ref().is_some_and(|e| e.starts_with(DAEMON_GONE))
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
                    // The right group (state pill, progress, safety cluster,
                    // bell) gets its room first; the left side gives way:
                    // the connection pill shrinks, the chips fold into one,
                    // the spindle badge goes (UX-H4).
                    let gap = ui.spacing().item_spacing.x;
                    let row = ui.max_rect();
                    let size = metrics::current().safety_btn;
                    let bell = metrics::current().small_h;
                    let cluster = if self.narrow { 0.0 } else { cluster_w(size) + space::S + gap };
                    let right_w = self.bar_right_w.max(STATE_PILL_MIN_W + gap + cluster + space::S + bell);
                    let left_w = (row.width() - right_w - space::L).max(0.0);
                    ui.allocate_ui_with_layout(vec2(left_w, row.height()), Layout::left_to_right(Align::Center), |ui| {
                        ui.set_max_width(left_w);
                        self.brand(ui, compact);
                        ui.add_space(space::S);
                        let chips = self.chip_list(m, status);
                        let fit = self.fit_left(ui, m, &chips);
                        let connected = m.as_ref().filter(|m| m.connection.state == ConnState::Connected);
                        // Home first, so chips and the pill's width never
                        // move it (B3a).
                        if let Some(m) = connected {
                            self.home_button(ui, m);
                        }
                        self.connection_pill(ui, m, fit.pill_w);
                        self.chips(ui, chips, fit.fold_chips);
                        if let Some(m) = connected.filter(|_| fit.spindle_badge) {
                            spindle_badge(ui, m);
                        }
                    });
                    let mut w = self.bar_right_w;
                    // Stop now's right edge: the bell and its gap after it.
                    let cluster_right = row.right() - bell - space::S - gap;
                    right_group(ui, &mut w, |ui| {
                        let (label, tone) = self.shown_state(m);
                        let word = m.as_ref().map(|m| self.with_trust(gate::state_word(m)).0).unwrap_or_else(|| label.clone());
                        // The percent shows once: in the progress chip, or
                        // in the narrow action bar; the pill keeps it only
                        // when neither shows (VD-17, UX-L4).
                        let job_on = m.as_ref().is_some_and(|m| matches!(m.job.state, JobState::Running | JobState::Paused));
                        let chip = job_on && !compact;
                        let shown = if chip || self.narrow { word.clone() } else { label };
                        // A continuous jog from this window names its direction.
                        let (shown, word) = match self.jog_pill() {
                            Some(j) => (j.clone(), j),
                            None => (shown, word),
                        };
                        // The compact bar keeps the state's first words; the
                        // name and the alert banner have the rest.
                        let shown = if compact { compact_word(&shown).to_string() } else { shown };
                        ui_kit::state_pill_named(ui, &shown, &word, tone);
                        if let Some(m) = m.as_ref().filter(|_| chip) {
                            ui_kit::badge(ui, &progress_text(m), T.text);
                        }
                        if !self.narrow {
                            ui.add_space(space::S);
                            self.safety_overlay(ctx, ui, "top_safety", m, size, cluster_right);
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

    /// How the left side of the top bar fits in `ui`'s width: Home stays,
    /// then the connection pill shrinks to `PILL_MIN_W`, then the chips
    /// fold into one, then the spindle badge goes (the spindle panel shows
    /// it too), then the pill shrinks to its floor.
    fn fit_left(&self, ui: &egui::Ui, m: &Option<MachineState>, chips: &[Chip]) -> LeftFit {
        let gap = ui.spacing().item_spacing.x;
        let pad = 2.0 * ui.spacing().button_padding.x;
        let avail = ui.available_width();
        let connected = m.as_ref().filter(|m| m.connection.state == ConnState::Connected);
        let home = if connected.is_some() {
            let label = text_w(ui, RichText::new("Home"), egui::TextStyle::Button) + pad;
            space::L + label.max(ui_kit::TONE_MIN_W) + gap
        } else {
            0.0
        };
        let badge = connected.filter(|m| m.status.accessories.spindle_cw || m.status.accessories.spindle_ccw).map_or(0.0, |m| {
            text_w(ui, RichText::new(spindle_badge_text(m)).small().strong(), egui::TextStyle::Small) + 2.0 * space::S + gap
        });
        let full: f32 = chips.iter().map(|c| chip_w(ui, &c.text) + gap).sum();
        let folded = if chips.len() > 1 { chip_w(ui, &fold_text(chips.len())) + gap } else { full };
        let rest = avail - (LINK_DOT + gap) - home - gap;
        let fold_chips = chips.len() > 1 && rest - full < PILL_MIN_W;
        let chips_w = if fold_chips { folded } else { full };
        let spindle_badge = rest - chips_w - badge >= PILL_MIN_W;
        let pill_w = (rest - chips_w - if spindle_badge { badge } else { 0.0 }).clamp(PILL_FLOOR_W, PILL_TEXT_W);
        LeftFit { pill_w, fold_chips, spindle_badge }
    }

    /// Status dot plus "target · firmware"; its menu holds Disconnect. When
    /// not connected it opens the machine panel, where the connect card is.
    /// `width` is the pill's width (see `fit_left`).
    fn connection_pill(&mut self, ui: &mut egui::Ui, m: &Option<MachineState>, width: f32) {
        let connected = m.as_ref().filter(|m| m.connection.state == ConnState::Connected);
        // Neutral at rest: a healthy link is the normal case, not news
        // (green is kept for states that ask for a look). No link: an empty
        // ring, so the two differ by shape, not only by the words.
        let (r, _) = ui.allocate_exact_size(vec2(LINK_DOT, LINK_DOT), egui::Sense::hover());
        if connected.is_some() {
            ui.painter().circle_filled(r.center(), LINK_DOT_R, ui_kit::tone_color(Tone::Neutral));
        } else {
            ui.painter().circle_stroke(r.center(), LINK_DOT_R, Stroke::new(LINK_RING_W, T.dim));
        }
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
            ui.set_max_width(width);
            // Always this wide, so the bar never shifts when the text
            // changes; a long target or firmware string ends in "…" and the
            // tooltip has it all.
            // A caret says it opens a menu (F2). At its narrowest the pill
            // is the caret alone: "…" says no more, and the name has it all.
            let caret = egui::IdSalt::new("connection_caret");
            let mark = egui::Atom::custom(caret, vec2(CARET, CARET));
            let caret_only = width < PILL_FLOOR_W + CARET + ui.spacing().item_spacing.x;
            let b = if caret_only {
                egui::Button::new(mark)
            } else {
                egui::Button::new(RichText::new(&text).color(T.text)).truncate().right_text(mark)
            };
            let a = b.min_size(vec2(width, 0.0)).atom_ui(ui);
            if let Some(cr) = a.rect(caret) {
                crate::ui_kit::icons::paint(ui.painter(), cr, Icon::CaretDown, T.dim);
            }
            let r = a.response;
            if caret_only {
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &text));
            }
            ui.ctx().accesskit_node_builder(r.id, |n| n.set_has_popup(egui::accesskit::HasPopup::Menu));
            let r = ui_kit::tip(r, format!("{text}\nOpen for Disconnect"));
            egui::Popup::menu(&r).show(|ui| {
                ui.label(RichText::new(format!("Connected to {target}")).small().color(T.dim));
                if ui_kit::btn_sm(ui, "Disconnect", true).clicked() {
                    // Anything but a quiet idle machine asks first: a job, a
                    // jog, homing or a probe would be stopped.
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
                "A job is running. Disconnecting stops the machine and its spindle first, mid-cut, and ends the job.",
            ),
            Some((JobState::Paused, _)) => (
                "Disconnect from a paused job?",
                "A job is paused. Disconnecting stops the machine and its spindle first and ends the job: it cannot be resumed afterwards.",
            ),
            _ => (
                "Disconnect while the machine moves?",
                "The machine is not idle (jogging, homing or probing). Disconnecting stops the machine and its spindle first. Home it after the next connect if homing was stopped.",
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

    /// Rotary and agent warnings that are on now.
    fn chip_list(&self, m: &Option<MachineState>, status: &Option<Value>) -> Vec<Chip> {
        let cfg = self.cfg();
        let mut out = Vec::new();
        if let Some(m) = m.as_ref().filter(|_| cfg["rotary"]["enabled"].as_bool().unwrap_or(false)) {
            let port = if rotary::y_port_active(&cfg, m) { "Y port" } else { "A axis" };
            out.push(Chip { text: format!("Rotary on · {port}"), tip: "Rotary mode is on. Open the Rotary page", opens: ChipPage::Rotary });
        }
        let ask = status.as_ref().and_then(|s| s["policy"]["agent_confirm_motion"].as_bool()).unwrap_or(true);
        if !ask {
            out.push(Chip { text: "Agents may move".into(), tip: "Agents can move the machine without asking. Open Settings › Safety", opens: ChipPage::Safety });
        }
        out
    }

    /// The warning chips; each opens the page that changes it. Folded,
    /// one "N modes on" chip lists them in its menu.
    fn chips(&mut self, ui: &mut egui::Ui, chips: Vec<Chip>, fold: bool) {
        if !fold {
            for c in &chips {
                if ui_kit::tip(chip_btn(ui, &c.text, T.warn), c.tip).clicked() {
                    self.open_chip_page(c.opens);
                }
            }
            return;
        }
        let names: Vec<&str> = chips.iter().map(|c| c.text.as_str()).collect();
        let r = ui_kit::tip(chip_btn(ui, &fold_text(chips.len()), T.warn), format!("{}\nOpen for the pages that change them", names.join("\n")));
        egui::Popup::menu(&r).show(|ui| {
            for c in &chips {
                if ui_kit::tip(ui_kit::menu_item(ui, c.text.as_str(), true), c.tip).clicked() {
                    self.open_chip_page(c.opens);
                    ui.close();
                }
            }
        });
    }

    fn open_chip_page(&mut self, page: ChipPage) {
        self.panel_hidden = false;
        match page {
            ChipPage::Rotary => {
                self.switch_tab(Tab::Tools);
                self.tool_page = "Rotary";
            }
            ChipPage::Safety => {
                self.switch_tab(Tab::Settings);
                if self.tab == Tab::Settings {
                    self.settings_page = "Safety";
                }
            }
        }
    }

    fn home_button(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        // Homing clears the alarms it can clear (`gate::can_home`), so it
        // stays allowed in those (L-8).
        let g = gate::can_home(m);
        let needs_home = m.status.state == "Alarm" && g.allowed();
        let r = tone_btn(ui, "Home", if needs_home { Tone::Primary } else { Tone::Neutral }, g.allowed());
        if g.explain(r).clicked() {
            self.be.call("home", json!({}));
        }
        // Kept apart from the often-clicked connection pill: one click homes.
        ui.add_space(space::L);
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
    ///
    /// The cluster's right edge is at `right`, so its buttons sit in the
    /// same place in every state, whatever the state pill says (UX-M1).
    fn safety_overlay(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, id: &str, m: &Option<MachineState>, size: egui::Vec2, right: f32) {
        let row = ui.max_rect();
        let at = egui::pos2(right - cluster_w(size), row.center().y - size.y / 2.0);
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

    /// Hold ⇄ Resume, Stop job (only while a job is active; its slot is
    /// kept empty otherwise, so Hold never moves into it), a 16 px gap, then
    /// Stop now – the same order and places in every state and layout. In
    /// Shop floor each label has its key chord under it.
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
        let go_on = connected.map(|m| (m, self.go_on_shown(m)));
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
                let r = tone_btn_hint(ui, go_on_label(&go), k.as_deref(), Tone::Ok, g.allowed(), size);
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
        // At least `space::M` between Hold and Stop job: a slip must not
        // end the job.
        ui.add_space((space::M - gap).max(0.0));
        if let Some(m) = connected.filter(|m| gate::job_active(m)) {
            let stopping = m.job.state == JobState::Stopping;
            let r = tone_btn_hint(ui, "Stop job", k_stop.as_deref(), Tone::Danger, !stopping, size);
            let r = if stopping { ui_kit::tip(r, "The job is stopping") } else { r.on_hover_text("Stop the job and lift clear") };
            if r.clicked() {
                self.be.call("job_stop", json!({}));
            }
        } else {
            ui.allocate_exact_size(size, egui::Sense::hover());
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
        let (_, tone) = self.shown_state(m);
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

    /// The status bar. The right-hand group (agents mode, the rules that
    /// are off, the planner) is drawn first and keeps all the room it
    /// needs: it is safety information and is never covered. The readings
    /// on the left get the rest and give way in a set order
    /// (`readings_fit`).
    pub(super) fn status_bar(&mut self, ctx: &egui::Context, status: &Option<Value>, m: &Option<MachineState>) {
        let bar = self.rects.status_bar;
        egui::Area::new(Id::unique("status_bar")).fixed_pos(bar.min).order(Order::Middle).show(ctx, |ui| {
            egui::Frame::new().fill(T.bar).inner_margin(egui::Margin::symmetric(space::M as i8, space::XS as i8)).show(ui, |ui| {
                ui.set_width(bar.width() - 2.0 * space::M);
                ui.set_height(bar.height() - 2.0 * space::XS);
                ui.horizontal_centered(|ui| {
                    let Some(m) = m.as_ref() else {
                        ui.label(RichText::new(if self.daemon_ended() { "Not connected" } else { "Starting…" }).small().color(T.dim));
                        return;
                    };
                    let row = ui.max_rect();
                    let mut right = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(Layout::right_to_left(Align::Center)));
                    self.status_right(&mut right, status, m);
                    let left_end = (right.min_rect().left() - space::M).max(row.left());
                    let left_rect = Rect::from_min_max(row.min, egui::pos2(left_end, row.max.y));
                    let mut left = ui.new_child(egui::UiBuilder::new().max_rect(left_rect).layout(Layout::left_to_right(Align::Center)));
                    // Belt and braces: whatever the measure says, nothing on
                    // the left paints over the right group.
                    left.shrink_clip_rect(left_rect);
                    self.status_left(&mut left, m);
                });
            });
        });
    }

    /// The status bar's left side: the state, then the readings that fit.
    fn status_left(&self, ui: &mut egui::Ui, m: &MachineState) {
        // Disconnected, every reading is the last report: dim, and named so
        // for screen readers (UX-L10).
        let stale = m.connection.state != ConnState::Connected;
        let st = if stale { "Disconnected" } else { m.status.state.as_str() };
        // The dot takes the derived state's colour (the same as the pill
        // and the rail), so a paused job never shows a green dot next to an
        // amber pill.
        let (_, tone) = self.shown_of(m);
        let (r, _) = ui.allocate_exact_size(vec2(STATUS_DOT, STATUS_DOT), egui::Sense::hover());
        ui.painter().circle_filled(r.center(), STATUS_DOT / 2.0, ui_kit::tone_color(tone));
        status_caption(ui, "Controller");
        ui.label(RichText::new(st).small().color(T.text));
        let xyz = |p: [f64; 3]| format!("{:.3} {:.3} {:.3}", p[0], p[1], p[2]);
        // The last report before the link dropped is named so.
        let pos_caption = |name: &str| if stale { format!("{name} ({})", super::control::LAST_KNOWN.to_lowercase()) } else { name.to_string() };
        let work = (pos_caption("WPos"), xyz(m.status.wpos));
        let machine = (pos_caption("MPos"), xyz(m.status.mpos));
        let (feed, speed) = (format!("{:.0}", m.status.feed), format!("{:.0}", m.status.spindle_rpm));
        let gap = ui.spacing().item_spacing.x;
        let caption_w = |t: &str| text_w(ui, RichText::new(t).small(), egui::TextStyle::Small) + gap;
        let value_w = |t: &str| text_w(ui, RichText::new(t).text_style(ty::mono_small()), ty::mono_small()) + gap;
        let sep_w = STATUS_SEPARATOR + gap;
        let widths = ReadingWidths {
            work: sep_w + caption_w(&work.0) + value_w(&work.1),
            machine: sep_w + caption_w(&machine.0) + value_w(&machine.1),
            feed: sep_w + caption_w("F") + value_w(&feed) + caption_w("S") + value_w(&speed),
        };
        let shown = readings_fit(ui.available_width(), widths);
        let position = |ui: &mut egui::Ui, (caption, value): &(String, String), what: &str| {
            status_separator(ui);
            status_caption(ui, caption);
            status_reading(ui, stale, what, value);
        };
        // Work position first: it is what a person checks, and it stays when
        // the panel is hidden (B4) and when the bar is narrow.
        if shown >= Readings::Work {
            position(ui, &work, "work position");
        }
        if shown == Readings::All {
            position(ui, &machine, "machine position");
        }
        if shown >= Readings::WorkFeed {
            status_separator(ui);
            status_caption(ui, "F");
            status_reading(ui, stale, "feed", &feed);
            status_caption(ui, "S");
            status_reading(ui, stale, "spindle speed", &speed);
        }
        if let Some(modal) = m.modal.as_ref().filter(|_| shown == Readings::All) {
            let room = (ui.available_width() - STATUS_SEPARATOR - gap).min(MODAL_TEXT_W);
            if room > MODAL_MIN_W {
                status_separator(ui);
                ui.scope(|ui| {
                    ui.set_max_width(room);
                    let r = ui.add(egui::Label::new(RichText::new(modal).text_style(ty::mono_small()).color(if stale { T.dim } else { T.text })).truncate());
                    if stale {
                        let name = format!("Last known modal state {modal}");
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &name));
                    }
                });
            }
        }
    }

    /// The status bar's right-hand group, laid out right to left in `ui`:
    /// the agents mode, the protective rules that are off (a click opens
    /// Settings › Safety), the planner.
    fn status_right(&mut self, ui: &mut egui::Ui, status: &Option<Value>, m: &MachineState) {
        let stale = m.connection.state != ConnState::Connected;
        let ask = status.as_ref().map(|s| s["policy"]["agent_confirm_motion"].as_bool().unwrap_or(true)).unwrap_or(true);
        let (txt, c) = if ask { ("Agents ask before moving", T.text) } else { ("Agents move without asking", T.warn) };
        ui.label(RichText::new(txt).small().color(c));
        let (r, _) = ui.allocate_exact_size(vec2(STATUS_ICON, STATUS_ICON), egui::Sense::hover());
        crate::ui_kit::icons::paint(ui.painter(), r, Icon::Shield, c);
        let off = super::rules_off(status.as_ref().map(|s| &s["policy"]).filter(|_| !stale), &self.cfg());
        if !off.is_empty() {
            status_separator(ui);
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
            status_separator(ui);
            status_reading(ui, stale, "planner", &format!("{free} free · RX {size}"));
            status_caption(ui, "Planner");
        }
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
                    let right = ui.max_rect().right();
                    right_group(ui, &mut w, |ui| self.safety_overlay(ctx, ui, "action_safety", m, size, right));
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
                ui_kit::form_row_with(ui, "Address", |ui, l| {
                    ui.add(egui::TextEdit::singleline(&mut self.tcp).desired_width(ui.available_width()).hint_text("host:port")).labelled_by(l);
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
                    if ui_kit::menu_option(ui, self.port == name, name.as_str()).on_hover_text(p["description"].as_str().unwrap_or("")).clicked() {
                        self.port = name;
                    }
                }
                if !other.is_empty() {
                    ui.separator();
                    ui.label(RichText::new("Other ports").small().color(T.dim));
                    for p in &other {
                        let name = p["port"].as_str().unwrap_or("").to_string();
                        if ui_kit::menu_option(ui, self.port == name, RichText::new(&name).color(T.dim)).on_hover_text(p["description"].as_str().unwrap_or("")).clicked() {
                            self.port = name;
                        }
                    }
                }
            });
            if ui_kit::btn_sm(ui, "Refresh", true).on_hover_text("Look for ports again").clicked() {
                self.be.fetch("ports", "ports_list", json!({}));
            }
            egui::ComboBox::from_label("Baud").selected_text(self.baud.to_string()).width(80.0).show_ui(ui, |ui| {
                for b in [9600, 57600, 115200, 230400, 250000] {
                    if ui_kit::menu_option(ui, self.baud == b, b.to_string()).clicked() {
                        self.baud = b;
                    }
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
    /// start it by hand, and Retry. After it has ended: that the stop buttons
    /// do not work now.
    pub(super) fn daemon_card(&mut self, ctx: &egui::Context) {
        let Some(err) = self.be.shared.lock().unwrap().daemon_error.clone() else { return };
        let ended = self.daemon_ended();
        let title = if ended { "The xsender daemon has ended" } else { "Waiting for the xsender daemon" };
        let frame = theme::card_frame().shadow(elevation::e3()).inner_margin(egui::Margin::same(space::L as i8));
        egui::Area::new(Id::unique("daemon")).anchor(Align2::CENTER_CENTER, egui::Vec2::ZERO).order(Order::Foreground).accessible_name("Daemon status").show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_max_width(DAEMON_CARD_W);
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new());
                    let t = ui.label(RichText::new(title).text_style(ty::heading()));
                    ui_kit::a11y::heading_named(&t, 2, title);
                });
                ui.label(if ended { &err } else { "The window talks to the machine through a background service, the daemon. xsender starts it by itself; if it does not come up, start it in a terminal:" });
                ui.label(RichText::new(DAEMON_CMD).monospace().color(T.text));
                ui.horizontal(|ui| {
                    if ui_kit::btn_sm(ui, "Copy command", true).clicked() {
                        ui.ctx().copy_text(DAEMON_CMD.to_string());
                    }
                    if tone_btn(ui, "Retry", Tone::Primary, true).clicked() {
                        self.be.retry_daemon();
                    }
                });
                if !ended {
                    ui.label(RichText::new(err).small().color(T.dim));
                }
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
        // At a tool change the card's steps sit in the view: the overlay
        // would cover them (UX-M9); the top bar keeps Hold and Stop job.
        let Some(m) = m.as_ref().filter(|m| self.big_progress && matches!(m.job.state, JobState::Running | JobState::Paused) && !self.tc_steps_shown(m)) else { return };
        let (left, right) = self.view_column();
        let at = egui::pos2((left + right) / 2.0, self.rects.view.center().y);
        let frame = theme::card_frame().shadow(elevation::e2()).inner_margin(egui::Margin::same(space::L as i8));
        egui::Area::new(Id::unique("distance")).fixed_pos(at).pivot(Align2::CENTER_CENTER).order(Order::Middle).accessible_name("Distance view").show(ctx, |ui| {
            let r = frame.show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    let total = m.job.total_lines.max(1);
                    let f = m.job.current_line.min(total) as f32 / total as f32;
                    let rem = m.job.remaining_seconds.map(fmt_time).unwrap_or_else(|| "–".into());
                    ui.label(RichText::new(format!("{:.0}%", f * 100.0)).text_style(ty::display()).family(ty::mono_semibold()).color(T.accent));
                    ui.label(RichText::new(format!("{} left · {} run", rem, fmt_time(m.job.elapsed_seconds))).text_style(ty::title()));
                    ui.add_space(space::S);
                    ui.horizontal(|ui| {
                        let size = vec2(metrics::current().safety_btn.x, DISTANCE_BTN_H);
                        // The same go-on as the top bar: Resume after a
                        // pause or a feed hold, Continue at a tool change.
                        match self.go_on_shown(m) {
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
                    if let GoOn::Skip { line, .. } = self.go_on(m).filter_skip(self.skip_ask) {
                        ui.add_space(space::S);
                        ui.label(RichText::new(format!("Skip line {line}? The next moves run without it.")).color(T.warn));
                        ui.horizontal(|ui| {
                            if tone_btn(ui, "Yes, skip it", Tone::Warn, true).clicked() {
                                self.skip_line(m);
                            }
                            if ui_kit::btn_sm(ui, "Cancel", true).clicked() {
                                self.skip_ask = None;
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
        let (label, _) = self.shown_state(m);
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

/// Which readings the status bar's left side shows, in the order they give
/// way: MPos goes first, then F and S; the work position goes last (B4).
/// (The modal-state line shows only with `All`, in the room left over.)
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Readings {
    /// Only the state.
    StateOnly,
    /// The state and the work position.
    Work,
    /// The state, the work position, feed and spindle speed.
    WorkFeed,
    /// Everything, the machine position too.
    All,
}

/// Widths of the status bar's reading groups, each with its separator and
/// gaps.
#[derive(Clone, Copy, Debug)]
struct ReadingWidths {
    work: f32,
    machine: f32,
    feed: f32,
}

/// The most readings that fit in `room`, dropping them in `Readings` order.
fn readings_fit(room: f32, w: ReadingWidths) -> Readings {
    if w.work + w.machine + w.feed <= room {
        Readings::All
    } else if w.work + w.feed <= room {
        Readings::WorkFeed
    } else if w.work <= room {
        Readings::Work
    } else {
        Readings::StateOnly
    }
}

fn status_separator(ui: &mut egui::Ui) {
    ui.add(egui::Separator::default().spacing(STATUS_SEPARATOR));
}

fn status_caption(ui: &mut egui::Ui, t: &str) {
    ui.label(RichText::new(t).small().color(T.dim));
}

/// A live number in the status bar. `stale` (no link): dim, and named
/// "Last known {what} {t}" for screen readers (UX-L10).
fn status_reading(ui: &mut egui::Ui, stale: bool, what: &str, t: &str) {
    let r = ui.label(RichText::new(t).text_style(ty::mono_small()).color(if stale { T.dim } else { T.text }));
    if stale {
        let name = format!("Last known {what} {t}");
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &name));
    }
}

/// A state's words before " – " ("Check mode – nothing moves" → "Check
/// mode"), for the compact top bar.
fn compact_word(word: &str) -> &str {
    word.split(" – ").next().unwrap_or(word)
}

/// The go-on button's words: "Continue job" at a tool change, "Skip line…"
/// after a rejected line (it asks first, C4), else "Resume".
fn go_on_label(go: &GoOn) -> &'static str {
    match go {
        GoOn::ToolChange(_) => "Continue job",
        GoOn::Skip { .. } => "Skip line…",
        GoOn::Job(_) | GoOn::Cycle(_) | GoOn::Nothing => "Resume",
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    const W: ReadingWidths = ReadingWidths { work: 200.0, machine: 230.0, feed: 100.0 };

    #[test]
    fn readings_fit_drops_machine_then_feed_then_work() {
        assert_eq!(readings_fit(530.0, W), Readings::All, "an exact fit keeps everything");
        assert_eq!(readings_fit(529.9, W), Readings::WorkFeed, "MPos goes first");
        assert_eq!(readings_fit(300.0, W), Readings::WorkFeed);
        assert_eq!(readings_fit(299.9, W), Readings::Work, "then F and S");
        assert_eq!(readings_fit(200.0, W), Readings::Work);
        assert_eq!(readings_fit(199.9, W), Readings::StateOnly, "the work position goes last");
        assert_eq!(readings_fit(0.0, W), Readings::StateOnly);
        assert_eq!(readings_fit(-10.0, W), Readings::StateOnly, "no room at all");
    }
}
