//! Shared widgets built on the theme tokens: buttons by tone (and the one
//! main button per card), segmented and choice controls, tabs, the one
//! sub-navigation, insets, form rows, pills, badges, the one dialog frame
//! (windows and the confirm dialog), the undo toast and tooltips that also
//! show on keyboard focus.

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
/// Check mark in front of a selected `choice`, and the gap after it.
const CHECK_SIZE: f32 = 12.0;
const CHECK_GAP: f32 = 4.0;
/// Dashes of a disabled control's edge.
const DASH: f32 = 2.0;
const DASH_GAP: f32 = 3.0;
/// Where a disabled control's edge sits between `border` (0) and `dim` (1).
const DISABLED_EDGE_MIX: f32 = 0.5;
/// The selected jog step's corner badge: the check's share of its diameter
/// and the extra width a step keeps so the badge clears the label. Its
/// radius is a density metric (`step_mark_r`); its centre sits one radius
/// inside the corner, so it stays inside the step (VD N-L1).
const STEP_MARK_CHECK: f32 = 0.75;
const STEP_MARK_ROOM: f32 = 4.0;
/// Points per rounded corner of a disabled control's edge.
const CORNER_STEPS: usize = 4;
/// Height of the countdown bar along the bottom of an undo toast.
const UNDO_BAR_H: f32 = 2.0;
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

/// A tone button with a given minimum size and label style. Disabled, the
/// label drops to the regular weight whatever the style (UI plan E4), so an
/// unavailable button does not read as a main action from a distance.
pub fn tone_btn_styled(ui: &mut Ui, text: &str, tone: Tone, enabled: bool, min: egui::Vec2, style: egui::TextStyle) -> Response {
    let id = ui.next_auto_id();
    // Hover and press shading from the previous frame's response of this button.
    let (hovered, down) = ui.ctx().read_response(id).map(|r| (r.hovered(), r.is_pointer_button_down_on())).unwrap_or_default();
    let (fill, fg, stroke) = tone_look(tone, enabled, hovered, down);
    let label = RichText::new(text).text_style(style).color(fg);
    let label = if enabled { label } else { label.family(egui::FontFamily::Proportional) };
    let b = egui::Button::new(centred(label))
        .gap(0.0)
        .fill(fill)
        .stroke(if enabled { stroke } else { Stroke::NONE })
        .corner_radius(CornerRadius::same(radius::SM))
        .min_size(min);
    // `tone_look` already paints the disabled look; egui's own disabled fade
    // would dim it a second time, below a readable contrast.
    add_unfaded(ui, b, enabled)
}

/// The label between two growing atoms, so it sits in the middle of a
/// button wider than its text whatever the surrounding layout (a top-down
/// layout would otherwise put it at the left edge). Use with `.gap(0.0)`.
fn centred<'a>(text: impl Into<WidgetText>) -> (egui::Atom<'a>, WidgetText, egui::Atom<'a>) {
    (egui::Atom::grow(), text.into(), egui::Atom::grow())
}

/// Adds `b` with egui's disabled fade switched off (the kit draws its own
/// disabled look) and, when disabled, the dashed edge.
fn add_unfaded(ui: &mut Ui, b: egui::Button, enabled: bool) -> Response {
    let alpha = ui.visuals().disabled_alpha;
    ui.visuals_mut().disabled_alpha = 1.0;
    let r = ui.add_enabled(enabled, b.wrap_mode(egui::TextWrapMode::Extend));
    ui.visuals_mut().disabled_alpha = alpha;
    if !enabled {
        disabled_edge(ui.painter(), r.rect);
    }
    r
}

