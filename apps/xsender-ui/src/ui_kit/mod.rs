//! Shared widgets built on the theme tokens: buttons by tone, segmented and
//! choice controls, tabs, insets, form rows, pills, badges, a confirm dialog,
//! the undo toast and tooltips that also show on keyboard focus.

pub mod a11y;
pub mod icons;

use crate::theme::{self, elevation, layout, radius, space, ty, Tone, T};
use egui::accesskit::Role;
use egui::{vec2, Align, Color32, CornerRadius, Id, Layout, Margin, Response, RichText, Sense, Stroke, Ui, WidgetText};
use icons::Icon;
use std::time::Instant;

/// Width of the label column in `form_row`.
pub const FORM_LABEL_W: f32 = 120.0;
/// How long a zero or position change can be undone.
pub const UNDO_SECS: f32 = 8.0;
/// Width of the tone bar on the left of an inset.
const INSET_BAR_W: f32 = 3.0;
/// Check mark in front of a selected `choice`.
const CHECK_SIZE: f32 = 12.0;
/// Narrowest tone button, so short labels ("Run") still make a solid target.
pub const TONE_MIN_W: f32 = 72.0;

/// Text and edge colour of a tone used as text (not as a fill).
pub fn tone_color(tone: Tone) -> Color32 {
    match tone {
        Tone::Neutral => T.dim,
        Tone::Primary => T.accent,
        Tone::Ok => T.ok,
        Tone::Warn => T.warn,
        Tone::Danger | Tone::DangerOutline => T.err,
    }
}

/// Fill shifted for hover (+) or press (−): lighter in the dark theme and
/// darker in the light one, so the change always moves away from the panel.
fn shade(c: Color32, amount: f32) -> Color32 {
    if c.a() == 0 {
        return c;
    }
    let towards = if theme::is_light() { Color32::BLACK } else { Color32::WHITE };
    let (target, t) = if amount >= 0.0 { (towards, amount) } else { (if theme::is_light() { Color32::WHITE } else { Color32::BLACK }, -amount) };
    c.lerp_to_gamma(target, t)
}

/// A button whose fill, text and edge come from `tone` (the token pairs), so
/// the label is always legible on its fill. Disabled buttons are an outline
/// with dim text, never a grey box that looks available. Body-size label;
/// the safety cluster, run row and main actions use `tone_btn_lg`.
pub fn tone_btn(ui: &mut Ui, text: &str, tone: Tone, enabled: bool) -> Response {
    tone_btn_styled(ui, text, tone, enabled, vec2(TONE_MIN_W, layout::current().motion_h), egui::TextStyle::Button)
}

/// `tone_btn` with the large label (`ty::BUTTON_LG`): the run row and a
/// card's main action.
pub fn tone_btn_lg(ui: &mut Ui, text: &str, tone: Tone, enabled: bool) -> Response {
    tone_btn_sized(ui, text, tone, enabled, vec2(TONE_MIN_W, layout::current().motion_h))
}

/// `tone_btn_lg` with a larger minimum size (safety cluster, approval
/// buttons, the narrow action bar).
pub fn tone_btn_sized(ui: &mut Ui, text: &str, tone: Tone, enabled: bool, min: egui::Vec2) -> Response {
    tone_btn_styled(ui, text, tone, enabled, min, ty::button_lg())
}

/// A tone button with a given minimum size and label style.
pub fn tone_btn_styled(ui: &mut Ui, text: &str, tone: Tone, enabled: bool, min: egui::Vec2, style: egui::TextStyle) -> Response {
    let id = ui.next_auto_id();
    // Hover and press shading from the previous frame's response of this button.
    let (hovered, down) = ui.ctx().read_response(id).map(|r| (r.hovered(), r.is_pointer_button_down_on())).unwrap_or_default();
    let (fill, fg, stroke) = tone_look(tone, enabled, hovered, down);
    let b = egui::Button::new(RichText::new(text).text_style(style).color(fg))
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(radius::SM))
        .min_size(min);
    // `tone_look` already paints the disabled look; egui's own disabled fade
    // would dim it a second time, below a readable contrast.
    let alpha = ui.visuals().disabled_alpha;
    ui.visuals_mut().disabled_alpha = 1.0;
    let r = ui.add_enabled(enabled, b);
    ui.visuals_mut().disabled_alpha = alpha;
    r
}

