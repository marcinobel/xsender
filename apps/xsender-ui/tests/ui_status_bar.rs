//! Status bar and top bar fixes (UI plan 2026-12-16, card F4, finding X5):
//! the status bar never overlaps itself, the "Off: …" rules warning and the
//! agents mode are never covered, readings drop in a set order at narrow
//! widths, the link dot is not green at rest, and emphasised text uses the
//! semibold face.

mod common;
use common::*;
use egui::accesskit::Role;
use egui::epaint::{ClippedShape, Shape};
use egui::{Color32, Rect};
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;
use serde_json::{json, Value};
use xsender_core::state::{ConnState, JobState, MachineState};
use xsender_ui::app::{App, Tab};
use xsender_ui::theme::{ty, T};

type H = Harness<'static, App>;

/// The smallest window the layout supports, and a small laptop.
const SIZES: [(f32, f32); 2] = [(800.0, 900.0), (1024.0, 768.0)];
/// Room the right group keeps left of its first label: the shield or the
/// warning icon is drawn there.
const ICON_ROOM: f32 = 14.0;
/// A long but real modal-state line.
const MODAL: &str = "G0 G54 G17 G21 G90 G94 M5 M9 T0 F0 S0";

fn placed(conn: ConnState) -> MachineState {
    let mut m = machine("Idle");
    m.connection.state = conn;
    m.status.wpos = [-123.456, -234.567, -45.678];
    m.status.mpos = [-180.000, -120.000, -12.000];
    m.status.feed = 1500.0;
    m.status.spindle_rpm = 18000.0;
    m.modal = Some(MODAL.into());
    m
}

/// A status with the travel check off and agents allowed to move freely.
fn rules_off_and_agents_free(m: &MachineState) -> Value {
    let mut st = status(m);
    st["policy"]["block_out_of_bounds"] = json!(false);
    st["policy"]["agent_confirm_motion"] = json!(false);
    st
}

/// A window of this size with the jog limits off too (a config rule).
fn window(m: &MachineState, size: (f32, f32)) -> H {
    let mut h = harness_sized(Tab::Control, rules_off_and_agents_free(m), size.0, size.1);
    patch_config(&mut h, json!({ "jog": { "clamp_to_limits": false } }));
    h.run_steps(3);
    h
}

/// Is this label one of the right-hand group's (agents mode, rules off,
/// planner)?
fn is_right(label: &str) -> bool {
    label.starts_with("Agents ") || label.starts_with("Safety rules off") || label.starts_with("Planner") || label.contains(" free · RX ")
}

/// (name, rect) of every label and button in the status bar's band (its
/// top and bottom; sideways it may run out, which `assert_bar_clear`
/// catches). The name is the accessible label, else the text shown.
fn bar_labels(h: &H) -> Vec<(String, Rect)> {
    let bar = h.state().layout_rects().status_bar.expand(0.5);
    h.query_all_by(|n: &egui_kittest::kittest::AccessKitNode<'_>| {
        matches!(n.role(), Role::Label | Role::Button) && n.bounding_box().is_some_and(|b| b.y0 as f32 >= bar.min.y && b.y1 as f32 <= bar.max.y)
    })
    .map(|n| {
        let a = n.accesskit_node();
        (a.label().or_else(|| a.value()).unwrap_or_default().to_string(), n.rect())
    })
    .collect()
}

/// The status bar's labels in a window of `size`: none overlaps another,
/// each lies wholly in the window, and every left-hand label ends left of
/// the right group's first label and its icon. Returns the labels.
fn assert_bar_clear(h: &H, size: (f32, f32), what: &str) -> Vec<String> {
    let labels = bar_labels(h);
    let window = h.ctx.content_rect();
    for (l, r) in &labels {
        assert!(window.contains_rect(*r), "{what} at {size:?}: `{l}` {r:?} leaves the window {window:?}");
    }
    let named: Vec<(&str, Rect)> = labels.iter().map(|(l, r)| (l.as_str(), *r)).collect();
    for (i, (a, ra)) in named.iter().enumerate() {
        for (b, rb) in &named[i + 1..] {
            assert!(!ra.intersect(*rb).is_positive(), "{what} at {size:?}: `{a}` {ra:?} overlaps `{b}` {rb:?}");
        }
    }
    let right_start = named.iter().filter(|(l, _)| is_right(l)).map(|(_, r)| r.min.x).fold(f32::INFINITY, f32::min);
    for (l, r) in named.iter().filter(|(l, _)| !is_right(l)) {
        assert!(r.max.x + ICON_ROOM <= right_start, "{what} at {size:?}: `{l}` {r:?} reaches into the right group, which starts at {right_start}");
    }
    labels.into_iter().map(|(l, _)| l).collect()
}

fn shown(labels: &[String], want: &str) -> bool {
    labels.iter().any(|l| l == want)
}

/// The left readings drop in one order: the modal line, then MPos, then F
/// and S; WPos goes last.
fn assert_drop_order(labels: &[String], wpos: &str, mpos: &str, what: &str) {
    let (w, mp, f) = (shown(labels, wpos), shown(labels, mpos), shown(labels, "F"));
    assert!(!mp || f, "{what}: MPos shows but F and S were dropped first: {labels:?}");
    assert!(!f || w, "{what}: F and S show but WPos was dropped first: {labels:?}");
    assert!(!shown(labels, MODAL) || mp, "{what}: the modal line shows but MPos was dropped: {labels:?}");
}

