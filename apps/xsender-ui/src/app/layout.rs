//! Window layout: every card, bar and anchor rect, computed once per frame
//! from the window size, so no card works out another card's position.

use crate::theme::{layout as metrics, Density};
use egui::{pos2, vec2, Align2, Id, Order, Pos2, Rect};

/// Widest view toolbar; it is centred in the free view column.
pub const TOOLBAR_W: f32 = 360.0;
/// Narrow layout: the program and view row takes this share of the height.
/// The program card still shows Run, the progress and the fit check; the
/// machine card gets the rest, so the jog pad starts in view (VD-12).
const NARROW_SPLIT: f32 = 0.34;
/// Narrow layout: the program and view row is never shorter than this.
const NARROW_SPLIT_MIN: f32 = 260.0;
/// Icons on the collapsed machine panel rail: "Show panel" and one per tab.
pub const RAIL_ITEMS: usize = 7;

/// Height of the collapsed panel's icon rail.
fn rail_h(i: &LayoutInput) -> f32 {
    let m = metrics::of(i.density);
    let pad = (m.rail_w - m.small_h).max(0.0);
    RAIL_ITEMS as f32 * (m.small_h + crate::theme::space::XS) + pad
}

/// What the layout depends on besides the window size.
#[derive(Clone, Copy, Debug)]
pub struct LayoutInput {
    pub full: Rect,
    /// Stacked tablet layout (see `display::narrow`).
    pub narrow: bool,
    /// Height of the docked console card; 0 when it is not docked (popped
    /// out, or the narrow layout).
    pub console_h: f32,
    /// The machine panel is collapsed.
    pub panel_hidden: bool,
    pub density: Density,
}

/// Where everything goes this frame. Empty rects (`Rect::NOTHING`) are parts
/// the current layout does not show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutRects {
    pub top_bar: Rect,
    /// State colour band under the top bar.
    pub rail: Rect,
    pub status_bar: Rect,
    /// The 3D view canvas; the cards float over it.
    pub view: Rect,
    /// View toolbar slot, centred in the free view column.
    pub toolbar: Rect,
    pub program: Rect,
    /// Machine card; a thin strip at the right when the panel is hidden.
    pub machine: Rect,
    pub console: Rect,
    /// Narrow layout only: pinned bottom safety bar.
    pub action_bar: Rect,
    /// Where toasts stack from, and which corner of the stack sits there.
    pub toast_anchor: Pos2,
    pub toast_pivot: Align2,
    /// Centre-top of the alert banner.
    pub banner_anchor: Pos2,
}