/// Fill, text colour and edge of a tone button in its current state.
/// Disabled is `disabled_look`.
fn tone_look(tone: Tone, enabled: bool, hovered: bool, down: bool) -> (Color32, Color32, Stroke) {
    if !enabled {
        return disabled_look();
    }
    let (fill, fg, stroke) = theme::solid(tone);
    let fill = match (down, hovered) {
        (true, _) => shade(fill, -0.12),
        (false, true) => shade(fill, 0.08),
        _ => fill,
    };
    (fill, fg, stroke)
}

/// (fill, text, edge) of every disabled button: a quiet outline – no fill,
/// full `dim` text and a `control_border` edge, both at least 3:1 on the
/// panels – so it can still be found and never looks like an available,
/// filled control.
pub fn disabled_look() -> (Color32, Color32, Stroke) {
    (Color32::TRANSPARENT, T.dim, Stroke::new(1.0, T.control_border))
}

/// Adds an egui button with the shared disabled look instead of egui's
/// fade (which would dim it below 3:1).
fn plain_btn(ui: &mut Ui, b: egui::Button, enabled: bool) -> Response {
    let b = if enabled {
        b
    } else {
        let (fill, _, stroke) = disabled_look();
        b.fill(fill).stroke(stroke)
    };
    let alpha = ui.visuals().disabled_alpha;
    ui.visuals_mut().disabled_alpha = 1.0;
    let r = ui.add_enabled(enabled, b);
    ui.visuals_mut().disabled_alpha = alpha;
    r
}

/// `text` in `dim` when disabled (rich text keeps its other styling).
fn plain_text(text: impl Into<WidgetText>, enabled: bool) -> WidgetText {
    let t = text.into();
    if enabled { t } else { t.color(T.dim) }
}

/// One visible line saying why a group of controls is off ("Jogging is
/// off: wait until the machine stops moving"), for touch screens and
/// gloves, where the hover tooltip never shows. `what` names the group.
pub fn off_line(ui: &mut Ui, what: &str, reason: &str) -> Response {
    let why = reason.get(..1).map(|c| c.to_lowercase() + &reason[1..]).unwrap_or_default();
    let r = ui.label(RichText::new(format!("{what}: {why}")).text_style(egui::TextStyle::Small).color(T.warn));
    a11y::live(&r, false);
    r
}

/// `tone_btn_sized` with a key chord drawn in small text under the label
/// (Shop floor safety buttons). The accessible name stays the label alone;
/// the chord is the node's keyboard shortcut. Without a hint, or when the
/// button is too short for two lines, it is a plain `tone_btn_sized`.
pub fn tone_btn_hint(ui: &mut Ui, text: &str, hint: Option<&str>, tone: Tone, enabled: bool, min: egui::Vec2) -> Response {
    let Some(hint) = hint else {
        return tone_btn_sized(ui, text, tone, enabled, min);
    };
    let label_font = ui.style().text_styles.get(&ty::button_lg()).cloned().unwrap_or_else(|| egui::FontId::proportional(ty::BUTTON_LG));
    let hint_font = ui.style().text_styles.get(&ty::caption()).cloned().unwrap_or_else(|| egui::FontId::proportional(ty::CAPTION));
    let pad = ui.spacing().button_padding;
    let label = ui.painter().layout_no_wrap(text.to_string(), label_font, Color32::PLACEHOLDER);
    let chord = ui.painter().layout_no_wrap(hint.to_string(), hint_font, Color32::PLACEHOLDER);
    let text_h = label.size().y + chord.size().y;
    if text_h + 2.0 * space::XXS > min.y {
        return tone_btn_sized(ui, text, tone, enabled, min);
    }
    let size = vec2(min.x.max(label.size().x.max(chord.size().x) + 2.0 * pad.x), min.y);
    let (rect, r) = ui.add_enabled_ui(enabled, |ui| ui.allocate_exact_size(size, Sense::click())).inner;
    let (fill, fg, stroke) = tone_look(tone, enabled, r.hovered(), r.is_pointer_button_down_on());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect(rect, CornerRadius::same(radius::SM), fill, stroke, egui::StrokeKind::Inside);
        let top = rect.center().y - text_h / 2.0;
        p.galley(egui::pos2(rect.center().x - label.size().x / 2.0, top), label, fg);
        // Full colour: size and weight set the chord apart, not a fade that
        // would drop it below 4.5:1 on the fill.
        p.galley(egui::pos2(rect.center().x - chord.size().x / 2.0, top + text_h - chord.size().y), chord, fg);
    }
    r.widget_info(|| egui::WidgetInfo::labeled(Role::Button, enabled, text));
    let chord = hint.to_string();
    ui.ctx().accesskit_node_builder(r.id, |n| n.set_keyboard_shortcut(chord));
    r
}