#[test]
fn status_bar_never_overlaps_with_rules_off_and_agents_free() {
    for size in SIZES {
        let h = window(&placed(ConnState::Connected), size);
        let labels = assert_bar_clear(&h, size, "connected");
        assert!(shown(&labels, "Safety rules off: travel check, jog limits. Open Safety settings"), "at {size:?} the rules warning shows: {labels:?}");
        assert!(shown(&labels, "Agents move without asking"), "at {size:?} the agents mode shows: {labels:?}");
        assert!(shown(&labels, "WPos"), "at {size:?} the work position stays: {labels:?}");
        assert!(shown(&labels, "-123.456 -234.567 -45.678"), "at {size:?} the work position value stays: {labels:?}");
        assert_drop_order(&labels, "WPos", "MPos", &format!("connected at {size:?}"));
    }
}

#[test]
fn status_bar_never_overlaps_while_disconnected() {
    // Disconnected, the captions are longer ("WPos (last known)") and the
    // policy is not known: the config rule (jog limits) still shows.
    for size in SIZES {
        let h = window(&placed(ConnState::Disconnected), size);
        let labels = assert_bar_clear(&h, size, "disconnected");
        assert!(shown(&labels, "Safety rules off: jog limits. Open Safety settings"), "at {size:?} the rules warning shows: {labels:?}");
        assert!(shown(&labels, "Agents move without asking"), "at {size:?} the agents mode shows: {labels:?}");
        assert!(shown(&labels, "WPos (last known)"), "at {size:?} the work position stays: {labels:?}");
        assert_drop_order(&labels, "WPos (last known)", "MPos (last known)", &format!("disconnected at {size:?}"));
    }
}

#[test]
fn wide_status_bar_keeps_every_reading() {
    // Room enough: nothing is dropped.
    let h = window(&placed(ConnState::Connected), (1600.0, 1000.0));
    let labels = assert_bar_clear(&h, (1600.0, 1000.0), "wide");
    for want in ["WPos", "MPos", "F", "S", MODAL, "Agents move without asking"] {
        assert!(shown(&labels, want), "{want} shows at 1600 wide: {labels:?}");
    }
}

#[test]
fn narrow_status_bar_drops_machine_position_before_feed() {
    // At 800 wide, with both warnings on the right, not every reading fits:
    // MPos goes first, the work position stays.
    let h = window(&placed(ConnState::Connected), (800.0, 900.0));
    let labels = assert_bar_clear(&h, (800.0, 900.0), "narrow");
    assert!(!shown(&labels, "MPos"), "MPos is dropped at 800 wide: {labels:?}");
    assert!(shown(&labels, "WPos"), "WPos stays at 800 wide: {labels:?}");
}

// ---- The link dot ----------------------------------------------------------

/// Every shape painted this frame, with nested lists flattened.
fn flat(shapes: &[ClippedShape]) -> Vec<Shape> {
    fn walk(s: &Shape, out: &mut Vec<Shape>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            s => out.push(s.clone()),
        }
    }
    let mut out = vec![];
    for c in shapes {
        walk(&c.shape, &mut out);
    }
    out
}

/// Radius of the connection pill's link dot (`LINK_DOT_R` in the shell);
/// no other circle in the top bar has it.
const LINK_DOT_R: f32 = 4.5;

/// (fill, stroke colour) of the link dots in the top bar.
fn link_dots(h: &H) -> Vec<(Color32, Color32)> {
    let bar = h.state().layout_rects().top_bar;
    flat(&h.output().shapes)
        .into_iter()
        .filter_map(|s| match s {
            Shape::Circle(c) if bar.contains(c.center) && (c.radius - LINK_DOT_R).abs() < 0.01 => Some((c.fill, c.stroke.color)),
            _ => None,
        })
        .collect()
}

#[test]
fn link_dot_is_not_green_at_rest() {
    let h = harness(Tab::Control, status(&machine("Idle")));
    let dots = link_dots(&h);
    assert_eq!(dots.len(), 1, "one link dot: {dots:?}");
    assert_ne!(dots[0].0, T.ok, "a quiet connected machine has no green dot");
    assert_eq!(dots[0].0, T.dim, "connected: the neutral dot");
}

#[test]
fn link_dot_without_a_machine_is_a_ring() {
    // Not connected: an empty ring, so the two cases differ by shape as
    // well as by the words next to it.
    let mut m = machine("Idle");
    m.connection.state = ConnState::Disconnected;
    let h = harness(Tab::Control, status(&m));
    let dots = link_dots(&h);
    assert_eq!(dots.len(), 1, "one link dot: {dots:?}");
    assert_eq!(dots[0], (Color32::TRANSPARENT, T.dim), "not connected: a dim ring");
}

// ---- Emphasis is semibold ----------------------------------------------------

#[test]
fn distance_view_percent_is_semibold() {
    // `.strong()` only changes the colour, and the colour is set after it,
    // so the percent was not bold at all (finding X6).
    let mut m = machine("Run");
    m.job.state = JobState::Running;
    m.job.total_lines = 100;
    m.job.current_line = 50;
    let mut st = status(&m);
    st["file"] = json!({ "name": "part.nc", "revision": 1, "info": { "total_lines": 100 } });
    let mut cfg = test_config();
    cfg.big_progress = true;
    let h = harness_with_config(Tab::Control, st, 1600.0, 1000.0, cfg);
    rect_of(&h, "Distance view");
    let fams: Vec<egui::FontFamily> = flat(&h.output().shapes)
        .into_iter()
        .filter_map(|s| match s {
            Shape::Text(t) if t.galley.text() == "50%" => Some(t.galley.job.sections.iter().map(|s| s.format.font_id.family.clone()).collect::<Vec<_>>()),
            _ => None,
        })
        .flatten()
        .collect();
    assert!(!fams.is_empty(), "the distance view draws 50%");
    // The display style is monospace (steady digits while the number
    // changes), so its semibold is the mono one, as on the DRO.
    assert!(fams.iter().all(|f| *f == ty::mono_semibold()), "the big percent is semibold: {fams:?}");
}