/// The edge of a disabled control: dashed, so an unavailable control is
/// told apart from an available one by its edge as well as its text – also
/// in the light theme, where a neutral fill is barely darker than the bar
/// (UX-L5). Short 1 px dashes halfway between `border` and `dim`, in every
/// density, so a screen of unavailable controls stays quieter than the
/// available ones (VD M-1; WCAG's 3:1 for controls does not apply to
/// disabled ones). The dashes follow the buttons' rounded corners, so a
/// button keeps its shape when it turns off (VD L-1).
pub fn disabled_edge(p: &egui::Painter, rect: egui::Rect) {
    let pts = rounded_outline(rect.shrink(0.5), f32::from(radius::SM));
    let color = T.border.lerp_to_gamma(T.dim, DISABLED_EDGE_MIX);
    p.extend(egui::Shape::dashed_line(&pts, Stroke::new(1.0, color), DASH, DASH_GAP));
}

/// The closed outline of `r` with corners of radius `rad`, as points.
fn rounded_outline(r: egui::Rect, rad: f32) -> Vec<egui::Pos2> {
    use std::f32::consts::FRAC_PI_2;
    let rad = rad.min(r.width() / 2.0).min(r.height() / 2.0).max(0.0);
    // Corner centres, each with the angle its quarter arc starts at (y
    // points down): top left, top right, bottom right, bottom left.
    let corners = [
        (egui::pos2(r.min.x + rad, r.min.y + rad), 2.0 * FRAC_PI_2),
        (egui::pos2(r.max.x - rad, r.min.y + rad), 3.0 * FRAC_PI_2),
        (egui::pos2(r.max.x - rad, r.max.y - rad), 0.0),
        (egui::pos2(r.min.x + rad, r.max.y - rad), FRAC_PI_2),
    ];
    let mut pts: Vec<egui::Pos2> = corners
        .iter()
        .flat_map(|&(c, start)| {
            (0..=CORNER_STEPS).map(move |k| {
                let a = start + FRAC_PI_2 * k as f32 / CORNER_STEPS as f32;
                c + rad * vec2(a.cos(), a.sin())
            })
        })
        .collect();
    pts.push(pts[0]);
    pts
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

/// (fill, text, edge) of every disabled button: a quiet outline – no fill
/// and full `dim` text (at least 3:1 on the panels) – so it can still be
/// found and never looks like an available, filled control. The kit draws
/// the edge itself, dashed (`disabled_edge`); the stroke here is for egui
/// widgets that take one.
pub fn disabled_look() -> (Color32, Color32, Stroke) {
    (Color32::TRANSPARENT, T.dim, Stroke::new(1.0, T.control_border))
}

/// Adds an egui button with the shared disabled look instead of egui's
/// fade (which would dim it below 3:1).
fn plain_btn(ui: &mut Ui, b: egui::Button, enabled: bool) -> Response {
    let b = if enabled { b } else { b.fill(disabled_look().0).stroke(Stroke::NONE) };
    add_unfaded(ui, b, enabled)
}

/// `text` in `dim` when disabled (rich text keeps its other styling).
fn plain_text(text: impl Into<WidgetText>, enabled: bool) -> WidgetText {
    let t = text.into();
    if enabled { t } else { t.color(T.dim) }
}

/// One visible line saying why a group of controls is off ("Jogging is
/// off: wait until the machine stops moving"), for touch screens and
/// gloves, where the hover tooltip never shows. `what` names the group.
/// Information, not a warning: the dim colour after an info icon, so the
/// warn colour stays for what needs action (UI plan E3c). The text wraps in
/// the room left after the icon. Returns the text's response, named by the
/// line and read out politely when it changes.
pub fn off_line(ui: &mut Ui, what: &str, reason: &str) -> Response {
    let why = reason.get(..1).map(|c| c.to_lowercase() + &reason[1..]).unwrap_or_default();
    ui.horizontal_top(|ui| {
        let size = egui::TextStyle::Small.resolve(ui.style()).size;
        // The icon centred on the first line of text.
        let line_h = ui.text_style_height(&egui::TextStyle::Small);
        let (slot, _) = ui.allocate_exact_size(vec2(size, line_h), Sense::hover());
        icons::paint(ui.painter(), egui::Rect::from_center_size(slot.center(), vec2(size, size)), Icon::Info, T.dim);
        let text = RichText::new(format!("{what}: {why}")).text_style(egui::TextStyle::Small).color(T.dim);
        let r = ui.add(egui::Label::new(text).wrap());
        a11y::live(&r, false);
        r
    })
    .inner
}

/// `tone_btn_sized` with a key chord drawn in small text under the label
/// (Shop floor safety buttons). The accessible name stays the label alone;
/// the chord is the node's keyboard shortcut. Without a hint, or when the
/// button is too short for two lines, it is a plain `tone_btn_sized`.
pub fn tone_btn_hint(ui: &mut Ui, text: &str, hint: Option<&str>, tone: Tone, enabled: bool, min: egui::Vec2) -> Response {
    let Some(hint) = hint else {
        return tone_btn_sized(ui, text, tone, enabled, min);
    };
    let mut label_font = ui.style().text_styles.get(&ty::button_lg()).cloned().unwrap_or_else(|| egui::FontId::proportional(ty::BUTTON_LG));
    if !enabled {
        // Regular weight when off, as every tone button (UI plan E4).
        label_font.family = egui::FontFamily::Proportional;
    }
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
        if enabled {
            p.rect(rect, CornerRadius::same(radius::SM), fill, stroke, egui::StrokeKind::Inside);
        } else {
            disabled_edge(p, rect);
        }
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
    btn_sized(ui, text, enabled, vec2(0.0, h))
}

/// A neutral button of at least `min`, with the shared disabled look. The
/// label stays centred when `min` is wider than it.
pub fn btn_sized(ui: &mut Ui, text: impl Into<WidgetText>, enabled: bool, min: egui::Vec2) -> Response {
    plain_btn(ui, egui::Button::new(centred(plain_text(text, enabled))).gap(0.0).min_size(min), enabled)
}

/// An item of a popup or context menu (the menu's own style keeps it
/// frameless at rest), but disabled it keeps full `dim` text instead of
/// egui's fade.
pub fn menu_item(ui: &mut Ui, text: impl Into<WidgetText>, enabled: bool) -> Response {
    let alpha = ui.visuals().disabled_alpha;
    ui.visuals_mut().disabled_alpha = 1.0;
    let r = ui.add_enabled(enabled, egui::Button::new(plain_text(text, enabled)));
    ui.visuals_mut().disabled_alpha = alpha;
    r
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
/// high, with the selected look of `choice` and the shared disabled look.
pub fn toggle_btn(ui: &mut Ui, on: bool, text: &str, enabled: bool, h: f32) -> Response {
    check_selectable(ui, on, RichText::new(text), vec2(0.0, h), true, enabled)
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
/// glyph and semibold text when `on` (the fill and accent edge come from the
/// selection style). Unselected, the label is in the normal `text` colour,
/// so only a disabled option is dim (UI plan E4). The content is centred in
/// `min`. Disabled, it has the shared disabled look (dim text, dashed edge,
/// no egui fade) and keeps its check mark.
fn check_selectable(ui: &mut Ui, on: bool, text: RichText, min: egui::Vec2, framed: bool, enabled: bool) -> Response {
    let color = if enabled { T.text } else { T.dim };
    let check = egui::IdSalt::new("selected_check");
    let mut b = if on {
        let atoms = (egui::Atom::grow(), egui::Atom::custom(check, vec2(CHECK_SIZE + CHECK_GAP, CHECK_SIZE)), text.family(ty::semibold()).color(color), egui::Atom::grow());
        egui::Button::selectable(true, atoms)
    } else {
        egui::Button::selectable(false, centred(text.color(color)))
    };
    // Never break the label: in a wrapping row the whole item moves to the
    // next line (egui would otherwise shrink the text to the room left). A
    // caller that set Truncate (`segmented_fill`, fixed-width segments)
    // keeps it.
    let wrap = if ui.style().wrap_mode == Some(egui::TextWrapMode::Truncate) { egui::TextWrapMode::Truncate } else { egui::TextWrapMode::Extend };
    // A selected option keeps its frame (the soft accent fill and edge of
    // plan 1.7) also on a frameless track; unselected ones are framed only
    // when `framed`.
    b = b.gap(0.0).frame_when_inactive(framed || on).min_size(min).wrap_mode(wrap);
    if !enabled {
        b = b.fill(disabled_look().0).stroke(Stroke::NONE);
    }
    let alpha = ui.visuals().disabled_alpha;
    ui.visuals_mut().disabled_alpha = 1.0;
    // `add_enabled`, not `add_enabled_ui`: a child Ui would take the rest of
    // a wrapping row, so the item could never move to the next line.
    let mut mark_at = None;
    let r = ui.add_enabled(enabled, |ui: &mut Ui| {
        let r = b.atom_ui(ui);
        mark_at = r.rect(check);
        r.response
    });
    ui.visuals_mut().disabled_alpha = alpha;
    if let Some(rect) = mark_at {
        let mark = egui::Rect::from_min_size(egui::pos2(rect.min.x, rect.center().y - CHECK_SIZE / 2.0), vec2(CHECK_SIZE, CHECK_SIZE));
        icons::paint(ui.painter(), mark, Icon::Check, if enabled { T.accent } else { T.dim });
    }
    if !enabled && (framed || on) {
        disabled_edge(ui.painter(), r.rect);
    }
    r
}

/// Inner margin of the shared segment track, and the width of its edge.
const TRACK_PAD: f32 = space::XXS;
const TRACK_EDGE: f32 = 1.0;

/// The track under a row of segments: field fill, a 1 px border edge.
fn track() -> egui::Frame {
    egui::Frame::new()
        .fill(T.field)
        .stroke(Stroke::new(TRACK_EDGE, T.border))
        .corner_radius(CornerRadius::same(radius::MD))
        .inner_margin(Margin::same(TRACK_PAD as i8))
}

/// A row of mutually exclusive options on a shared track – the one choice
/// group. Each option is a selectable button, so AccessKit reports which one
/// is on; the selected one carries a check glyph. The group is laid out as
/// one piece: in a wrapping row it stays on one line or moves whole to the
/// next one, never breaking between options (UI plan E5a). Returns true
/// when the value changed.
pub fn segmented<V: PartialEq + Clone>(ui: &mut Ui, value: &mut V, options: &[(V, &str)]) -> bool {
    let mut changed = false;
    let h = layout::current().small_h;
    // Its real size: egui makes no button lower than `interact_size.y`.
    let size = vec2(segmented_w(ui, options.iter().map(|(_, l)| *l)), h.max(ui.spacing().interact_size.y) + 2.0 * (TRACK_PAD + TRACK_EDGE));
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        track().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = TRACK_PAD;
                for (v, label) in options {
                    let on = value == v;
                    let r = check_selectable(ui, on, RichText::new(*label), vec2(0.0, h), false, true);
                    if r.clicked() && !on {
                        *value = v.clone();
                        changed = true;
                    }
                }
            });
        });
    });
    changed
}