/// A neutral button at the density's control height. Returns whether it was
/// clicked.
pub fn btn(ui: &mut Ui, text: &str, enabled: bool) -> bool {
    btn_h(ui, text, enabled, layout::current().control_h).clicked()
}

/// A neutral button at least `h` high, with the shared disabled look.
pub fn btn_h(ui: &mut Ui, text: impl Into<WidgetText>, enabled: bool, h: f32) -> Response {
    plain_btn(ui, egui::Button::new(plain_text(text, enabled)).min_size(vec2(0.0, h)), enabled)
}

/// A neutral button of at least `min`, with the shared disabled look.
pub fn btn_sized(ui: &mut Ui, text: impl Into<WidgetText>, enabled: bool, min: egui::Vec2) -> Response {
    plain_btn(ui, egui::Button::new(plain_text(text, enabled)).min_size(min), enabled)
}

/// A compact neutral button (secondary actions in rows), never shorter than
/// the density's small control height.
pub fn btn_sm(ui: &mut Ui, text: impl Into<WidgetText>, enabled: bool) -> Response {
    btn_h(ui, text, enabled, layout::current().small_h)
}

/// A button for an action that moves the machine or changes zero: never
/// shorter than the density's motion floor.
pub fn motion_btn(ui: &mut Ui, text: impl Into<WidgetText>, enabled: bool) -> Response {
    btn_h(ui, text, enabled, layout::current().motion_h)
}

/// A framed toggle that stays pressed while `on` ("Go to…"), at least `h`
/// high, with the shared disabled look.
pub fn toggle_btn(ui: &mut Ui, on: bool, text: &str, enabled: bool, h: f32) -> Response {
    let b = egui::Button::selectable(on, plain_text(text, enabled)).frame_when_inactive(true).min_size(vec2(0.0, h));
    plain_btn(ui, b, enabled)
}

/// An icon-only button with an accessible name and a tooltip of the same
/// text.
pub fn icon_btn(ui: &mut Ui, icon: Icon, name: &str, enabled: bool) -> Response {
    let side = layout::current().small_h;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(vec2(side, side), sense);
    if ui.is_rect_visible(rect) {
        let fill = if r.is_pointer_button_down_on() {
            T.pressed
        } else if r.hovered() && enabled {
            T.hover
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, radius::SM, fill);
        let color = if enabled { T.text } else { T.dim };
        icons::paint(ui.painter(), rect.shrink(space::XS), icon, color);
    }
    r.widget_info(|| egui::WidgetInfo::labeled(Role::Button, enabled, name));
    tip(r, name)
}

/// Adds a tooltip that shows on hover, and also while the control has
/// keyboard focus (so keyboard users get the same hint). Disabled controls
/// show it as the reason they are disabled.
pub fn tip(r: Response, text: impl Into<WidgetText>) -> Response {
    let text = text.into();
    if r.has_focus() && a11y::kbd_nav(&r.ctx) {
        r.show_tooltip_text(text.clone());
    }
    if r.enabled() { r.on_hover_text(text) } else { r.on_disabled_hover_text(text) }
}

/// Whether the pointer was on the next widget `ui` adds, last frame (for
/// a hover look that has to be chosen before the widget is added).
fn next_hovered(ui: &Ui) -> bool {
    ui.ctx().read_response(ui.next_auto_id()).is_some_and(|r| r.hovered())
}

