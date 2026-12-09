//! Control tab: position read-out (DRO), zeroing, go-to, homing, and the
//! hold-to-jog timer shared with the keyboard. The jog pad and the overrides
//! are in `jog.rs`, spindle and coolant in `spindle.rs`.

use crate::ui_kit::{self, icons::{self, Icon}, Choice, Confirm};
use crate::viewport::Preview;
use super::gate::{self, Gate};
use super::App;
use crate::theme::{self, layout as metrics, radius, section, space, ty, Density, Tone, T};
use egui::text::LayoutJob;
use egui::{pos2, vec2, Color32, FontId, Rect, Response, RichText, Sense, Stroke, StrokeKind, TextFormat, Ui, Vec2};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use xsender_core::state::{ConnState, JobState, MachineState};

/// Where a jog hold comes from: the pointer on a jog key (its rect), or a
/// held key.
pub(super) enum HoldSource {
    Pointer(Rect),
    Key(egui::Key),
}

pub(super) struct JogHold {
    pub dirs: [f64; 4],
    pub since: Instant,
    pub continuous: bool,
    pub last_keepalive: Instant,
    pub source: HoldSource,
}

/// The DRO value being typed.
pub(super) struct DroEdit {
    pub row: usize,
    pub text: String,
    /// Focus was asked for once; after that a lost focus cancels.
    pub focused: bool,
    /// The last Enter found no number.
    pub error: bool,
}

/// What it takes to put a work zero back after a zero, a typed position or
/// a probe: the work offset (WCO) from before the change and the context it
/// belongs to. Undo restores that offset – `set_position` with the current
/// machine position minus the old offset – so it is right wherever the
/// machine is now. It is dropped (see `still_valid`) as soon as the context
/// changes: another job state, offset (G54…), connection, or a move.
#[derive(Clone, Debug)]
pub(super) struct ZeroUndo {
    /// Changed axes (0–2; `set_position` has no A).
    pub axes: Vec<usize>,
    /// Work offset before the change.
    pub wco_old: [f64; 3],
    /// Offset the change sets on `axes`, when known up front (a probe sets
    /// it from the touch point, so it is `None` there).
    pub wco_new: Option<[f64; 3]>,
    /// Active work offset (G54…) at the change.
    pub wcs: Option<String>,
    pub job: JobState,
    pub target: Option<xsender_core::Target>,
    /// Machine position once the change settled; `None` while a probe still
    /// moves.
    pub mpos: Option<[f64; 3]>,
}

/// Positions and offsets closer than this count as the same (the
/// controller reports three decimals).
const SAME_POS: f64 = 0.002;

impl ZeroUndo {
    pub(super) fn new(m: &MachineState, axes: Vec<usize>, wco_new: Option<[f64; 3]>, settled: bool) -> ZeroUndo {
        ZeroUndo {
            axes: axes.into_iter().filter(|i| *i < 3).collect(),
            wco_old: m.status.wco,
            wco_new,
            wcs: xsender_core::service::active_wcs(m),
            job: m.job.state,
            target: m.connection.target.clone(),
            mpos: settled.then_some(m.status.mpos),
        }
    }

    /// Takes the machine position and the work offset as settled (a probe
    /// that has finished). From then on any other offset change – a zero
    /// from another client, a console `G10`/`G92`, a macro – makes the undo
    /// invalid, so it cannot wipe that newer zero.
    pub(super) fn settle(&mut self, m: &MachineState) {
        if self.mpos.is_none() {
            self.mpos = Some(m.status.mpos);
            self.wco_new.get_or_insert(m.status.wco);
        }
    }

    /// The undo still means what it meant when it was offered: same
    /// connection, job state and work offset; no move since the change
    /// settled; and each changed axis shows the old offset or the one the
    /// change set (nobody else re-zeroed it).
    pub(super) fn still_valid(&self, m: &MachineState) -> bool {
        let same = |a: f64, b: f64| (a - b).abs() <= SAME_POS;
        let moving = matches!(m.status.state.split(':').next().unwrap_or(""), "Run" | "Jog" | "Home");
        m.connection.state == ConnState::Connected
            && m.connection.target == self.target
            && m.job.state == self.job
            && xsender_core::service::active_wcs(m) == self.wcs
            && self.mpos.is_none_or(|p| !moving && (0..3).all(|i| same(m.status.mpos[i], p[i])))
            && self.axes.iter().all(|&i| same(m.status.wco[i], self.wco_old[i]) || self.wco_new.is_none_or(|n| same(m.status.wco[i], n[i])))
    }

    /// `set_position` arguments (mm) that put the old offset back: for each
    /// axis, the work position the machine would read now with the old
    /// offset.
    pub(super) fn restore_args(&self, m: &MachineState) -> Value {
        let mut a = json!({});
        // Rounded to 0.1 µm, far below what the controller resolves, so the
        // subtraction leaves no float noise in the G-code.
        let round = |v: f64| (v * 1e4).round() / 1e4;
        for &i in &self.axes {
            a[AXES[i].to_lowercase()] = json!(round(m.status.mpos[i] - self.wco_old[i]));
        }
        a
    }

    /// The changed axes as letters ("XZ").
    pub(super) fn axis_letters(&self) -> String {
        self.axes.iter().map(|i| AXES[*i]).collect()
    }
}

/// An undo toast and the zero change it takes back.
pub(super) struct PendingUndo {
    pub toast: ui_kit::UndoToast,
    pub zero: ZeroUndo,
}

/// Slot prefix for the controller's parser state, asked for right before
/// a `set_position`; each request has its own slot (`UNITS_SLOT:n`), so a
/// late answer to an earlier request is never read for a newer one.
const UNITS_SLOT: &str = "set_position_units";
/// Numbers the requests' slots.
static UNITS_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// How long a `set_position` waits for the controller's units.
const UNITS_WAIT: Duration = Duration::from_secs(3);
const MM_PER_INCH: f64 = 25.4;
/// Said when the controller's units could not be read.
pub(super) const UNITS_UNKNOWN: &str = "The controller did not report its units (G20 or G21), so the position was not changed. Try again.";
/// Said when the machine went away while its units were asked for.
pub(super) const SET_POS_OFFLINE: &str = "Not connected, so the position was not changed.";
/// Said when a newer position change replaces one still waiting.
pub(super) const SET_POS_REPLACED: &str = "The earlier position change was not sent: the newer one replaces it.";
/// Why a typed A value is refused: the daemon's `set_position` knows only
/// X, Y and Z.
pub(super) const TYPED_A_OFF: &str = "A cannot be set to a typed value yet – use Set 0 for A";
/// Why Z cannot be typed at a tool change.
pub(super) const TYPED_Z_AT_TOOL_CHANGE: &str = "A typed Z does not count at a tool change – use Set 0 Z or the tool-change card";

/// What a waiting `set_position` sets.
pub(super) enum SetPos {
    /// A typed DRO value: the row and its value in mm (degrees for A).
    Typed { row: usize, value_mm: f64 },
    /// Undo of a zero change or a probe.
    Undo(ZeroUndo),
}

/// A `set_position` waiting for the controller's units. `G10 L20` reads its
/// numbers in the controller's current units (G20 inches or G21 mm) while
/// the window works in mm, and the last known parser state can be stale
/// (an inch program switches units without a report), so the units are
/// asked for (`$G`) right before the values are sent.
pub(super) struct PendingSetPos {
    what: SetPos,
    asked: Instant,
    /// Where this request's `$G` answer lands.
    slot: String,
}

/// The units in a `$G` reply (`console_send`): `Some(true)` for G20
/// (inches), `Some(false)` for G21 (mm), `None` when the reply holds no
/// parser state.
pub(super) fn reply_inch(reply: &Value) -> Option<bool> {
    let lines = reply["reply"].as_array()?;
    lines.iter().filter_map(Value::as_str).find_map(|l| {
        let body = l.trim().strip_prefix('[')?.strip_suffix(']')?;
        let words: Vec<&str> = body.strip_prefix("GC:").unwrap_or(body).split_whitespace().collect();
        if words.contains(&"G20") {
            Some(true)
        } else if words.contains(&"G21") {
            Some(false)
        } else {
            None
        }
    })
}