/// The most a `segmented` group of `labels` can take: every option as wide
/// as when selected (semibold, with the check mark), the gaps and the track.
fn segmented_w<'a>(ui: &Ui, labels: impl Iterator<Item = &'a str>) -> f32 {
    let font = egui::FontId::new(egui::TextStyle::Button.resolve(ui.style()).size, ty::semibold());
    let pad = ui.spacing().button_padding.x;
    let (mut w, mut n) = (0.0, 0.0);
    for l in labels {
        w += ui.painter().layout_no_wrap(l.to_string(), font.clone(), Color32::PLACEHOLDER).size().x + CHECK_SIZE + CHECK_GAP + 2.0 * pad;
        n += 1.0;
    }
    w + TRACK_PAD * (n - 1.0_f32).max(0.0) + 2.0 * (TRACK_PAD + TRACK_EDGE)
}

/// `segmented` stretched over the full width with equal segments, for
/// switches between steps (Rotary Setup / Zero / Make a job). Labels are
/// small and truncate instead of wrapping, so the row never grows a second
/// line. Returns true when the value changed. The Rotary steps use it; the
/// pages of a tab use `subnav`.
pub fn segmented_fill<V: PartialEq + Clone>(ui: &mut Ui, value: &mut V, options: &[(V, &str)]) -> bool {
    let picked = fill_row(ui, value, options).into_iter().zip(options).find(|(r, (v, _))| r.clicked() && v != value);
    if let Some((_, (v, _))) = picked {
        *value = v.clone();
    }
    picked.is_some()
}

