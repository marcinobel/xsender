//! Headless window harness: the app runs with an offline backend, the test sets
//! the machine status and reads back the operations the window asked for.
#![allow(dead_code)]

use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use serde_json::{json, Value};
use xsender_core::state::{ConnState, MachineState};
use xsender_ui::app::{App, Tab};
use xsender_ui::backend::Backend;

pub fn machine(state: &str) -> MachineState {
    let mut m = MachineState::default();
    m.connection.state = ConnState::Connected;
    m.connection.target = Some(xsender_core::Target::Tcp { address: "127.0.0.1:23".into() });
    m.status.state = state.into();
    m.status.homed = true;
    for (k, v) in [(130, "300"), (131, "300"), (132, "100"), (22, "1"), (20, "1"), (110, "3000")] {
        m.settings.insert(k, v.into());
    }
    m
}

pub fn status(m: &MachineState) -> Value {
    json!({
        "machine": m,
        "file": null,
        "zeroed_since_home": [false, false, false],
        "approvals": [],
        "policy": { "agent_confirm_motion": true, "require_homing": false, "block_out_of_bounds": true, "agent_max_jog_mm": 100.0, "approval_timeout_s": 300 },
    })
}

pub fn harness(tab: Tab, status: Value) -> Harness<'static, App> {
    harness_sized(tab, status, 1600.0, 1000.0)
}

/// The window at a given size (points).
pub fn harness_sized(tab: Tab, status: Value, w: f32, h: f32) -> Harness<'static, App> {
    harness_with_config(tab, status, w, h, test_config())
}

/// The daemon's settings for a test window: the defaults, with "Reduce
/// motion" chosen (off), so the window does not copy the test machine's
/// operating-system setting into it.
pub fn test_config() -> xsender_core::config::Config {
    xsender_core::config::Config { reduce_motion: Some(false), ..Default::default() }
}

/// The window at a given size, with these daemon settings from its first
/// frame on (for settings the window reads once, at start).
pub fn harness_with_config(tab: Tab, status: Value, w: f32, h: f32, cfg: xsender_core::config::Config) -> Harness<'static, App> {
    let cfg = serde_json::to_value(cfg).unwrap();
    let mut h = Harness::builder().with_size(egui::vec2(w, h)).build_eframe(move |cc| {
        let be = Backend::offline(cc.egui_ctx.clone());
        {
            let mut s = be.shared.lock().unwrap();
            s.status = Some(status);
            s.slots.insert("config".into(), cfg.clone());
            s.slots.insert("canned:config_get".into(), cfg);
            // The controller answers `$G` in mm, as after a reset.
            s.slots.insert("canned:console_send".into(), parser_state("G21"));
        }
        App::with_backend(&cc.egui_ctx, be, tab, None)
    });
    h.run_steps(3);
    h
}

/// The controller's answer to `$G` with these units ("G20" or "G21").
pub fn parser_state(units: &str) -> Value {
    json!({ "reply": [format!("[GC:G0 G54 G17 {units} G90 G94 M5 M9 T0 F0 S0]"), "ok"] })
}

/// From now on the controller answers `$G` with these units (`None`: no
/// answer, as from a link that dropped).
pub fn controller_units(h: &Harness<'static, App>, units: Option<&str>) {
    let mut s = h.state().be.shared.lock().unwrap();
    match units {
        Some(u) => s.slots.insert("canned:console_send".into(), parser_state(u)),
        None => s.slots.remove("canned:console_send"),
    };
}

pub fn set_status(h: &mut Harness<'static, App>, status: Value) {
    h.state().be.shared.lock().unwrap().status = Some(status);
    h.run_steps(2);
}

pub fn recorded(h: &Harness<'static, App>) -> Vec<(String, Value)> {
    h.state().be.shared.lock().unwrap().recorded.clone()
}

pub fn clear(h: &Harness<'static, App>) {
    h.state().be.shared.lock().unwrap().recorded.clear();
}

/// The last call to `op`, or panic with what was recorded.
pub fn last(h: &Harness<'static, App>, op: &str) -> Value {
    let r = recorded(h);
    r.iter().rev().find(|(o, _)| o == op).map(|(_, a)| a.clone()).unwrap_or_else(|| panic!("no `{op}` call; recorded: {r:?}"))
}

/// Changes xsender settings as the daemon would after `config_set` (merge).
pub fn patch_config(h: &mut Harness<'static, App>, patch: Value) {
    {
        let mut s = h.state().be.shared.lock().unwrap();
        let cfg = s.slots.get_mut("config").unwrap();
        merge(cfg, &patch);
    }
    h.run_steps(2);
}

fn merge(a: &mut Value, b: &Value) {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                merge(a.entry(k.clone()).or_insert(Value::Null), v);
            }
        }
        (a, b) => *a = b.clone(),
    }
}

/// All recorded calls to `op`.
pub fn calls(h: &Harness<'static, App>, op: &str) -> Vec<Value> {
    recorded(h).into_iter().filter(|(o, _)| o == op).map(|(_, a)| a).collect()
}