/// `set_position` arguments (mm) in the controller's units.
pub(super) fn in_controller_units(mut args: Value, inch: bool) -> Value {
    if inch && let Some(o) = args.as_object_mut() {
        for v in o.values_mut() {
            if let Some(mm) = v.as_f64() {
                *v = json!((mm / MM_PER_INCH * 1e6).round() / 1e6);
            }
        }
    }
    args
}

/// Whether zero may change on every axis in `axes` ("" = X, Y and Z, as
/// the daemon reads `zero` without axes); the first closed gate says why.
pub(super) fn zero_gate(m: &MachineState, axes: &str) -> Gate {
    let axes = if axes.is_empty() { "XYZ" } else { axes };
    axes.chars().map(|c| gate::can_set_zero_axis(m, &c.to_string())).find(|g| !g.allowed()).unwrap_or_else(Gate::open)
}

impl App {
    /// `zero_gate`, and at a tool change no helper step still being sent
    /// (its commands could mix with the zero's, M-1) and Z only once the
    /// tool was changed (`tc_z_gate`, code H1). Every zero, typed value and
    /// undo asks here.
    pub(super) fn zero_gate_now(&self, m: &MachineState, axes: &str) -> Gate {
        let g = zero_gate(m, axes);
        if !g.allowed() {
            return g;
        }
        let g = self.tc_probe_or_zero_gate(m);
        if !g.allowed() || !(axes.is_empty() || axes.contains('Z')) {
            return g;
        }
        self.tc_z_gate(m)
    }

    /// Whether a typed value may be set on `axis`: as `zero_gate_now`, but
    /// never Z at a tool change – the helper cannot count a typed Z as Set
    /// Z for the new tool (code M2, UX L-1).
    fn typed_gate(&self, m: &MachineState, axis: &str) -> Gate {
        let g = self.zero_gate_now(m, axis);
        if g.allowed() && axis == "Z" && gate::tool_change_pause(m) {
            return Gate::closed(TYPED_Z_AT_TOOL_CHANGE);
        }
        g
    }
}

pub(super) const AXES: [&str; 4] = ["X", "Y", "Z", "A"];
/// Name of the Y row and keys while a rotary on the Y port is on.
pub(super) const Y_PORT_A: &str = "A (Y port)";
/// How long a DRO row stays highlighted after its value was changed.
const FLASH_SECS: f32 = 1.2;
/// Integer digits the DRO always shows; the leading zeros are dimmed.
const DRO_INT_DIGITS: usize = 3;
/// DRO columns: axis letter, machine value, the Set 0 button.
const DRO_LETTER_W: f32 = 18.0;
const DRO_MACHINE_W: f32 = 66.0;
/// Widest work-value column: fits −000.0000 at `ty::DRO`. In a wide window
/// the row packs left instead of pushing the value far from its letter.
const DRO_VALUE_MAX_W: f32 = 200.0;
/// Width of the state-colour edge on the DRO block.
const DRO_EDGE_W: f32 = 3.0;
/// Go to fields.
const GOTO_FIELD_W: f32 = 70.0;
/// Width of the Zero all button (its height is Set 0's).
const ZERO_ALL_W: f32 = 96.0;
/// Width of a machine-corner button in the 2×2 corner grid.
const CORNER_W: f32 = 104.0;
/// Width of the work offset picker.
const WCS_COMBO_W: f32 = 78.0;
/// Icon size inside buttons.
const BTN_ICON: f32 = 14.0;

/// Width of the work-value column in a row whose space after the axis
/// letter is `avail`: what is left after the machine value and Set 0,
/// capped so the value stays next to its letter.
/// Opacity of a stale DRO's padding zeros (on `dim`), so they stay a step
/// quieter than its digits.
const STALE_PAD_ALPHA: f32 = 0.55;
/// Badge and accessible-name words for positions read before the link
/// dropped.
pub(super) const LAST_KNOWN: &str = "Last known";

fn dro_value_w(avail: f32, gap: f32, cap: f32) -> f32 {
    (avail - DRO_MACHINE_W - set0_size().x - 2.0 * gap).clamp(60.0, cap)
}

/// "Set 0" button size for the density: a zero action, so never below the
/// motion floor (32 / 44).
fn set0_size() -> Vec2 {
    metrics::current().set0
}

/// What the Control tab shows under the DRO, in order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Block {
    Overrides,
    Jog,
    /// Go to, Park, corners and Home.
    Motion,
}

/// The Control tab's order. While a job is being sent the overrides come
/// first (the control a running job needs); in Shop floor and the stacked
/// layout the jog pad comes before Go to, so it is in view without
/// scrolling. Shop floor keeps the jog pad first even during a job.
pub(super) fn control_blocks(job_active: bool, shop_floor: bool, narrow: bool) -> Vec<Block> {
    let mut v = vec![];
    if job_active && !shop_floor {
        v.push(Block::Overrides);
    }
    if shop_floor || narrow {
        v.push(Block::Jog);
        if !v.contains(&Block::Overrides) {
            v.push(Block::Overrides);
        }
    }
    v.push(Block::Motion);
    for b in [Block::Jog, Block::Overrides] {
        if !v.contains(&b) {
            v.push(b);
        }
    }
    v
}

/// A position for a toast: display units, the DRO's decimals and a real
/// minus sign.
fn fmt_pos(mm: f64, unit: f64, dec: usize) -> String {
    format!("{:.*}", dec, mm / unit).replace('-', "−")
}

/// Reads a typed number: point or comma decimals, a typographic minus is a
/// minus. Empty text is `Ok(None)`; anything else that is not a finite
/// number is `Err`.
pub(super) fn parse_num(s: &str) -> Result<Option<f64>, ()> {
    let t = s.trim().replace(',', ".").replace('−', "-");
    if t.is_empty() {
        return Ok(None);
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite()).map(Some).ok_or(())
}

/// The DRO number as a layout job: sign, the integer part padded to three
/// digits with the padding zeros dimmed, then the decimals. A `stale` value
/// (the last known position while disconnected) is dimmed as a whole.
fn dro_job(v: f64, dec: usize, font: FontId, stale: bool) -> LayoutJob {
    let s = format!("{:.*}", dec, v.abs());
    let negative = v < 0.0 && s.chars().any(|c| c.is_ascii_digit() && c != '0');
    let int_len = s.find('.').unwrap_or(s.len());
    let pad = DRO_INT_DIGITS.saturating_sub(int_len);
    let mut job = LayoutJob::default();
    let fmt = |c: Color32| TextFormat { font_id: font.clone(), color: c, ..Default::default() };
    let (digits, padding) = if stale { (T.dim, T.dim.gamma_multiply(STALE_PAD_ALPHA)) } else { (T.text, T.dim) };
    job.append(if negative { "−" } else { " " }, 0.0, fmt(digits));
    job.append(&"0".repeat(pad), 0.0, fmt(padding));
    job.append(&s, 0.0, fmt(digits));
    job
}

/// A neutral button at the density's control height that is enabled by
/// `g` and shows its reason when not.
pub(super) fn gated_btn(ui: &mut egui::Ui, text: &str, g: &Gate) -> egui::Response {
    let r = ui_kit::btn_h(ui, text, g.allowed(), metrics::current().control_h);
    g.explain(r)
}

/// An outline button in `color` (accent for Set 0, red for Stop jog), with an
/// optional icon before the text, a fixed size and an accessible `name`.
/// Disabled, it is `ui_kit::disabled_look`.
pub(super) fn outline_btn(ui: &mut Ui, icon: Option<Icon>, text: &str, name: &str, color: Color32, size: Vec2, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(size, sense);
    if ui.is_rect_visible(rect) {
        let fg = if enabled { color } else { ui_kit::disabled_look().1 };
        let fill = match (r.is_pointer_button_down_on(), r.hovered()) {
            (true, _) => T.pressed,
            (false, true) => T.hover,
            _ => Color32::TRANSPARENT,
        };
        let p = ui.painter();
        if enabled {
            p.rect(rect, radius::SM, fill, Stroke::new(1.5, color), StrokeKind::Inside);
        } else {
            ui_kit::disabled_edge(p, rect);
        }
        let font = egui::TextStyle::Button.resolve(ui.style());
        let galley = p.layout_no_wrap(text.to_string(), font, fg);
        let icon_w = if icon.is_some() { BTN_ICON + space::XS } else { 0.0 };
        let x0 = rect.center().x - (icon_w + galley.size().x) / 2.0;
        if let Some(i) = icon {
            icons::paint(p, Rect::from_center_size(pos2(x0 + BTN_ICON / 2.0, rect.center().y), vec2(BTN_ICON, BTN_ICON)), i, fg);
        }
        p.galley(pos2(x0 + icon_w, rect.center().y - galley.size().y / 2.0), galley, fg);
    }
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    r
}