/// Equal segments over the full width on the shared track, one per option,
/// `current` selected. Returns each segment's response, in order.
fn fill_row<V: PartialEq>(ui: &mut Ui, current: &V, options: &[(V, &str)]) -> Vec<Response> {
    let gap = TRACK_PAD;
    track()
        .show(ui, |ui| {
            let n = options.len().max(1) as f32;
            let room = ui.available_width() - gap * (n - 1.0);
            let small = egui::TextStyle::Small.resolve(ui.style()).size;
            // What a segment needs when selected: semibold text, the check
            // mark and the side padding.
            let needs: Vec<f32> = options
                .iter()
                .map(|(_, label)| {
                    let text = ui.fonts_mut(|f| f.layout_no_wrap(label.to_string(), egui::FontId::new(small, ty::semibold()), T.text).size().x);
                    text + CHECK_SIZE + CHECK_GAP + 2.0 * space::XS
                })
                .collect();
            let widths = segment_widths(room, &needs);
            let h = layout::current().small_h;
            // Top-aligned: a segment can be taller than `h` (its padding),
            // and a centred row would shift each one as the row grows.
            ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.spacing_mut().button_padding.x = space::XS;
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                options
                    .iter()
                    .zip(widths)
                    .map(|((v, label), w)| {
                        let text = RichText::new(*label).text_style(egui::TextStyle::Small);
                        // Every segment the same box, selected or not, so the
                        // labels share one baseline (VD-06).
                        ui.allocate_ui_with_layout(vec2(w, h), Layout::left_to_right(Align::Center), |ui| {
                            ui.set_max_width(w);
                            check_selectable(ui, v == current, text, vec2(w, h), false, true)
                        })
                        .inner
                    })
                    .collect()
            })
            .inner
        })
        .inner
}