/// A selectable button with the selected look of plan 1.7: a leading check
/// glyph and strong text when `on` (the fill and accent edge come from the
/// selection style); unselected it is `dim`, and `text` on hover.
fn check_selectable(ui: &mut Ui, on: bool, label: &str, min: egui::Vec2, framed: bool) -> Response {
    let text = RichText::new(label);
    if !on {
        let c = if next_hovered(ui) { T.text } else { T.dim };
        return ui.add(egui::Button::selectable(false, text.color(c)).frame_when_inactive(framed).min_size(min));
    }
    let check = egui::IdSalt::new("selected_check");
    let atoms = (egui::Atom::custom(check, vec2(CHECK_SIZE, CHECK_SIZE)), text.strong().color(T.text));
    let r = egui::Button::selectable(true, atoms).min_size(min).atom_ui(ui);
    if let Some(rect) = r.rect(check) {
        icons::paint(ui.painter(), rect, Icon::Check, T.accent);
    }
    r.response
}

/// A row of mutually exclusive options on a shared track. Each option is a
/// selectable button, so AccessKit reports which one is on; the selected one
/// carries a check glyph. Returns true when the value changed.
pub fn segmented<V: PartialEq + Clone>(ui: &mut Ui, value: &mut V, options: &[(V, &str)]) -> bool {
    let mut changed = false;
    egui::Frame::new()
        .fill(T.field)
        .stroke(Stroke::new(1.0, T.border))
        .corner_radius(CornerRadius::same(radius::MD))
        .inner_margin(Margin::same(space::XXS as i8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::XXS;
                for (v, label) in options {
                    let on = value == v;
                    let r = check_selectable(ui, on, label, vec2(0.0, layout::current().small_h), false);
                    if r.clicked() && !on {
                        *value = v.clone();
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// `segmented` stretched over the full width with equal segments, for page
/// switches (Tools pages, Rotary steps). Labels are small and truncate
/// instead of wrapping, so the row never grows a second line. Returns true
/// when the value changed.
pub fn segmented_fill<V: PartialEq + Clone>(ui: &mut Ui, value: &mut V, options: &[(V, &str)]) -> bool {
    let mut changed = false;
    let gap = space::XXS;
    egui::Frame::new()
        .fill(T.field)
        .stroke(Stroke::new(1.0, T.border))
        .corner_radius(CornerRadius::same(radius::MD))
        .inner_margin(Margin::same(gap as i8))
        .show(ui, |ui| {
            let n = options.len().max(1) as f32;
            let w = ((ui.available_width() - gap * (n - 1.0)) / n).floor().max(24.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.spacing_mut().button_padding.x = space::XS;
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                for (v, label) in options {
                    let on = value == v;
                    let text = RichText::new(*label).text_style(egui::TextStyle::Small);
                    let text = if on { text.strong().color(T.text) } else if next_hovered(ui) { text.color(T.text) } else { text.color(T.dim) };
                    let b = egui::Button::selectable(on, text).min_size(vec2(w, layout::current().small_h));
                    let r = ui.add_sized(vec2(w, layout::current().small_h), b);
                    if r.clicked() && !on {
                        *value = v.clone();
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// A collapsed "About …" header holding long help text, so pages lead with
/// their controls.
pub fn about(ui: &mut Ui, title: &str, text: &str) {
    egui::CollapsingHeader::new(RichText::new(format!("About {title}")).text_style(egui::TextStyle::Small).color(T.dim))
        .id_salt(("about", title))
        .default_open(false)
        .show(ui, |ui| {
            ui.label(RichText::new(text).text_style(egui::TextStyle::Small).color(T.dim));
        });
}

/// A dim help line under a control.
pub fn help(ui: &mut Ui, text: &str) -> Response {
    ui.label(RichText::new(text).text_style(egui::TextStyle::Small).color(T.dim))
}

/// An inline field problem: "! text" in the error colour, announced at once.
pub fn field_error(ui: &mut Ui, text: &str) -> Response {
    let r = ui.label(RichText::new(format!("! {text}")).text_style(egui::TextStyle::Small).color(T.err));
    a11y::live(&r, true);
    r
}

/// An inline warning: "! text" in the warn colour.
pub fn field_warning(ui: &mut Ui, text: &str) -> Response {
    let r = ui.label(RichText::new(format!("! {text}")).text_style(egui::TextStyle::Small).color(T.warn));
    a11y::live(&r, false);
    r
}

/// One option of a set (filter chips, single picks in a list): selected
/// options carry a check glyph, the accent fill and the accent edge, so the
/// state never rests on colour alone.
/// Framed at rest too, so a toggle in a card body never reads as plain text.
pub fn choice(ui: &mut Ui, selected: bool, text: &str) -> Response {
    check_selectable(ui, selected, text, vec2(0.0, layout::current().small_h), true)
}

/// Height of the underline under the current (or hovered) tab.
const TAB_BAR_H: f32 = 2.0;

/// How a tab row is drawn: the text style, the side padding, the gap
/// between tabs, and whether the short labels are shown.
struct TabFit {
    style: egui::TextStyle,
    pad: f32,
    gap: f32,
    short: bool,
}

/// The roomiest look that keeps the tab row on one line in `room` points:
/// body text with the full labels, then the short labels, then small text.
/// Padding goes from `space::S` down to `space::XS`; the gap takes what is
/// left, between `space::XS` and `space::M`.
fn tab_fit(ui: &Ui, labels: &[(&str, &str)], room: f32) -> TabFit {
    let n = labels.len().max(1) as f32;
    let width = |style: &egui::TextStyle, short: bool| -> f32 {
        let font = style.resolve(ui.style());
        labels.iter().map(|(long, s)| ui.painter().layout_no_wrap((if short { *s } else { *long }).to_string(), font.clone(), Color32::PLACEHOLDER).size().x).sum()
    };
    let mut tries = vec![];
    for (style, short) in [(egui::TextStyle::Body, false), (egui::TextStyle::Body, true), (egui::TextStyle::Small, true)] {
        for pad in [space::S, space::XS] {
            tries.push((style.clone(), short, pad));
        }
    }
    for (style, short, pad) in tries {
        let left = room - width(&style, short) - 2.0 * pad * n;
        let gap = if n > 1.0 { (left / (n - 1.0)).floor().min(space::M) } else { 0.0 };
        if gap >= space::XS {
            return TabFit { style, pad, gap, short };
        }
    }
    TabFit { style: egui::TextStyle::Small, pad: space::XXS, gap: space::XXS, short: true }
}

/// Tabs on one row, each with its own hit area at the control height and a
/// clear gap to the next. The current tab has a soft accent fill, strong
/// text and a 2 px accent underline. Each item is (value, label, short
/// label); the short label shows only when the full ones do not fit, and
/// the tab keeps the full label as its accessible name and tooltip. The row
/// is an AccessKit tab list and each tab reports whether it is selected.
/// Returns the tab that was clicked, if any (the caller decides whether to
/// switch).
pub fn tabs<V: PartialEq + Clone>(ui: &mut Ui, current: &V, items: &[(V, &str, &str)]) -> Option<V> {
    let mut clicked = None;
    let labels: Vec<(&str, &str)> = items.iter().map(|(_, l, s)| (*l, *s)).collect();
    ui.scope_builder(egui::UiBuilder::new().accessibility_role(Role::TabList).accessibility_label("Sections"), |ui| {
        // Wrapping is only a last resort for a row that cannot fit at all.
        ui.horizontal_wrapped(|ui| {
            // Measured here: this is the width the row wraps at.
            let fit = tab_fit(ui, &labels, ui.available_width());
            ui.spacing_mut().item_spacing.x = fit.gap;
            ui.spacing_mut().button_padding.x = fit.pad;
            for (v, label, short) in items {
                let shown = if fit.short { *short } else { *label };
                let on = current == v;
                let text = RichText::new(shown).text_style(fit.style.clone());
                // Unselected tabs are dim at rest and `text` on hover (dim on
                // the hover fill is below 4.5:1).
                let text = if on { text.strong().color(T.text) } else if next_hovered(ui) { text.color(T.text) } else { text.color(T.dim) };
                let fill = if on { T.accent_soft } else { Color32::TRANSPARENT };
                let b = egui::Button::new(text).fill(fill).stroke(Stroke::NONE).frame_when_inactive(on).corner_radius(CornerRadius { nw: radius::SM, ne: radius::SM, sw: 0, se: 0 });
                let r = ui.add(b.min_size(vec2(0.0, layout::current().control_h)));
                r.ctx.accesskit_node_builder(r.id, |n| {
                    n.set_role(Role::Tab);
                    n.set_selected(on);
                    n.set_label(*label);
                });
                let r = if shown != *label { tip(r, *label) } else { r };
                let bar = egui::Rect::from_min_max(r.rect.left_bottom() - vec2(0.0, TAB_BAR_H), r.rect.right_bottom());
                if on {
                    ui.painter().rect_filled(bar, 0.0, T.accent);
                } else if r.hovered() {
                    ui.painter().rect_filled(bar, 0.0, T.control_border);
                }
                if r.clicked() && !on {
                    clicked = Some(v.clone());
                }
            }
        });
    });
    clicked
}

/// A full-width block on the field colour with a 3 px tone bar on the left
/// (pause reasons, warnings, grouped settings).
pub fn inset<R>(ui: &mut Ui, tone: Tone, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    let pad = space::S as i8;
    let r = egui::Frame::new()
        .fill(T.field)
        .corner_radius(CornerRadius::same(radius::MD))
        .inner_margin(Margin { left: pad + INSET_BAR_W as i8, right: pad, top: pad, bottom: pad })
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui)
        });
    let rect = r.response.rect;
    let bar = egui::Rect::from_min_max(rect.min, egui::pos2(rect.min.x + INSET_BAR_W, rect.max.y));
    let rr = radius::MD;
    ui.painter().rect_filled(bar, CornerRadius { nw: rr, sw: rr, ne: 0, se: 0 }, tone_color(tone));
    r
}

/// A form row: the label in a fixed 120 px column, the control(s) after it.
/// Every unnamed input the row adds is labelled by the label for AccessKit.
pub fn form_row<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        let h = layout::current().control_h;
        let label_id = ui
            .allocate_ui_with_layout(vec2(FORM_LABEL_W, h), Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_width(FORM_LABEL_W);
                ui.add(egui::Label::new(RichText::new(label).color(T.dim)).truncate()).id
            })
            .inner;
        ui.label_inputs_by(label_id, add)
    })
    .inner
}

/// The machine state as a filled pill (tone fill, tone text). One AccessKit
/// node (a status with the label), so screen readers read it once.
pub fn state_pill(ui: &mut Ui, label: &str, tone: Tone) -> Response {
    let (fill, fg, stroke) = theme::solid(tone);
    let r = egui::Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(radius::PILL))
        .inner_margin(Margin::symmetric((space::M - space::XXS) as i8, space::XXS as i8))
        .show(ui, |ui| ui.label(RichText::new(label).text_style(ty::button_lg()).color(fg)))
        .inner;
    a11y::name(&r, Role::Status, label);
    // Running → Paused → Alarm is read out as it happens.
    a11y::live(&r, false);
    r
}

/// Tint of a badge or chip fill: the tone at this strength over the surface.
pub const BADGE_TINT: f32 = 0.18;
/// Strength of a badge or chip edge.
pub const BADGE_EDGE: f32 = 0.7;

/// A small tinted label (counts, "changed", pin states). The tone is in the
/// tint and the edge; the text is always `text`, which keeps 4.5:1 on every
/// tint (small tone-coloured text on its own tint does not). Laid out as one
/// piece, so in a wrapping row it moves to the next line instead of breaking
/// its text.
pub fn badge(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let rich = RichText::new(text).color(T.text).strong().text_style(egui::TextStyle::Small);
    let galley = WidgetText::from(rich).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Small);
    let pad = vec2(space::S, space::XXS);
    let (rect, r) = ui.allocate_exact_size(galley.size() + 2.0 * pad, Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect(rect, radius::PILL, color.gamma_multiply(BADGE_TINT), Stroke::new(1.0, color.gamma_multiply(BADGE_EDGE)), egui::StrokeKind::Inside);
        p.galley(rect.min + pad, galley, T.text);
    }
    r.widget_info(|| egui::WidgetInfo::labeled(Role::Label, true, text));
    r
}

/// What the user did with a `confirm_modal` this frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choice {
    /// Still open.
    Open,
    /// The safe option, Escape, or a click outside.
    Safe,
    /// The risky option.
    Risky,
}

/// Text and tone of a confirm dialog.
pub struct Confirm<'a> {
    /// Stable id; one dialog per id.
    pub id: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    /// Keeps things as they are ("Keep connected"); focused when it opens.
    pub safe: &'a str,
    /// Goes ahead ("Disconnect").
    pub risky: &'a str,
    pub risky_tone: Tone,
}