/// A neutral button with an icon before its text and an accessible name
/// (the motion row: Go to X0, Park, Home X).
pub(super) fn icon_text_btn(ui: &mut Ui, icon: Icon, text: &str, name: &str, enabled: bool) -> Response {
    icon_text_btn_w(ui, icon, text, name, enabled, 0.0)
}

/// `icon_text_btn` at least `w` wide, icon and text centred together (the
/// machine corners, VD-16).
pub(super) fn icon_text_btn_w(ui: &mut Ui, icon: Icon, text: &str, name: &str, enabled: bool, w: f32) -> Response {
    let id = egui::IdSalt::new(("icon_text_btn", icon_key(icon)));
    let label = if enabled { RichText::new(text) } else { RichText::new(text).color(T.dim) };
    // The icon's atom carries the gap after it, so the growing atoms that
    // centre the pair add no gaps of their own.
    let atoms = (egui::Atom::grow(), egui::Atom::custom(id, vec2(BTN_ICON + space::XS, BTN_ICON)), label, egui::Atom::grow());
    let r = ui
        .scope(|ui| {
            // The shared disabled look instead of egui's fade.
            ui.visuals_mut().disabled_alpha = 1.0;
            ui.add_enabled_ui(enabled, |ui| {
                let mut b = egui::Button::new(atoms).gap(0.0).min_size(vec2(w, metrics::current().motion_h));
                if !enabled {
                    b = b.fill(ui_kit::disabled_look().0).stroke(Stroke::NONE);
                }
                let r = b.atom_ui(ui);
                if let Some(rect) = r.rect(id) {
                    let c = if enabled { T.text } else { T.dim };
                    icons::paint(ui.painter(), Rect::from_min_size(rect.min, vec2(BTN_ICON, BTN_ICON)), icon, c);
                }
                if !enabled {
                    ui_kit::disabled_edge(ui.painter(), r.response.rect);
                }
                r.response
            })
            .inner
        })
        .inner;
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    r
}

/// A stable key for an icon (atom ids must be unique per button kind).
fn icon_key(icon: Icon) -> u8 {
    match icon {
        Icon::Target => 1,
        Icon::Home => 2,
        Icon::Crosshair => 3,
        Icon::Bookmark => 4,
        _ => 0,
    }
}

/// Lays `add` out at the right end of the row: last frame's width becomes a
/// spacer, so the row keeps the left-to-right order (and Tab order) of what
/// it shows.
pub(super) fn right_aligned(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    let key = egui::Id::unique(("right_aligned", id));
    let last: f32 = ui.ctx().data(|d| d.get_temp(key)).unwrap_or(0.0);
    ui.add_space((ui.available_width() - last).max(0.0));
    let start = ui.cursor().min.x;
    add(ui);
    let w = (ui.cursor().min.x - start - ui.spacing().item_spacing.x).max(0.0);
    ui.ctx().data_mut(|d| d.insert_temp(key, w));
}