/// Widths of a row of segments sharing `room`: equal when every segment's
/// need fits an equal share; else each gets its need plus an equal part of
/// what is left, so no label is cut while the row has room. When even the
/// needs do not fit, equal shares again (labels truncate). Never under 24.
fn segment_widths(room: f32, needs: &[f32]) -> Vec<f32> {
    let n = needs.len().max(1) as f32;
    let equal = (room / n).floor().max(24.0);
    let total: f32 = needs.iter().sum();
    if needs.iter().all(|&w| w <= equal) || total > room {
        return vec![equal; needs.len()];
    }
    let extra = (room - total) / n;
    needs.iter().map(|&w| (w + extra).floor().max(24.0)).collect()
}

/// The one sub-navigation: the pages inside a tab (Tools, Info, Settings)
/// as equal segments over the full width, the current page with the
/// selected look (soft accent fill, accent edge, semibold, check). For
/// AccessKit it is a tab list named `name` and each page a tab that reports
/// whether it is selected, named by its full label. Labels truncate rather
/// than wrap, so the row is always one line. Returns the page that was
/// clicked when it is not `current`; the caller switches (UI plan E5a).
pub fn subnav<V: PartialEq + Clone>(ui: &mut Ui, name: &str, current: &V, pages: &[(V, &str)]) -> Option<V> {
    ui.scope_builder(egui::UiBuilder::new().accessibility_role(Role::TabList).accessibility_label(name), |ui| {
        let row = fill_row(ui, current, pages);
        let mut clicked = None;
        for (r, (v, label)) in row.into_iter().zip(pages) {
            let on = v == current;
            r.ctx.accesskit_node_builder(r.id, |n| {
                n.set_role(Role::Tab);
                n.clear_toggled();
                n.set_selected(on);
                n.set_label(*label);
            });
            if r.clicked() && !on {
                clicked = Some(v.clone());
            }
        }
        clicked
    })
    .inner
}