/// A modal confirm dialog on a scrim. The safe button has the focus when it
/// opens, so Enter or Space never confirms the risky action by accident.
/// Call every frame while it should show; stop when the result is not
/// `Choice::Open`.
pub fn confirm_modal(ctx: &egui::Context, c: &Confirm) -> Choice {
    let id = Id::unique(("confirm_modal", c.id));
    let area = egui::Modal::default_area(id).role(Role::AlertDialog).accessible_name(c.title);
    let frame = theme::card_frame().shadow(elevation::e3()).inner_margin(Margin::same(space::L as i8));
    let mut choice = Choice::Open;
    let resp = egui::Modal::new(id).area(area).frame(frame).backdrop_color(elevation::scrim()).show(ctx, |ui| {
        ui.set_max_width(420.0);
        let t = ui.label(RichText::new(c.title).text_style(ty::heading()));
        a11y::heading(&t, 2);
        ui.add_space(space::S);
        ui.label(c.body);
        ui.add_space(space::L);
        ui.horizontal(|ui| {
            let safe = tone_btn(ui, c.safe, Tone::Neutral, true);
            if newly_open(ui.ctx(), id) {
                safe.request_focus();
            }
            ui.add_space(space::L);
            let risky = tone_btn(ui, c.risky, c.risky_tone, true);
            if safe.clicked() {
                choice = Choice::Safe;
            } else if risky.clicked() {
                choice = Choice::Risky;
            }
        });
    });
    if choice == Choice::Open && resp.should_close() {
        choice = Choice::Safe;
    }
    if choice != Choice::Open {
        ctx.data_mut(|d| d.remove::<u64>(id));
    }
    choice
}