/// "X", "X and Y", "X, Y and Z".
fn and_list(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The parsed Go to fields: each axis is a value (display units), empty, or
/// not a number.
fn goto_fields(vals: &[String; 3]) -> [Result<Option<f64>, ()>; 3] {
    std::array::from_fn(|i| parse_num(&vals[i]))
}

impl App {
    /// xsender settings as the daemon last reported them, read once at the
    /// start of the frame: the many calls in a frame share one copy instead
    /// of cloning the whole settings each time.
    pub(super) fn cfg(&self) -> std::sync::Arc<Value> {
        self.frame_cfg.clone()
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

    /// What DRO row `i` is called: the axis letter, or "A (Y port)" for the
    /// Y row while a Y-port rotary is on.
    pub(super) fn axis_label(&self, m: &MachineState, i: usize) -> &'static str {
        if i == 1 && super::rotary::y_port_active(&self.cfg(), m) { Y_PORT_A } else { AXES[i] }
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
    /// kept alive until release. A pointer hold ends when the pointer leaves
    /// its key, and every hold ends when the window loses focus; a press that
    /// ends that way is not a step. Jogging is checked again before anything
    /// is sent: a state change during the hold delay (a job starts, an
    /// alarm) ends the hold without a move.
    pub(super) fn jog_tick(&mut self, ctx: &egui::Context) {
        let delay = Duration::from_millis(self.cfg()["jog_hold_ms"].as_u64().unwrap_or(250));
        let feed = self.jog_feed;
        let be = self.be.clone();
        self.jog_released = false;
        let allowed = self.frame_machine.as_ref().is_some_and(|m| gate::can_jog(m).allowed());
        let Some(h) = self.jog_hold.as_mut() else { return };
        let (down, inside) = ctx.input(|i| {
            if !i.focused {
                return (false, false);
            }
            match h.source {
                HoldSource::Pointer(rect) => (i.pointer.primary_down(), i.pointer.latest_pos().is_some_and(|p| rect.expand(1.0).contains(p))),
                HoldSource::Key(k) => (i.key_down(k), true),
            }
        });
        if down && inside && allowed {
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
            let Some(h) = self.jog_hold.take() else { return };
            // The key's own click this frame must not step again.
            self.jog_released = true;
            if h.continuous {
                self.be.call("jog_stop", json!({}));
            } else if inside && !down && allowed {
                // Released on the key before the hold delay: one step.
                self.jog_step(h.dirs);
            }
        }
    }

    /// "X+", "X− Y+", "Z−" for a set of jog directions.
    pub(super) fn dir_text(dirs: [f64; 4]) -> String {
        let parts: Vec<String> = ["X", "Y", "Z", "A"]
            .iter()
            .zip(dirs)
            .filter(|(_, d)| *d != 0.0)
            .map(|(ax, d)| format!("{ax}{}", if d > 0.0 { "+" } else { "−" }))
            .collect();
        parts.join(" ")
    }

    /// "Jogging X+" while a continuous jog runs from this window, for the
    /// state pill.
    pub(super) fn jog_pill(&self) -> Option<String> {
        self.jog_hold.as_ref().filter(|h| h.continuous).map(|h| format!("Jogging {}", Self::dir_text(h.dirs)))
    }

    /// Zeroes one axis (or all with `None`) from a button or a key. Refused
    /// with the reason when zero may not change now. "Zero all" always asks
    /// first – at a tool change it is "Zero Z", since only Z may change
    /// there; one axis asks when the "confirm zero" option is on.
    pub(super) fn zero_request(&mut self, m: &MachineState, axes: Option<&str>) {
        let (axes, always_ask) = match axes {
            None if gate::tool_change_pause(m) => ("Z", true),
            None => ("", true),
            Some(a) => (a, false),
        };
        let g = self.zero_gate_now(m, axes);
        if !g.allowed() {
            self.be.shared.lock().unwrap().toast(g.reason(), true);
            return;
        }
        if always_ask || self.cfg()["confirm_zero"].as_bool().unwrap_or(false) {
            self.confirm_zero = Some(axes.to_string());
        } else {
            self.apply_zero(m, axes);
        }
    }

    /// DRO rows and their current work position (mm, or degrees for A).
    fn dro_values(&self, m: &MachineState) -> Vec<(usize, f64)> {
        let cfg = self.cfg();
        // A rotary on the Y port is the Y row; a real A axis gets its own row.
        let n = if Self::has_a(m) && !super::rotary::y_port_active(&cfg, m) { 4 } else { 3 };
        (0..n).map(|i| (i, if i == 3 { super::rotary::current_a(&cfg, m) } else { m.status.wpos[i] })).collect()
    }

    /// Sends `zero` for `axes` ("" = X, Y and Z, as the daemon reads it),
    /// offers to undo it and flashes the changed rows. At a tool change Z
    /// is zeroed through the helper (`zero_here`, the same `G10 L20 P0 Z0`),
    /// so the card ticks its Set Z step (UX N-M2) – with no Undo, which
    /// would bring the old tool's Z back while the step stays ticked (code
    /// H2).
    fn apply_zero(&mut self, m: &MachineState, axes: &str) {
        if !self.zero_gate_now(m, axes).allowed() {
            return;
        }
        // `zero` without axes zeroes X, Y and Z, never A.
        let rows: Vec<(usize, f64)> = self.dro_values(m).into_iter().filter(|(i, _)| if axes.is_empty() { *i < 3 } else { axes.contains(AXES[*i]) }).collect();
        if gate::tool_change_pause(m) && axes == "Z" {
            self.tc_zero_here();
            self.flash_rows(vec![2]);
            return;
        }
        self.offsets_changed_here();
        self.be.call("zero", if axes.is_empty() { json!({}) } else { json!({ "axes": axes }) });
        let was: Vec<(usize, f64)> = rows.iter().copied().filter(|(i, _)| *i < 3).collect();
        // Zeroing makes the work position 0 here: the new offset is the
        // machine position.
        let mut wco_new = m.status.wco;
        for (i, _) in &was {
            wco_new[*i] = m.status.mpos[*i];
        }
        self.offer_position_undo(m, &was, wco_new, "zeroed");
        if rows.iter().any(|(i, _)| *i == 3) {
            self.be.shared.lock().unwrap().toast("A zeroed. A zero cannot be undone.", false);
        }
        self.flash_rows(rows.iter().map(|(i, _)| *i).collect());
    }

    /// Offers "X zeroed (was −12.400) · Undo"; Undo restores the work offset
    /// from before (see `ZeroUndo`). `set_position` only knows X, Y and Z, so
    /// an A change has no undo.
    pub(super) fn offer_position_undo(&mut self, m: &MachineState, was: &[(usize, f64)], wco_new: [f64; 3], what: &str) {
        if was.is_empty() {
            return;
        }
        let dec = self.cfg()["dro_decimals"].as_u64().unwrap_or(3).clamp(1, 4) as usize;
        let unit = self.unit();
        let names: Vec<&str> = was.iter().map(|(i, _)| AXES[*i]).collect();
        let olds: Vec<String> = was.iter().map(|(_, v)| fmt_pos(*v, unit, dec)).collect();
        let zero = ZeroUndo::new(m, was.iter().map(|(i, _)| *i).collect(), Some(wco_new), true);
        let toast = ui_kit::UndoToast::new(format!("{} {what} (was {})", and_list(&names), olds.join(", ")));
        self.undo.push(PendingUndo { toast, zero });
    }

    /// A zero or offset change made from this window: an earlier probe's
    /// Undo no longer knows which offset to restore, so it is dropped.
    pub(super) fn offsets_changed_here(&mut self) {
        if let Some(p) = self.probe_before.as_mut() {
            p.undo = None;
        }
    }

    /// Drops the undo offers whose context changed (see
    /// `ZeroUndo::still_valid`), and settles a finished probe's. Runs every
    /// frame.
    pub(super) fn track_undo(&mut self, m: &Option<MachineState>) {
        self.undo.retain(|u| m.as_ref().is_some_and(|m| u.zero.still_valid(m)));
        // The probe moves; its position counts once it has answered and a
        // newer status report than the one at the answer says Idle (a
        // report from the same moment may still show the old position).
        let answered = self.be.shared.lock().unwrap().slots.get(super::probe::PROBE_SEQ).and_then(Value::as_u64);
        if let (Some(p), Some(m)) = (self.probe_before.as_mut(), m.as_ref()) {
            if let Some(z) = p.undo.as_mut()
                && answered.is_some_and(|seq| m.status.seq > seq) && m.status.state == "Idle"
            {
                z.settle(m);
            }
            if p.undo.as_ref().is_some_and(|z| !z.still_valid(m)) {
                p.undo = None;
            }
        }
    }

    /// Undo on a zero change: checked again now, and computed from where the
    /// machine is now.
    pub(super) fn undo_zero(&mut self, z: &ZeroUndo, m: &MachineState) {
        if self.undo_refused(z, m) {
            return;
        }
        self.request_set_position(SetPos::Undo(z.clone()));
    }

    /// Says why an undo may not run now, or returns false when it may.
    fn undo_refused(&self, z: &ZeroUndo, m: &MachineState) -> bool {
        let g = self.zero_gate_now(m, &z.axis_letters());
        let why = if !g.allowed() {
            g.reason()
        } else if !z.still_valid(m) {
            "Nothing to undo: the machine moved or the offset changed"
        } else {
            return false;
        };
        self.be.shared.lock().unwrap().toast(why, true);
        true
    }

    /// Asks the controller for its units, then sends `what` in them (see
    /// `PendingSetPos`). A newer request replaces a waiting one, and says
    /// so.
    pub(super) fn request_set_position(&mut self, what: SetPos) {
        let slot = format!("{UNITS_SLOT}:{}", UNITS_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        if let Some(old) = self.set_pos_pending.take() {
            let mut s = self.be.shared.lock().unwrap();
            s.slots.remove(&old.slot);
            s.toast(SET_POS_REPLACED, false);
        }
        self.set_pos_pending = Some(PendingSetPos { what, asked: Instant::now(), slot: slot.clone() });
        self.be.fetch(&slot, "console_send", json!({ "line": "$G" }));
    }

    /// Sends a waiting `set_position` once the controller's units are in, in
    /// those units, after checking again that it may still happen. Gives up
    /// with a message when no units come back. Runs every frame.
    pub(super) fn track_set_position(&mut self, ctx: &egui::Context, m: &Option<MachineState>) {
        let Some((asked, slot)) = self.set_pos_pending.as_ref().map(|p| (p.asked, p.slot.clone())) else { return };
        let reply = {
            let mut s = self.be.shared.lock().unwrap();
            let reply = s.slots.remove(&slot);
            if reply.is_some() {
                // Late answers to replaced requests are never read.
                s.slots.retain(|k, _| !k.starts_with(UNITS_SLOT));
            }
            reply
        };
        let Some(reply) = reply else {
            if asked.elapsed() >= UNITS_WAIT {
                self.set_pos_pending = None;
                self.be.shared.lock().unwrap().toast(UNITS_UNKNOWN, true);
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            return;
        };
        let Some(p) = self.set_pos_pending.take() else { return };
        let Some(m) = m.as_ref().filter(|m| m.connection.state == ConnState::Connected) else {
            self.be.shared.lock().unwrap().toast(SET_POS_OFFLINE, true);
            return;
        };
        let Some(inch) = reply_inch(&reply) else {
            self.be.shared.lock().unwrap().toast(UNITS_UNKNOWN, true);
            return;
        };
        match p.what {
            SetPos::Typed { row, value_mm } => self.send_typed_position(m, row, value_mm, inch),
            SetPos::Undo(z) => {
                if !self.undo_refused(&z, m) {
                    self.be.call("set_position", in_controller_units(z.restore_args(m), inch));
                }
            }
        }
    }

    pub(super) fn flash_rows(&mut self, rows: Vec<usize>) {
        self.dro_flash = Some((rows, Instant::now()));
    }

    /// Highlight strength (0–1) for a DRO row that just changed. Fades out
    /// unless motion is reduced, then it is a plain highlight.
    fn flash_level(&mut self, ui: &egui::Ui, row: usize) -> f32 {
        let Some((rows, at)) = &self.dro_flash else { return 0.0 };
        let t = at.elapsed().as_secs_f32();
        if t >= FLASH_SECS {
            self.dro_flash = None;
            return 0.0;
        }
        if !rows.contains(&row) {
            return 0.0;
        }
        ui.ctx().request_repaint_after(Duration::from_millis(50));
        if theme::reduce_motion() { 1.0 } else { 1.0 - t / FLASH_SECS }
    }

    /// The zero confirm dialog: centred, so it works from any tab and from
    /// the keyboard. Zero is checked again when the person agrees.
    pub(super) fn zero_modal(&mut self, ctx: &egui::Context, m: &Option<MachineState>) {
        let Some(axes) = self.confirm_zero.clone() else { return };
        let g = m.as_ref().map_or_else(|| Gate::closed("Connect a machine first"), |m| self.zero_gate_now(m, &axes));
        let Some(m) = m.as_ref().filter(|_| g.allowed()) else {
            // The machine moved on (a job started, an alarm, a tool-change
            // step began): drop the question and say why (code L2).
            self.confirm_zero = None;
            self.be.shared.lock().unwrap().toast(g.reason(), true);
            return;
        };
        // Without axes the daemon zeroes X, Y and Z (never A).
        let what = if axes.is_empty() { (if Self::has_a(m) { "X, Y and Z" } else { "all axes" }).to_string() } else { axes.clone() };
        let title = format!("Set work zero for {what} here?");
        // At a tool change the zero sets Z for the new tool and has no Undo
        // (see `apply_zero`).
        let body = if gate::tool_change_pause(m) {
            format!("The current position becomes 0 for {what}. This sets Z for the new tool; it cannot be undone here.")
        } else {
            format!("The current position becomes 0 for {what}. You can undo it for {} seconds.", ui_kit::UNDO_SECS as u32)
        };
        let c = Confirm { id: "zero", title: &title, body: &body, safe: "Cancel", risky: "Yes, set zero", risky_tone: Tone::Primary };
        match ui_kit::confirm_modal(ctx, &c) {
            Choice::Open => {}
            Choice::Safe => self.confirm_zero = None,
            Choice::Risky => {
                self.confirm_zero = None;
                self.apply_zero(m, &axes);
            }
        }
    }

    /// Sets a typed DRO value (mm, degrees for A) through `set_position`
    /// once the controller's units are known (see `PendingSetPos`).
    fn set_position_from_dro(&mut self, m: &MachineState, row: usize, value_mm: f64) {
        let g = self.typed_gate(m, AXES[row]);
        if !g.allowed() {
            self.be.shared.lock().unwrap().toast(g.reason(), true);
            return;
        }
        if row == 3 {
            self.be.shared.lock().unwrap().toast(TYPED_A_OFF, true);
            return;
        }
        self.request_set_position(SetPos::Typed { row, value_mm });
    }

    /// Sends a typed DRO value in the controller's units, with an undo
    /// offer – checked again, as the machine may have changed while the
    /// units were asked for.
    fn send_typed_position(&mut self, m: &MachineState, row: usize, value_mm: f64, inch: bool) {
        let g = self.typed_gate(m, AXES[row]);
        if !g.allowed() {
            self.be.shared.lock().unwrap().toast(g.reason(), true);
            return;
        }
        let mut a = json!({});
        a[AXES[row].to_lowercase()] = json!(value_mm);
        // A is in degrees, whatever the units.
        let a = if row < 3 { in_controller_units(a, inch) } else { a };
        self.offsets_changed_here();
        self.be.call("set_position", a);
        if row < 3 {
            let mut wco_new = m.status.wco;
            wco_new[row] = m.status.mpos[row] - value_mm;
            self.offer_position_undo(m, &[(row, m.status.wpos[row])], wco_new, "changed");
        }
        self.flash_rows(vec![row]);
    }

    /// Where the Go to panel would move, for the ghost target in the view:
    /// only while it is open and every typed value is a number.
    pub(super) fn goto_preview(&self, m: &Option<MachineState>) -> Option<Preview> {
        let m = m.as_ref().filter(|m| self.goto_open && m.connection.state == ConnState::Connected)?;
        let f = goto_fields(&self.goto_vals);
        if f.iter().any(|v| v.is_err()) || f.iter().all(|v| matches!(v, Ok(None))) {
            return None;
        }
        let unit = self.unit();
        let w = m.status.wpos;
        let target = std::array::from_fn(|i| match f[i] {
            Ok(Some(v)) if self.goto_relative => w[i] + v * unit,
            Ok(Some(v)) => v * unit,
            _ => w[i],
        });
        // Go to lifts to the safe height before X and Y, like the daemon.
        let xy = f[0].as_ref().is_ok_and(|v| v.is_some()) || f[1].as_ref().is_ok_and(|v| v.is_some());
        let xy_at = xy.then(|| super::alerts::xy_height(m, self.safe_height()));
        Some(Preview { from: Some(w), target, xy_at })
    }

    pub(super) fn tab_control(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        // Set 0, Go to, Home, jogging and the spindle switch all off for one
        // reason (an alarm): say it once, here, not under each group (UX-L7).
        // Disconnected, the Connect card above already says it.
        let (zero, free, jog) = (gate::can_set_zero(m), gate::machine_free(m), gate::can_jog(m));
        let shared = [&zero, &free, &jog].iter().all(|g| !g.allowed() && g.reason() == free.reason());
        self.off_said = None;
        if shared {
            if m.connection.state == ConnState::Connected {
                // In an alarm homing clears, Home all stays on (`can_home`).
                let what = if gate::can_home(m).allowed() {
                    "Set 0, Go to, jogging, the spindle and Home X, Y, Z are off"
                } else {
                    "Set 0, Go to, Home, jogging and the spindle are off"
                };
                ui_kit::off_line(ui, what, free.reason());
            }
            self.off_said = Some(free.reason().to_string());
        }
        self.position_header(ui, m);
        self.dro_block(ui, m);
        self.coordinate_row(ui, m);
        let shop_floor = theme::density() == Density::ShopFloor;
        for b in control_blocks(gate::job_active(m), shop_floor, self.narrow) {
            match b {
                Block::Overrides => self.overrides_panel(ui, m),
                Block::Jog => self.jog_panel(ui, m),
                Block::Motion => self.motion_rows(ui, m),
            }
        }
        self.spindle_panel(ui, m);
        self.coolant_panel(ui, m);
        self.off_said = None;
    }

    /// `ui_kit::off_line`, unless the Control tab already gave this reason
    /// at its top this frame.
    pub(super) fn off_line_once(&self, ui: &mut Ui, what: &str, reason: &str) {
        if self.off_said.as_deref() != Some(reason) {
            ui_kit::off_line(ui, what, reason);
        }
    }

    /// "POSITION", units (mm | in), the Big DRO toggle, and the work offset
    /// picker whose options show each stored offset.
    fn position_header(&mut self, ui: &mut Ui, m: &MachineState) {
        let inch = self.inch();
        let free = gate::machine_free(m);
        ui.horizontal(|ui| {
            section(ui, "Position");
            right_aligned(ui, "position_header", |ui| {
                let mut u = inch;
                if ui_kit::segmented(ui, &mut u, &[(false, "mm"), (true, "in")]) {
                    self.cfg_set(json!({ "units": if u { "inch" } else { "mm" } }));
                }
                let r = ui_kit::choice(ui, self.big_dro, "Big DRO");
                if ui_kit::tip(r, "Show the work position in large digits").clicked() {
                    self.big_dro = !self.big_dro;
                }
            });
        });
        let wcs = xsender_core::service::active_wcs(m).unwrap_or_else(|| "G54".into());
        let unit = self.unit();
        ui.horizontal(|ui| {
            let combo = ui.add_enabled_ui(free.allowed(), |ui| {
                egui::ComboBox::from_label("Work offset").selected_text(&wcs).width(WCS_COMBO_W).show_ui(ui, |ui| {
                    for (i, n) in ["G54", "G55", "G56", "G57", "G58", "G59"].iter().enumerate() {
                        // Each option shows where its zero is, when the
                        // controller has reported it ($#).
                        let text = match m.offsets.get(*n) {
                            Some(o) => format!("{n}  X{:.1} Y{:.1} Z{:.1}", o[0] / unit, o[1] / unit, o[2] / unit),
                            None => n.to_string(),
                        };
                        if ui_kit::menu_option(ui, wcs == *n, text).clicked() {
                            self.offsets_changed_here();
                            self.be.call("wcs_select", json!({ "wcs": i + 1 }));
                        }
                    }
                })
            });
            free.explain(combo.inner.response);
        });
    }

    /// The DRO: axis letter | work value | machine value | Set 0, on the
    /// field colour with the state colour as its left edge.
    fn dro_block(&mut self, ui: &mut Ui, m: &MachineState) {
        let cfg = self.cfg();
        let dec = cfg["dro_decimals"].as_u64().unwrap_or(3).clamp(1, 4) as usize;
        let y_port = super::rotary::y_port_active(&cfg, m);
        let n = if Self::has_a(m) && !y_port { 4 } else { 3 };
        let (_, tone) = gate::display_state(m);
        let stale = m.connection.state != ConnState::Connected;
        let r = egui::Frame::new()
            .fill(T.field)
            .corner_radius(radius::MD)
            .inner_margin(egui::Margin { left: (space::S + DRO_EDGE_W) as i8, right: space::S as i8, top: space::XS as i8, bottom: space::S as i8 })
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                // State badges on their own line, so the captions stay on
                // their columns.
                if stale || y_port {
                    ui.horizontal(|ui| {
                        ui.add_space(DRO_LETTER_W + ui.spacing().item_spacing.x);
                        if stale {
                            let r = ui_kit::badge(ui, LAST_KNOWN, T.warn);
                            ui_kit::tip(r, "Not connected: these are the last positions the controller reported. They can be wrong after a reset, a power cycle or a move by hand.");
                        }
                        if y_port {
                            let r = ui_kit::badge(ui, Y_PORT_A, T.accent);
                            ui_kit::tip(r, "Rotary mode with the rotary on the Y port: the Y motor turns the rotary, so the second row is A in degrees");
                        }
                    });
                }
                // Column captions over the work and machine values, on the
                // same columns as the rows below: WORK ends where the
                // right-aligned digits end, MACHINE sits on its column.
                ui.horizontal(|ui| {
                    let caption = |t: &str| RichText::new(t).text_style(ty::caption()).color(T.dim).extra_letter_spacing(0.6);
                    let gap = ui.spacing().item_spacing.x;
                    ui.add_space(DRO_LETTER_W + gap);
                    let value_w = if self.big_dro { ui.available_width() } else { dro_value_w(ui.available_width(), gap, self.dro_value_cap(ui, dec)) };
                    let h = ui.text_style_height(&ty::caption());
                    ui.allocate_ui_with_layout(vec2(value_w, h), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.set_min_width(value_w);
                        ui.label(caption("WORK"));
                    });
                    if !self.big_dro {
                        ui.add_sized(vec2(DRO_MACHINE_W, h), egui::Label::new(caption("MACHINE")));
                    }
                });
                for i in 0..n {
                    self.dro_row(ui, m, i, dec);
                }
            });
        // The state colour as the block's left edge.
        let rect = r.response.rect;
        let edge = Rect::from_min_max(rect.min, pos2(rect.min.x + DRO_EDGE_W, rect.max.y));
        let rr = radius::MD;
        ui.painter().rect_filled(edge, egui::CornerRadius { nw: rr, sw: rr, ne: 0, se: 0 }, ui_kit::tone_color(tone));
    }

    /// The widest the work-value column gets. In the stacked layout the row
    /// has room to spare, so the column fits a value with a sign and three
    /// whole digits at the current decimals, plus the edit pencil, and the
    /// digits stay next to their letter (VD-11, VD L-6); longer values step
    /// down a size, as in the side panel.
    fn dro_value_cap(&self, ui: &Ui, dec: usize) -> f32 {
        if !self.narrow {
            return DRO_VALUE_MAX_W;
        }
        let galley = ui.painter().layout_job(dro_job(-0.5, dec, ty::dro().resolve(ui.style()), false));
        (galley.size().x + BTN_ICON + 2.0 * space::XS).ceil().min(DRO_VALUE_MAX_W)
    }

    /// One DRO row, or its editor while a value is being typed.
    fn dro_row(&mut self, ui: &mut Ui, m: &MachineState, i: usize, dec: usize) {
        let cfg = self.cfg();
        let ax = AXES[i];
        let zero = self.zero_gate_now(m, ax);
        let typed = self.typed_gate(m, ax);
        let unit = self.unit();
        let name = self.axis_label(m, i);
        let (w, mp, scale, sfx) = if i == 3 {
            let a = super::rotary::current_a(&cfg, m);
            (a, a, 1.0, "°")
        } else if name != ax {
            // Y-port rotary: the Y motor's position is the angle.
            (m.status.wpos[1], m.status.mpos[1], 1.0, "°")
        } else {
            (m.status.wpos[i], m.status.mpos[i], unit, if self.inch() { "in" } else { "mm" })
        };
        // Behind the row: the flash after a zero or a typed value.
        let flash_at = ui.painter().add(egui::Shape::Noop);
        let level = self.flash_level(ui, i);
        // Editing stops if zero may no longer change (a job started).
        if !typed.allowed() && self.dro_edit.as_ref().is_some_and(|e| e.row == i) {
            self.dro_edit = None;
        }
        let editing = self.dro_edit.as_ref().is_some_and(|e| e.row == i);
        let stale = m.connection.state != ConnState::Connected;
        let row = ui.vertical(|ui| {
            ui.horizontal(|ui| {
                self.axis_letter(ui, m, i);
                if editing {
                    self.dro_editor(ui, m, i, scale);
                    return;
                }
                let style = if self.big_dro { ty::dro_lg() } else { ty::dro() };
                let font = style.resolve(ui.style());
                let value_w = if self.big_dro {
                    ui.available_width()
                } else {
                    dro_value_w(ui.available_width(), ui.spacing().item_spacing.x, self.dro_value_cap(ui, dec))
                };
                self.dro_value(ui, i, name, w / scale, dec, font, value_w, sfx, &typed, stale);
                if !self.big_dro {
                    self.machine_value(ui, name, mp / scale, dec, sfx, stale);
                    self.set0_btn(ui, m, ax, name, &zero);
                }
            });
            if self.big_dro && !editing {
                ui.horizontal(|ui| {
                    ui.add_space(DRO_LETTER_W + ui.spacing().item_spacing.x);
                    ui.label(RichText::new("Machine").text_style(ty::caption()).color(T.dim));
                    self.machine_value(ui, name, mp / scale, dec, sfx, stale);
                    right_aligned(ui, &format!("big_set0_{i}"), |ui| self.set0_btn(ui, m, ax, name, &zero));
                });
            }
            if editing && self.dro_edit.as_ref().is_some_and(|e| e.error) {
                let r = ui.label(RichText::new(format!("! Type a number for {name}, then press Enter")).text_style(egui::TextStyle::Small).color(T.err));
                ui_kit::a11y::live(&r, true);
            }
        });
        if level > 0.0 {
            let rect = row.response.rect.expand2(vec2(space::XS, space::XXS / 2.0));
            ui.painter().set(flash_at, egui::Shape::rect_filled(rect, radius::SM, T.accent_soft.gamma_multiply(level)));
        }
    }

    /// The axis letter in its colour. Right-click (or the context-menu key)
    /// offers Home, Set 0 and Go to 0 for that axis.
    fn axis_letter(&mut self, ui: &mut Ui, m: &MachineState, i: usize) {
        let ax = AXES[i];
        let y_port_row = self.axis_label(m, i) != ax;
        let (letter, color) = if y_port_row { ("A", T.accent) } else if i < 3 { (ax, T.axis[i]) } else { (ax, T.accent) };
        let r = ui.add_sized(vec2(DRO_LETTER_W, 0.0), egui::Label::new(RichText::new(letter).text_style(ty::heading()).color(color)).sense(Sense::click()));
        let r = if y_port_row {
            ui_kit::tip(r, format!("{Y_PORT_A}: the Y motor turns the rotary. Right-click for Set 0 and Go to 0"))
        } else {
            ui_kit::tip(r, format!("{ax} axis: right-click for Home, Set 0 and Go to 0"))
        };
        let free = gate::machine_free(m);
        let zero = self.zero_gate_now(m, ax);
        r.context_menu(|ui| {
            if i < 3 && !y_port_row && free.explain(ui_kit::menu_item(ui, format!("Home {ax}"), free.allowed())).clicked() {
                self.be.call("home", json!({ "axes": ax }));
                ui.close();
            }
            if zero.explain(ui_kit::menu_item(ui, format!("Set {ax} zero"), zero.allowed())).clicked() {
                self.zero_request(m, Some(ax));
                ui.close();
            }
            if free.explain(ui_kit::menu_item(ui, format!("Go to {ax}0"), free.allowed())).clicked() {
                self.be.call("goto_zero", json!({ "axes": ax }));
                ui.close();
            }
        });
    }

    /// The work value, right-aligned, leading zeros dimmed. Double-click (or
    /// activate from the keyboard) to type a new value.
    #[allow(clippy::too_many_arguments)]
    fn dro_value(&mut self, ui: &mut Ui, i: usize, ax: &str, v: f64, dec: usize, font: FontId, width: f32, sfx: &str, zero: &Gate, stale: bool) {
        let row_h = font.size + space::XS;
        let sense = if zero.allowed() { Sense::click() } else { Sense::hover() };
        let (rect, r) = ui.allocate_exact_size(vec2(width, row_h), sense);
        let mut galley = ui.painter().layout_job(dro_job(v, dec, font.clone(), stale));
        if galley.size().x > rect.width() {
            // Long values (four integer digits, four decimals) step down a size.
            galley = ui.painter().layout_job(dro_job(v, dec, FontId::monospace(ty::DRO_SM), stale));
        }
        if ui.is_rect_visible(rect) {
            let p = ui.painter();
            if r.hovered() && zero.allowed() {
                p.rect_filled(rect, radius::SM, T.hover);
                icons::paint(p, Rect::from_min_size(rect.left_center() - vec2(-space::XS, BTN_ICON / 2.0), vec2(BTN_ICON, BTN_ICON)), Icon::Pencil, T.dim);
            }
            let pos = pos2(rect.max.x - galley.size().x, rect.center().y - galley.size().y / 2.0);
            p.galley(pos, galley, T.text);
        }
        let plain = format!("{:.*}", dec, v);
        let name = if stale {
            format!("{ax} last known work position {plain} {sfx}")
        } else if zero.allowed() {
            format!("{ax} work position {plain} {sfx}. Activate to type a new value")
        } else {
            format!("{ax} work position {plain} {sfx}")
        };
        let role = if zero.allowed() { egui::Role::Button } else { egui::Role::Label };
        r.widget_info(|| egui::WidgetInfo::labeled(role, true, &name));
        let hint = if zero.allowed() { format!("Double-click to type a new {ax} position") } else { format!("{ax} cannot be typed now: {}", zero.reason()) };
        let r = ui_kit::tip(r, hint);
        // A pointer needs a double-click; a keyboard or screen-reader
        // activation has no pointer click and opens at once.
        let keyboard = r.clicked() && !ui.input(|inp| inp.pointer.any_click());
        if zero.allowed() && (r.double_clicked() || keyboard) {
            self.dro_edit = Some(DroEdit { row: i, text: plain, focused: false, error: false });
        }
    }

    fn machine_value(&self, ui: &mut Ui, ax: &str, v: f64, dec: usize, sfx: &str, stale: bool) {
        let text = format!("{:.*}", dec, v);
        let r = ui.add_sized(vec2(DRO_MACHINE_W, 0.0), egui::Label::new(RichText::new(&text).monospace().color(T.dim)));
        let name = if stale { format!("{ax} last known machine position {text} {sfx}") } else { format!("{ax} machine position {text} {sfx}") };
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &name));
    }

    /// "Set 0": accent outline with a crosshair, named "Set 0 X" – the
    /// visible label first, so voice control finds it (WCAG 2.5.3, UX-L2).
    /// `ax` is the axis the zero goes to; `name` is what the row is called
    /// ("A (Y port)" for a Y-port rotary).
    fn set0_btn(&mut self, ui: &mut Ui, m: &MachineState, ax: &str, name: &str, zero: &Gate) {
        let r = outline_btn(ui, Some(Icon::Crosshair), "Set 0", &format!("Set 0 {name}"), T.accent, set0_size(), zero.allowed());
        let r = if zero.allowed() { ui_kit::tip(r, format!("Make the current {name} position work zero")) } else { zero.explain(r) };
        if r.clicked() {
            self.zero_request(m, Some(ax));
        }
    }

    /// The typed DRO value: focus once, Enter or "Set X" commits a number,
    /// anything else keeps the editor open with an error. Escape or moving the
    /// focus elsewhere cancels.
    fn dro_editor(&mut self, ui: &mut Ui, m: &MachineState, i: usize, scale: f64) {
        let ax = self.axis_label(m, i);
        let Some(ed) = self.dro_edit.as_mut() else { return };
        let w = (ui.available_width() - set0_size().x - ui.spacing().item_spacing.x).max(80.0);
        let r = ui.add(egui::TextEdit::singleline(&mut ed.text).desired_width(w).font(ty::heading()).id_salt(("dro_edit", i)));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, format!("{ax} work position")));
        if ed.error {
            ui.painter().rect_stroke(r.rect, radius::SM, Stroke::new(1.5, T.err), StrokeKind::Outside);
        }
        if !ed.focused {
            ed.focused = true;
            r.request_focus();
        }
        let set = ui_kit::tone_btn_styled(ui, &format!("Set {ax}"), Tone::Primary, true, set0_size(), egui::TextStyle::Button);
        let enter = r.lost_focus() && ui.input(|inp| inp.key_pressed(egui::Key::Enter));
        let escape = ui.input(|inp| inp.key_pressed(egui::Key::Escape));
        if enter || set.clicked() {
            let text = ed.text.clone();
            match parse_num(&text) {
                Ok(Some(v)) => {
                    self.dro_edit = None;
                    self.set_position_from_dro(m, i, v * scale);
                }
                _ => {
                    ed.error = true;
                    r.request_focus();
                }
            }
        } else if escape || (r.lost_focus() && !set.contains_pointer()) {
            self.dro_edit = None;
        }
    }

    /// Zero all (always confirmed): a coordinate action, so it sits with the
    /// DRO and looks like Set 0.
    /// At a tool change only Z may change, so Zero all is "Zero Z" there.
    fn coordinate_row(&mut self, ui: &mut Ui, m: &MachineState) {
        let tool_change = gate::tool_change_pause(m);
        // As every zero: at a tool change it also waits for a running step
        // and for the tool to be changed.
        let zero = match gate::can_set_zero(m) {
            g if g.allowed() && tool_change => self.zero_gate_now(m, "Z"),
            g if g.allowed() => self.tc_probe_or_zero_gate(m),
            g => g,
        };
        ui.horizontal(|ui| {
            let size = vec2(ZERO_ALL_W, set0_size().y);
            let (text, tip) = if tool_change {
                ("Zero Z", "Make the current Z position work zero (asks first). Only Z can change at a tool change")
            } else {
                ("Zero all", "Make the current position work zero on every axis (asks first)")
            };
            let r = outline_btn(ui, Some(Icon::Crosshair), text, text, T.accent, size, zero.allowed());
            let r = if zero.allowed() { ui_kit::tip(r, tip) } else { zero.explain(r) };
            if r.clicked() {
                self.zero_request(m, None);
            }
        });
        // The reason, readable without hover (touch, gloves).
        if !zero.allowed() {
            let what = if tool_change { "Set 0 and Zero Z are off" } else { "Set 0 and Zero all are off" };
            self.off_line_once(ui, what, zero.reason());
        } else if tool_change {
            ui_kit::off_line(ui, "Set 0 for X and Y is off", gate::ONLY_Z_AT_TOOL_CHANGE);
        }
    }

    /// Motion actions, apart from the zero actions: Go to 0 per axis, Go to…,
    /// Park, the corners and Home.
    fn motion_rows(&mut self, ui: &mut Ui, m: &MachineState) {
        let free = gate::machine_free(m);
        // Home all follows the same rule as the top bar's Home, the alarm
        // banner and the Home key (it clears some alarms); Home X, Y or Z
        // needs a free machine.
        let home_all = gate::can_home(m);
        section(ui, "Go to");
        if !free.allowed() {
            let what = if home_all.allowed() { "Go to, Park and Home X, Y, Z are off" } else { "Go to, Park and Home are off" };
            self.off_line_once(ui, what, free.reason());
        }
        ui.horizontal_wrapped(|ui| {
            for (ax, text, name) in [("X", "X0", "Go to X0"), ("Y", "Y0", "Go to Y0"), ("Z", "Z0", "Go to Z0"), ("XY", "XY0", "Go to XY0")] {
                let r = free.explain(icon_text_btn(ui, Icon::Target, text, name, free.allowed()));
                let r = if free.allowed() { ui_kit::tip(r, format!("Rapid to work {ax} zero")) } else { r };
                if r.clicked() {
                    self.be.call("goto_zero", json!({ "axes": ax }));
                }
            }
            let r = ui_kit::toggle_btn(ui, self.goto_open, "Go to…", free.allowed(), metrics::current().motion_h);
            if free.explain(r).clicked() {
                self.goto_open = !self.goto_open;
            }
        });
        if self.goto_open {
            self.goto_panel(ui, &free);
        }
        // Park, then the corners as a 2×2 grid laid out like the table
        // (back row first), so the block never wraps unevenly.
        // Park and the corners are machine positions: they need homing.
        let corner = if free.allowed() && !m.status.homed { Gate::closed("Home the machine first") } else { free.clone() };
        ui.horizontal_top(|ui| {
            if corner.explain(icon_text_btn(ui, Icon::Target, "Park", "Park", corner.allowed())).clicked() {
                self.be.call("park", json!({}));
            }
            ui.add_space(space::S);
            ui.vertical(|ui| {
                ui.label(RichText::new("Corners").text_style(egui::TextStyle::Small).color(T.dim));
                egui::Grid::new("corners").spacing(vec2(space::S, space::XS)).show(ui, |ui| {
                    for row in [[("back_left", "Back left"), ("back_right", "Back right")], [("front_left", "Front left"), ("front_right", "Front right")]] {
                        for (c, l) in row {
                            // A Go action like Park: the target icon (VD-16).
                            let r = icon_text_btn_w(ui, Icon::Target, l, l, corner.allowed(), CORNER_W);
                            let r = corner.explain(r);
                            let r = if corner.allowed() { ui_kit::tip(r, "Rapid to this machine corner at safe height") } else { r };
                            if r.clicked() {
                                self.be.call("goto_corner", json!({ "corner": c }));
                            }
                        }
                        ui.end_row();
                    }
                });
                if free.allowed() && !corner.allowed() {
                    ui_kit::off_line(ui, "Park and corners are off", corner.reason());
                }
            });
        });
        // Every section caption on its own line above its group (VD-18).
        section(ui, "Home");
        ui.horizontal_wrapped(|ui| {
            for (axes, text, name) in [("X", "X", "Home X"), ("Y", "Y", "Home Y"), ("Z", "Z", "Home Z"), ("", "All", "Home all")] {
                let g = if axes.is_empty() { &home_all } else { &free };
                let r = g.explain(icon_text_btn(ui, Icon::Home, text, name, g.allowed()));
                if r.clicked() {
                    self.be.call("home", if axes.is_empty() { json!({}) } else { json!({ "axes": axes }) });
                }
            }
        });
    }

    /// Go to: three validated fields, a summary of the move, and Go – which
    /// waits for at least one value and no field that is not a number.
    fn goto_panel(&mut self, ui: &mut Ui, free: &Gate) {
        let unit = self.unit();
        let u = if self.inch() { "in" } else { "mm" };
        egui::Frame::new().fill(T.field).corner_radius(radius::MD).inner_margin(egui::Margin::same(space::S as i8)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let fields = goto_fields(&self.goto_vals);
            ui.horizontal(|ui| {
                for (i, ax) in ["X", "Y", "Z"].iter().enumerate() {
                    ui.label(RichText::new(*ax).strong().color(T.axis[i]));
                    let r = ui.add(egui::TextEdit::singleline(&mut self.goto_vals[i]).desired_width(GOTO_FIELD_W).hint_text("–").id_salt(("goto", i)));
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, format!("Go to {ax}")));
                    if fields[i].is_err() {
                        ui.painter().rect_stroke(r.rect, radius::SM, Stroke::new(1.5, T.err), StrokeKind::Outside);
                    }
                }
            });
            let bad: Vec<&str> = ["X", "Y", "Z"].iter().zip(&fields).filter(|(_, f)| f.is_err()).map(|(a, _)| *a).collect();
            if !bad.is_empty() {
                let r = ui.label(RichText::new(format!("! {} is not a number", and_list(&bad))).text_style(egui::TextStyle::Small).color(T.err));
                ui_kit::a11y::live(&r, true);
            }
            let arrow = if self.goto_relative { "Δ" } else { "→" };
            let parts: Vec<String> = ["X", "Y", "Z"]
                .iter()
                .zip(&fields)
                .map(|(ax, f)| match f {
                    Ok(Some(v)) => format!("{ax} {v:.3}"),
                    _ => format!("{ax} –"),
                })
                .collect();
            let how = if self.goto_relative { "relative to here" } else { "absolute" };
            // Two short lines, so the summary never wraps and moves Go.
            ui.label(RichText::new(format!("{arrow} {}", parts.join("  "))).monospace().color(T.text));
            ui.label(RichText::new(format!("Work coordinates, {u}, {how}")).text_style(egui::TextStyle::Small).color(T.dim));
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.goto_relative, "Relative to here");
                let any = fields.iter().any(|f| matches!(f, Ok(Some(_))));
                let g = if !free.allowed() {
                    free.clone()
                } else if !bad.is_empty() {
                    Gate::closed(format!("Fix the {} value first", and_list(&bad)))
                } else if !any {
                    Gate::closed("Type at least one value")
                } else {
                    Gate::open()
                };
                if gated_btn(ui, "Go", &g).clicked() {
                    let mut a = json!({ "relative": self.goto_relative });
                    for (i, k) in ["x", "y", "z"].iter().enumerate() {
                        if let Ok(Some(v)) = fields[i] {
                            a[*k] = json!(v * unit);
                        }
                    }
                    self.be.call("goto", a);
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_numbers_accept_commas_and_reject_letters() {
        assert_eq!(parse_num(""), Ok(None));
        assert_eq!(parse_num("  "), Ok(None));
        assert_eq!(parse_num("1,5"), Ok(Some(1.5)));
        assert_eq!(parse_num("−2.25"), Ok(Some(-2.25)));
        assert_eq!(parse_num("1O"), Err(()));
        assert_eq!(parse_num("5O"), Err(()));
        assert_eq!(parse_num("inf"), Err(()));
    }

    #[test]
    fn dro_pads_three_integer_digits_and_keeps_a_sign() {
        let text = |v: f64, d: usize| dro_job(v, d, FontId::monospace(12.0), false).text;
        assert_eq!(text(5.0, 3), " 005.000");
        assert_eq!(text(-12.4, 3), "−012.400");
        assert_eq!(text(1234.5, 1), " 1234.5");
        // A tiny negative that rounds to zero has no minus.
        assert_eq!(text(-0.0001, 3), " 000.000");
    }

    #[test]
    fn jog_directions_read_as_text() {
        assert_eq!(App::dir_text([1.0, 0.0, 0.0, 0.0]), "X+");
        assert_eq!(App::dir_text([-1.0, 1.0, 0.0, 0.0]), "X− Y+");
        assert_eq!(App::dir_text([0.0, 0.0, -1.0, 0.0]), "Z−");
    }

    #[test]
    fn control_blocks_put_what_the_moment_needs_first() {
        use Block::*;
        // (job active, shop floor, narrow) → order.
        assert_eq!(control_blocks(false, false, false), vec![Motion, Jog, Overrides], "idle: set up first");
        assert_eq!(control_blocks(true, false, false), vec![Overrides, Motion, Jog], "running: overrides in view");
        assert_eq!(control_blocks(false, true, false), vec![Jog, Overrides, Motion], "shop floor: the jog pad in view");
        assert_eq!(control_blocks(true, true, false), vec![Jog, Overrides, Motion]);
        assert_eq!(control_blocks(false, false, true), vec![Jog, Overrides, Motion]);
        assert_eq!(control_blocks(true, false, true), vec![Overrides, Jog, Motion]);
        // Every block, once, in every case.
        for a in [false, true] {
            for b in [false, true] {
                for c in [false, true] {
                    let mut v = control_blocks(a, b, c);
                    v.sort_by_key(|x| *x as u8);
                    assert_eq!(v, vec![Overrides, Jog, Motion]);
                }
            }
        }
    }
}