/// The one frame of every dialog, window and modal: the card look with the
/// modal shadow (`elevation::e3`) and `space::L` padding.
pub fn dialog_frame() -> egui::Frame {
    theme::card_frame().shadow(elevation::e3()).inner_margin(Margin::same(space::L as i8))
}

/// A window in the one dialog look (UI plan E5a): `dialog_frame`, a header
/// row with `title` on the left (a level-2 heading) and a close button on
/// the right (named "Close <title>"), then `add`'s body. Shown while
/// `*open`; the close button sets it false. `place` sets the size and
/// position on the plain window (`default_size`, `fixed_pos`, `pivot`…).
/// The window is named `title` and can be dragged by its background.
/// Returns what `add` returned, or `None` when the dialog is not shown.
pub fn dialog<R>(ctx: &egui::Context, title: &str, open: &mut bool, place: impl FnOnce(egui::Window<'static>) -> egui::Window<'static>, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    if !*open {
        return None;
    }
    let window = egui::Window::new(title.to_owned()).title_bar(false).collapsible(false).frame(dialog_frame());
    let mut close = false;
    let shown = place(window).show(ctx, |ui| {
        ui.horizontal(|ui| {
            let t = ui.label(RichText::new(title).text_style(ty::title()));
            a11y::heading_named(&t, 2, title);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = icon_btn(ui, Icon::Close, &format!("Close {title}"), true).clicked();
            });
        });
        ui.add_space(space::S);
        add(ui)
    });
    if close {
        *open = false;
    }
    shown.and_then(|r| r.inner)
}