/// Whether the dialog `id` opens this pass: it was not shown in the pass
/// before. Call once per pass while it shows. A caller that drops a dialog
/// without a choice (its gate closed) still gets the focus on the safe
/// button the next time it opens (L-3).
pub fn newly_open(ctx: &egui::Context, id: Id) -> bool {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| {
        let last = d.get_temp::<u64>(id);
        d.insert_temp(id, pass);
        last.is_none_or(|l| l + 1 < pass)
    })
}

/// The toast of a change that can be taken back for a few seconds (what
/// Undo does is kept by the caller).
#[derive(Clone, Debug)]
pub struct UndoToast {
    pub text: String,
    pub at: Instant,
}

impl UndoToast {
    pub fn new(text: impl Into<String>) -> UndoToast {
        UndoToast { text: text.into(), at: Instant::now() }
    }

    pub fn expired(&self, now: Instant) -> bool {
        now.duration_since(self.at).as_secs_f32() >= UNDO_SECS
    }
}

/// What happened to an undo toast this frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UndoAction {
    None,
    Undo,
    Dismiss,
}

/// Draws one undo toast: text, an Undo button (off when `undo` is closed,
/// with its reason) and a close button.
pub fn undo_toast(ui: &mut Ui, t: &UndoToast, width: f32, undo: &crate::app::gate::Gate) -> UndoAction {
    let mut action = UndoAction::None;
    let r = egui::Frame::new()
        .fill(T.panel)
        .stroke(Stroke::new(1.0, T.border))
        .corner_radius(CornerRadius::same(radius::LG))
        .inner_margin(Margin { left: space::M as i8 + INSET_BAR_W as i8, right: space::S as i8, top: space::S as i8, bottom: space::S as i8 })
        .shadow(elevation::e2())
        .show(ui, |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(RichText::new(&t.text).color(T.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_btn(ui, Icon::Close, "Dismiss notification", true).clicked() {
                        action = UndoAction::Dismiss;
                    }
                    if undo.explain(btn_sm(ui, "Undo", undo.allowed())).clicked() {
                        action = UndoAction::Undo;
                    }
                });
            });
        })
        .response;
    let bar = egui::Rect::from_min_max(r.rect.min, egui::pos2(r.rect.min.x + INSET_BAR_W, r.rect.max.y));
    let rr = radius::LG;
    ui.painter().rect_filled(bar, CornerRadius { nw: rr, sw: rr, ne: 0, se: 0 }, T.accent);
    a11y::live(&r, false);
    action
}