impl LayoutRects {
    /// The rects that must never overlap (the view is underneath them all).
    pub fn solid(&self) -> [(&'static str, Rect); 8] {
        [
            ("top bar", self.top_bar),
            ("rail", self.rail),
            ("status bar", self.status_bar),
            ("toolbar", self.toolbar),
            ("program", self.program),
            ("machine", self.machine),
            ("console", self.console),
            ("action bar", self.action_bar),
        ]
    }
}

pub fn layout(i: LayoutInput) -> LayoutRects {
    let m = metrics::of(i.density);
    let f = i.full;
    let g = m.gutter;
    let top_bar = Rect::from_min_size(f.min, vec2(f.width(), m.bar_h));
    let rail = Rect::from_min_size(pos2(f.min.x, top_bar.max.y), vec2(f.width(), m.rail_h));
    let status_bar = Rect::from_min_max(pos2(f.min.x, f.max.y - m.status_h), f.max);
    let view = Rect::from_min_max(pos2(f.min.x, top_bar.max.y), pos2(f.max.x, status_bar.min.y));
    let top = rail.max.y + g;
    if i.narrow {
        narrow(i, top_bar, rail, status_bar, view, top)
    } else {
        wide(i, top_bar, rail, status_bar, view, top)
    }
}

fn toolbar_in(left: f32, right: f32, top: f32, h: f32) -> Rect {
    let w = TOOLBAR_W.min((right - left).max(0.0));
    let cx = (left + right) / 2.0;
    Rect::from_min_size(pos2(cx - w / 2.0, top), vec2(w, h))
}

fn toolbar_h(i: &LayoutInput) -> f32 {
    metrics::of(i.density).control_h + crate::theme::space::S
}

fn wide(i: LayoutInput, top_bar: Rect, rail: Rect, status_bar: Rect, view: Rect, top: f32) -> LayoutRects {
    let m = metrics::of(i.density);
    let (f, g) = (i.full, m.gutter);
    let bottom = status_bar.min.y - g;
    let program = Rect::from_min_max(pos2(f.min.x + g, top), pos2(f.min.x + g + m.left_w, bottom));
    let machine_w = if i.panel_hidden { m.rail_w } else { m.right_w };
    let machine = Rect::from_min_max(pos2(f.max.x - g - machine_w, top), pos2(f.max.x - g, if i.panel_hidden { (top + rail_h(&i)).min(bottom) } else { bottom }));
    let (left, right) = (program.max.x + g, machine.min.x - g);
    let toolbar = toolbar_in(left, right, top, toolbar_h(&i));
    let console = if i.console_h > 0.0 {
        Rect::from_min_max(pos2(left, bottom - i.console_h), pos2(right, bottom))
    } else {
        Rect::NOTHING
    };
    LayoutRects {
        top_bar,
        rail,
        status_bar,
        view,
        toolbar,
        program,
        machine,
        console,
        action_bar: Rect::NOTHING,
        toast_anchor: pos2(right, toolbar.max.y + g),
        toast_pivot: Align2::RIGHT_TOP,
        banner_anchor: pos2((left + right) / 2.0, toolbar.max.y + g),
    }
}

fn narrow(i: LayoutInput, top_bar: Rect, rail: Rect, status_bar: Rect, view: Rect, top: f32) -> LayoutRects {
    let m = metrics::of(i.density);
    let (f, g) = (i.full, m.gutter);
    let action_bar = Rect::from_min_max(pos2(f.min.x, status_bar.min.y - m.action_bar_h), pos2(f.max.x, status_bar.min.y));
    // The program row keeps its height when the bars above it grow (Shop
    // floor's top bar is taller), so its current-line row is not cut
    // (plan B2d); the machine card gives the room.
    let desk = metrics::of(Density::Comfortable);
    let taller_bars = (m.bar_h + m.rail_h - desk.bar_h - desk.rail_h).max(0.0);
    let split = (f.min.y + (f.height() * NARROW_SPLIT).max(NARROW_SPLIT_MIN) + taller_bars).min(action_bar.min.y - g);
    let program_w = super::display::narrow_program_width(f) - g;
    let program = Rect::from_min_max(pos2(f.min.x + g, top), pos2(f.min.x + g + program_w, split - g / 2.0));
    let lower = split + g / 2.0;
    let machine = if i.panel_hidden {
        Rect::from_min_max(pos2(f.max.x - g - m.rail_w, lower), pos2(f.max.x - g, (lower + rail_h(&i)).min(action_bar.min.y - g)))
    } else {
        Rect::from_min_max(pos2(f.min.x + g, lower), pos2(f.max.x - g, action_bar.min.y - g))
    };
    let (left, right) = (program.max.x + g, f.max.x - g);
    let toolbar = toolbar_in(left, right, top, toolbar_h(&i));
    LayoutRects {
        top_bar,
        rail,
        status_bar,
        view,
        toolbar,
        program,
        machine,
        console: Rect::NOTHING,
        action_bar,
        // Under the toolbar like the wide layout: above the action bar they
        // would cover the jog pad and the DRO (UX-L6).
        toast_anchor: pos2(right, toolbar.max.y + g),
        toast_pivot: Align2::RIGHT_TOP,
        banner_anchor: pos2((left + right) / 2.0, toolbar.max.y + g),
    }
}

/// A floating card fixed to `rect`: the width and height never change with
/// the content (min and max are both set) and anything larger is clipped.
/// `name` is the card's accessible name.
pub fn card<R>(ctx: &egui::Context, id: &str, name: &str, rect: Rect, frame: egui::Frame, add: impl FnOnce(&mut egui::Ui) -> R) -> Option<R> {
    if !rect.is_positive() {
        return None;
    }
    let m = frame.total_margin();
    let content = Rect::from_min_max(rect.min + m.left_top(), rect.max - m.right_bottom());
    let area = egui::Area::new(Id::unique(id)).fixed_pos(rect.min).constrain(false).order(Order::Middle).accessible_name(name);
    let r = area.show(ctx, |ui| {
        // The frame is painted at the fixed rect, not around the content, so
        // wide content is clipped instead of stretching the card.
        ui.painter().add(frame.paint(content));
        let clip = frame.fill_rect(content).intersect(ui.clip_rect());
        let mut body = ui.new_child(egui::UiBuilder::new().max_rect(content).layout(egui::Layout::top_down(egui::Align::Min)));
        body.set_clip_rect(clip);
        let inner = add(&mut body);
        ui.expand_to_include_rect(rect);
        // Give the named card node its bounds, so assistive tools (and the
        // layout tests) can find where it is.
        ui.ctx().accesskit_node_builder(ui.unique_id(), |n| {
            n.set_bounds(egui::accesskit::Rect { x0: rect.min.x.into(), y0: rect.min.y.into(), x1: rect.max.x.into(), y1: rect.max.y.into() });
        });
        inner
    });
    Some(r.inner)
}

/// The scrolling body of a card: everything after the pinned header.
pub fn card_body<R>(ui: &mut egui::Ui, id_salt: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let out = egui::ScrollArea::vertical().id_salt(id_salt).auto_shrink([false, false]).show(ui, add);
    scroll_fade(ui, out.inner_rect, out.state.clamped_offset().y, out.content_size.y);
    out.inner
}

/// Height of the fade at the bottom of a scroll body that has more below;
/// a row under it reads as cut.
pub const FADE_H: f32 = 24.0;
/// Steps of the fade (alpha bands).
const FADE_STEPS: usize = 8;

/// Paints a fade into the panel colour along the bottom of `rect` while the
/// content goes on below it, so a cut-off row reads as "more below".
pub fn scroll_fade(ui: &egui::Ui, rect: Rect, offset_y: f32, content_h: f32) {
    if offset_y + rect.height() >= content_h - 1.0 {
        return;
    }
    let p = ui.painter().with_clip_rect(rect);
    let band = FADE_H / FADE_STEPS as f32;
    for i in 0..FADE_STEPS {
        let top = rect.max.y - FADE_H + band * i as f32;
        let alpha = (i + 1) as f32 / FADE_STEPS as f32;
        let r = Rect::from_min_max(egui::pos2(rect.min.x, top), egui::pos2(rect.max.x, top + band));
        p.rect_filled(r, 0.0, crate::theme::T.panel.gamma_multiply(alpha * 0.9));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(w: f32, h: f32, narrow: bool) -> LayoutInput {
        LayoutInput { full: Rect::from_min_size(Pos2::ZERO, vec2(w, h)), narrow, console_h: if narrow { 0.0 } else { 190.0 }, panel_hidden: false, density: Density::Comfortable }
    }

    #[test]
    fn wide_cards_use_the_token_widths() {
        let r = layout(input(1600.0, 1000.0, false));
        let m = metrics::of(Density::Comfortable);
        assert_eq!(r.program.width(), m.left_w);
        assert_eq!(r.machine.width(), m.right_w);
        assert_eq!(r.machine.max.x, 1600.0 - m.gutter);
        assert_eq!(r.top_bar.height(), m.bar_h);
        assert!(r.console.min.x >= r.program.max.x && r.console.max.x <= r.machine.min.x);
    }

    #[test]
    fn hidden_panel_leaves_a_strip() {
        let mut i = input(1600.0, 1000.0, false);
        i.panel_hidden = true;
        let r = layout(i);
        assert_eq!(r.machine.width(), metrics::of(Density::Comfortable).rail_w);
    }

    #[test]
    fn narrow_stacks_the_machine_card_above_the_action_bar() {
        let r = layout(input(800.0, 900.0, true));
        assert!(r.machine.min.y > r.program.max.y);
        assert!(r.machine.max.y < r.action_bar.min.y);
        assert_eq!(r.console, Rect::NOTHING);
    }
}