/// A card's main action: the accent tone with the large label. One per
/// card (UI plan E6): the first `main_btn` for `card` in a pass is Primary,
/// any later one for the same `card` in that pass is drawn Neutral, so a
/// card never shows two competing accent buttons. `card` is any name that
/// is the same for every button of one card ("program", "probe").
pub fn main_btn(ui: &mut Ui, card: &str, text: &str, enabled: bool) -> Response {
    let id = Id::unique(("ui_kit::main_btn", card));
    let pass = ui.ctx().cumulative_pass_nr();
    let first = ui.ctx().data_mut(|d| {
        let taken = d.get_temp::<u64>(id) == Some(pass);
        d.insert_temp(id, pass);
        !taken
    });
    tone_btn_lg(ui, text, if first { Tone::Primary } else { Tone::Neutral }, enabled)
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

/// Something done: the check icon, then `text` in `style`, both in the ok
/// colour – the one look for every "done" line (VD N-L3). Returns the
/// text's response, named by `text` alone.
pub fn done_line(ui: &mut Ui, text: &str, style: egui::TextStyle) -> Response {
    ui.horizontal(|ui| {
        let size = style.resolve(ui.style()).size;
        let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
        icons::paint(ui.painter(), rect, Icon::Check, T.ok);
        ui.label(RichText::new(text).text_style(style).color(T.ok))
    })
    .inner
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
    choice_btn(ui, selected, text, true, vec2(0.0, layout::current().small_h))
}

/// `choice` of at least `min`, with its own text styling (size, mono) and
/// the shared disabled look when `enabled` is false: a mode that stays on
/// (CW, Mist), a pick in a row (probe routine, plate corner).
pub fn choice_btn(ui: &mut Ui, selected: bool, text: impl Into<RichText>, enabled: bool, min: egui::Vec2) -> Response {
    check_selectable(ui, selected, text.into(), min, true, enabled)
}

/// A jog step: a framed option whose label keeps `color` (the warn colour
/// marks the long steps) selected or not, so the tone survives the
/// selection. Selected, it has the accent fill and edge, semibold text and
/// a small check badge on its top-right corner – the check mark of every
/// selected item, drawn where it needs no room of its own, so each step
/// ladder fits one row in the side panel (VD M-3). Size it with
/// `step_min_w`.
pub fn step_choice(ui: &mut Ui, selected: bool, text: &str, color: Color32, min: egui::Vec2) -> Response {
    let color = if color == T.dim && (selected || next_hovered(ui)) { T.text } else { color };
    let text = RichText::new(text).color(color);
    let text = if selected { text.family(ty::semibold()) } else { text };
    let b = egui::Button::selectable(selected, centred(text)).gap(0.0).frame_when_inactive(true).min_size(min).wrap_mode(egui::TextWrapMode::Extend);
    let r = ui.add(b);
    if selected {
        let mark_r = layout::current().step_mark_r;
        let c = r.rect.right_top() + vec2(-mark_r, mark_r);
        let (fill, fg, _) = theme::solid(Tone::Primary);
        let p = ui.painter();
        p.circle_filled(c, mark_r, fill);
        let side = 2.0 * mark_r * STEP_MARK_CHECK;
        icons::paint(p, egui::Rect::from_center_size(c, vec2(side, side)), Icon::Check, fg);
    }
    r
}

/// The least width of a `step_choice` showing `text` in `style`: the
/// semibold label, the padding and room for the corner badge to clear it.
pub fn step_min_w(ui: &Ui, text: &str, style: &egui::TextStyle) -> f32 {
    let size = style.resolve(ui.style()).size;
    let font = egui::FontId::new(size, ty::semibold());
    let w = ui.painter().layout_no_wrap(text.to_string(), font, Color32::PLACEHOLDER).size().x;
    w + 2.0 * ui.spacing().button_padding.x + STEP_MARK_ROOM
}

/// One option in a drop-down list: frameless and left-aligned, with the
/// check mark and semibold label of `choice` when selected. Every option
/// keeps the check mark's column, so the labels line up.
pub fn menu_option(ui: &mut Ui, selected: bool, text: impl Into<RichText>) -> Response {
    let text = text.into();
    let text = if selected { text.family(ty::semibold()) } else { text };
    let check = egui::IdSalt::new("menu_check");
    let atoms = (egui::Atom::custom(check, vec2(CHECK_SIZE + CHECK_GAP, CHECK_SIZE)), text, egui::Atom::grow());
    let r = egui::Button::selectable(selected, atoms).gap(0.0).atom_ui(ui);
    if let Some(rect) = r.rect(check).filter(|_| selected) {
        let mark = egui::Rect::from_min_size(egui::pos2(rect.min.x, rect.center().y - CHECK_SIZE / 2.0), vec2(CHECK_SIZE, CHECK_SIZE));
        icons::paint(ui.painter(), mark, Icon::Check, T.accent);
    }
    r.response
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
    // Measured in semibold, the current tab's weight: the widest a label gets.
    let width = |style: &egui::TextStyle, short: bool| -> f32 {
        let font = egui::FontId::new(style.resolve(ui.style()).size, ty::semibold());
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
                let text = if on { text.family(ty::semibold()).color(T.text) } else if next_hovered(ui) { text.color(T.text) } else { text.color(T.dim) };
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
    form_row_with(ui, label, |ui, _| add(ui))
}

/// `form_row` that also hands `add` the label's id, for a field with a hint
/// text: egui counts the hint as a name, so only an explicit
/// `labelled_by(id)` names such a field after its row label.
pub fn form_row_with<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui, egui::Id) -> R) -> R {
    ui.horizontal(|ui| {
        let h = layout::current().control_h;
        let label_id = ui
            .allocate_ui_with_layout(vec2(FORM_LABEL_W, h), Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_width(FORM_LABEL_W);
                ui.add(egui::Label::new(RichText::new(label).color(T.dim)).truncate()).id
            })
            .inner;
        ui.label_inputs_by(label_id, |ui| add(ui, label_id))
    })
    .inner
}

/// The machine state as a filled pill (tone fill, tone text). One AccessKit
/// node (a status with the label), so screen readers read it once.
pub fn state_pill(ui: &mut Ui, label: &str, tone: Tone) -> Response {
    state_pill_named(ui, label, label, tone)
}