/// Presses a key chord (down and up) and lets the window react.
pub fn chord(h: &mut Harness<'static, App>, mods: egui::Modifiers, key: egui::Key) {
    h.key_press_modifiers(mods, key);
    h.run_steps(3);
}

/// Drags the number field `label` (a `SpinButton`) 120 points to the
/// right with the mouse, as a stray drag would.
pub fn drag_field(h: &mut Harness<'static, App>, label: &str) {
    use egui::{Event, Modifiers, PointerButton};
    let r = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, label).rect();
    let (from, to) = (r.center(), r.center() + egui::vec2(120.0, 0.0));
    h.event(Event::PointerMoved(from));
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(1);
    h.event(Event::PointerMoved(to));
    h.run_steps(1);
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

/// Screen rect of the node with this exact accessible name.
pub fn rect_of(h: &Harness<'static, App>, label: &str) -> egui::Rect {
    h.get_by_label(label).rect()
}

/// Panics when any two named rects overlap. Empty rects (parts the layout
/// does not show) are skipped; touching edges do not count.
pub fn assert_no_overlap(rects: &[(&str, egui::Rect)]) {
    let shown: Vec<&(&str, egui::Rect)> = rects.iter().filter(|(_, r)| r.is_positive()).collect();
    for (i, (a, ra)) in shown.iter().enumerate() {
        for (b, rb) in &shown[i + 1..] {
            let overlap = ra.intersect(*rb);
            assert!(!overlap.is_positive(), "{a} {ra:?} overlaps {b} {rb:?}");
        }
    }
}

/// Controls whose right edge passes the machine card's edge (they would be
/// clipped and could not be clicked). Controls below the card count too:
/// they scroll into view, but not sideways.
pub fn clipped_controls(h: &Harness<'static, App>) -> Vec<String> {
    clipped_in(h, "Machine panel")
}

/// Like `clipped_controls`, for the card with this accessible name.
pub fn clipped_in(h: &Harness<'static, App>, card: &str) -> Vec<String> {
    let card = rect_of(h, card);
    let edge = card.max.x;
    let interactive = |r: egui::accesskit::Role| {
        use egui::accesskit::Role::*;
        matches!(r, Button | CheckBox | TextInput | SpinButton | ComboBox | Tab | Slider | RadioButton)
    };
    h.query_all_by(move |n: &egui_kittest::kittest::AccessKitNode<'_>| {
        interactive(n.role()) && n.bounding_box().is_some_and(|b| b.x0 as f32 >= card.min.x && (b.x0 as f32) < edge && b.y0 as f32 >= card.min.y && b.x1 as f32 > edge + 0.5)
    })
    .map(|n| { use egui_kittest::kittest::NodeT; format!("{:?} {:?} {:?}", n.accesskit_node().role(), n.accesskit_node().label(), n.rect()) })
    .collect()
}


/// The node with this exact accessible name inside the card or bar named
/// `within` – for labels that also show elsewhere, such as "Stop job" in the
/// program card and in the top bar's safety cluster.
pub fn get_within<'h>(h: &'h Harness<'static, App>, within: &str, label: &str) -> egui_kittest::Node<'h> {
    let area = rect_of(h, within).expand(0.5);
    let want = label.to_string();
    let mut hits: Vec<_> = h
        .query_all_by(move |n: &egui_kittest::kittest::AccessKitNode<'_>| {
            n.label().as_deref() == Some(want.as_str()) && n.bounding_box().is_some_and(|b| area.contains(egui::pos2(b.x0 as f32, b.y0 as f32)) && area.contains(egui::pos2(b.x1 as f32, b.y1 as f32)))
        })
        .collect();
    assert_eq!(hits.len(), 1, "expected one `{label}` inside `{within}`");
    hits.remove(0)
}

/// The control `label` inside `within`, as a person meets it: a button,
/// switched on, and wholly inside the window (not cut off or pushed out).
/// Returns its rect.
pub fn live_button(h: &Harness<'static, App>, within: &str, label: &str) -> egui::Rect {
    use egui_kittest::kittest::NodeT;
    let n = get_within(h, within, label);
    let a = n.accesskit_node();
    assert_eq!(a.role(), egui::accesskit::Role::Button, "`{label}` in `{within}` is a button");
    assert!(!a.is_disabled(), "`{label}` in `{within}` is switched on");
    let r = n.rect();
    let window = h.ctx.content_rect();
    assert!(window.contains_rect(r), "`{label}` {r:?} is inside the window {window:?}");
    r
}

/// Scrolls the control named `label` into view and lets egui's scroll
/// animation finish, so a following click lands where the control is.
pub fn reveal(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_label(label).scroll_to_me();
    h.run_steps(6);
}

/// Opens a Settings page through the page picker (the combo at the top of
/// the Settings tab), as a person would.
pub fn settings_page(h: &mut Harness<'static, App>, page: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Settings page").click();
    h.run_steps(2);
    // The open list is drawn last; the page may share a name with a filter
    // chip on the page below (Firmware has a "General" group).
    let item = h.get_all_by_role_and_label(egui::accesskit::Role::Button, page).last().unwrap_or_else(|| panic!("no `{page}` in the page list"));
    item.click();
    h.run_steps(3);
}
