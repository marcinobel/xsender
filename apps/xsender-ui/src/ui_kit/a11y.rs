//! Accessibility helpers (AccessKit roles, names, live regions) and the
//! global keyboard focus ring.

use crate::theme::{layout, radius, T};
use egui::accesskit::{Live, Role};
use egui::{Context, Event, Id, Key, LayerId, Order, Rect, Response, Stroke, StrokeKind, Ui};

/// Marks a label as a heading of `level` (1 = top).
pub fn heading(r: &Response, level: usize) {
    r.ctx.accesskit_node_builder(r.id, |n| {
        n.set_role(Role::Heading);
        n.set_level(level);
    });
}

/// Marks a label as a heading of `level` and keeps `text` as its name (a
/// plain label's text is its value, which a heading role does not read).
pub fn heading_named(r: &Response, level: usize, text: &str) {
    r.ctx.accesskit_node_builder(r.id, |n| {
        n.set_role(Role::Heading);
        n.set_level(level);
        n.set_label(text.to_string());
    });
}

/// Wraps `add` in a named group, so a screen reader announces the section.
pub fn group<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    ui.scope_builder(egui::UiBuilder::new().accessibility_role(Role::Group).accessibility_label(label), add)
}

/// Makes `r` a live region: changes are read out, at once when `assertive`.
pub fn live(r: &Response, assertive: bool) {
    r.ctx.accesskit_node_builder(r.id, |n| n.set_live(if assertive { Live::Assertive } else { Live::Polite }));
}

/// Gives `r` a role and an accessible name (for icon-only controls).
pub fn name(r: &Response, role: Role, text: &str) {
    r.ctx.accesskit_node_builder(r.id, |n| {
        n.set_role(role);
        n.set_label(text.to_string());
    });
}

fn kbd_id() -> Id {
    Id::unique("ui_kit::kbd_nav")
}

fn ring_id() -> Id {
    Id::unique("ui_kit::focus_ring")
}

/// True after Tab or an arrow key moved the focus, until the next pointer
/// press ("focus-visible").
pub fn kbd_nav(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(kbd_id())).unwrap_or(false)
}

/// Updates the keyboard-navigation flag from this frame's input, then paints
/// the focus ring around the focused widget on top of everything. Call once
/// per frame, after all widgets.
pub fn focus_ring(ctx: &Context) {
    let mut kbd = kbd_nav(ctx);
    ctx.input(|i| {
        for e in &i.events {
            match e {
                Event::Key { key: Key::Tab | Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight, pressed: true, .. } => kbd = true,
                Event::PointerButton { pressed: true, .. } => kbd = false,
                _ => {}
            }
        }
    });
    ctx.data_mut(|d| d.insert_temp(kbd_id(), kbd));
    let rect = if kbd { ctx.memory(|m| m.focused()).and_then(|id| ctx.read_response(id)).map(|r| r.rect).filter(|r| r.is_positive()) } else { None };
    ctx.data_mut(|d| d.insert_temp(ring_id(), rect));
    let Some(rect) = rect else { return };
    let w = layout::current().focus_stroke;
    let ring = rect.expand(2.0 + w / 2.0);
    let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, ring_id()));
    painter.rect_stroke(ring, radius::SM + 2, Stroke::new(w, T.accent), StrokeKind::Middle);
}

/// The rect the focus ring was painted around this frame, if any.
pub fn focus_ring_rect(ctx: &Context) -> Option<Rect> {
    ctx.data(|d| d.get_temp::<Option<Rect>>(ring_id())).flatten()
}