/// `state_pill` showing `shown` ("Running 54 %") with the accessible name
/// and live text `name` ("Running"): the screen reader hears the state
/// change, not every percent (UX-L3; progress has its own announcer).
/// `ty::HEADING` in Shop floor, `ty::BUTTON_LG` at the desk (plan 1.4).
pub fn state_pill_named(ui: &mut Ui, shown: &str, name: &str, tone: Tone) -> Response {
    let (fill, fg, stroke) = theme::solid(tone);
    let style = if theme::density() == theme::Density::ShopFloor { ty::heading() } else { ty::button_lg() };
    let r = egui::Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(radius::PILL))
        .inner_margin(Margin::symmetric((space::M - space::XXS) as i8, space::XXS as i8))
        .show(ui, |ui| ui.label(RichText::new(shown).text_style(style).color(fg)))
        .inner;
    a11y::name(&r, Role::Status, name);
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
    let galley = badge_galley(ui, text);
    let pad = BADGE_PAD;
    let (rect, r) = ui.allocate_exact_size(galley.size() + 2.0 * pad, Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect(rect, radius::PILL, color.gamma_multiply(BADGE_TINT), Stroke::new(1.0, color.gamma_multiply(BADGE_EDGE)), egui::StrokeKind::Inside);
        p.galley(rect.min + pad, galley, T.text);
    }
    r.widget_info(|| egui::WidgetInfo::labeled(Role::Label, true, text));
    r
}

/// The width a `badge` showing `text` takes, for layouts that place
/// things around one.
pub fn badge_width(ui: &Ui, text: &str) -> f32 {
    badge_galley(ui, text).size().x + 2.0 * BADGE_PAD.x
}

/// Padding inside a badge.
const BADGE_PAD: egui::Vec2 = vec2(space::S, space::XXS);

/// A badge's text: small, semibold, in the text colour.
fn badge_galley(ui: &Ui, text: &str) -> std::sync::Arc<egui::Galley> {
    let rich = RichText::new(text).color(T.text).family(ty::semibold()).text_style(egui::TextStyle::Small);
    WidgetText::from(rich).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Small)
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
    let frame = dialog_frame();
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
    // The time left to undo, as a bar that shrinks along the bottom edge
    // (UX-L12); the caller repaints while undo toasts show.
    let left = undo_left(t, Instant::now());
    let inner = r.rect.shrink2(vec2(f32::from(radius::LG), 0.0));
    let track = egui::Rect::from_min_max(egui::pos2(inner.min.x, inner.max.y - UNDO_BAR_H), egui::pos2(inner.min.x + inner.width() * left, inner.max.y));
    ui.painter().rect_filled(track, 0.0, T.accent);
    a11y::live(&r, false);
    action
}

/// Share of the undo time still left at `now`: 1 when shown, 0 when it
/// expires.
pub fn undo_left(t: &UndoToast, now: Instant) -> f32 {
    (1.0 - now.duration_since(t.at).as_secs_f32() / UNDO_SECS).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::segment_widths;

    /// Review R2-m3: the three branches of `segment_widths`.
    #[test]
    fn segment_widths_equal_when_every_label_fits_a_share() {
        assert_eq!(segment_widths(300.0, &[40.0, 60.0, 90.0]), vec![100.0, 100.0, 100.0]);
    }

    #[test]
    fn segment_widths_give_a_long_label_its_need_while_the_row_has_room() {
        // 120 does not fit a share of 100; the needs (240) fit the row, and
        // the 60 left is shared out equally.
        assert_eq!(segment_widths(300.0, &[40.0, 80.0, 120.0]), vec![60.0, 100.0, 140.0]);
    }

    #[test]
    fn segment_widths_equal_again_when_the_needs_do_not_fit() {
        assert_eq!(segment_widths(300.0, &[100.0, 100.0, 150.0]), vec![100.0, 100.0, 100.0]);
    }

    #[test]
    fn segment_widths_never_under_24() {
        assert_eq!(segment_widths(30.0, &[10.0, 10.0, 10.0]), vec![24.0, 24.0, 24.0]);
        assert_eq!(segment_widths(0.0, &[]), Vec::<f32>::new());
    }
}
