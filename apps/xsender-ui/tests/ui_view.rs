//! Window tests: the 3D view (draws the program, preset views, zoom, cycle,
//! progress colours, live move, hide cut lines, colours per tool, laser dot, 3D
//! background, lightweight levels, file name, reading note).

mod common;
use common::*;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use xsender_core::state::JobState;
use xsender_ui::app::Tab;
use xsender_ui::viewport::{View, VisMode};

const GCODE: &str = "G21 G90\nT1 M6\nG0 X0 Y0\nG1 X10 F500\nG1 Y10\nT2 M6\nG1 X0\nG1 Y0\nM30\n";

fn loaded(state: &str, line: usize) -> egui_kittest::Harness<'static, xsender_ui::app::App> {
    let mut m = machine(state);
    m.job.state = if state == "Run" { JobState::Running } else { JobState::Loaded };
    m.job.current_line = line;
    let mut h = harness(Tab::Control, status(&m));
    h.state().be.shared.lock().unwrap().slots.insert("canned:file_text".into(), json!({ "text": GCODE, "revision": 7 }));
    let mut st = status(&m);
    st["file"] = json!({ "name": "square.nc", "revision": 7 });
    set_status(&mut h, st);
    h.run_steps(2);
    h
}

#[test]
fn draws_the_program_with_progress_tool_colours_and_name() {
    let mut h = loaded("Run", 6);
    let v = h.state().viewport();
    assert_eq!(v.drawn, 5, "five moves");
    assert_eq!(v.drawn_done, 3, "lines before 6 are done");
    assert_eq!(v.drawn_live, 0, "line 6 is a tool change, not a move");
    assert_eq!(v.tool_style, "end_mill");
    assert_eq!(h.get_all_by_label("square.nc").count(), 2, "program card and view toolbar");
    let bar = rect_of(&h, "View toolbar");
    let in_bar = h.get_all_by_label("square.nc").filter(|n| bar.contains_rect(n.rect())).count();
    assert_eq!(in_bar, 1, "the file name is the toolbar's first item");
    // The move running now is drawn on top in the accent.
    let mut m = machine("Run");
    m.job.state = JobState::Running;
    m.job.current_line = 7;
    let mut st = status(&m);
    st["file"] = json!({ "name": "square.nc", "revision": 7 });
    set_status(&mut h, st.clone());
    assert_eq!(h.state().viewport().drawn_live, 1);
    st["machine"]["job"]["current_line"] = json!(6);
    set_status(&mut h, st);
    // Hide lines already cut.
    patch_config(&mut h, json!({ "vis_hide_done": true }));
    let v = h.state().viewport();
    assert_eq!((v.drawn, v.drawn_done), (2, 0));
    patch_config(&mut h, json!({ "vis_light_theme": true }));
    assert!(h.state().viewport().light_theme);
}

#[test]
fn view_buttons_zoom_cycle_and_options() {
    let mut h = loaded("Idle", 0);
    // Nothing cut yet: tool 1 and tool 2 each get a colour.
    let with_tools = h.state().viewport().colours;
    patch_config(&mut h, json!({ "vis_tool_colours": false }));
    assert_eq!(with_tools, h.state().viewport().colours + 1, "one extra colour for tool 2");
    h.get_by_label("Left").click();
    h.run_steps(2);
    assert_eq!(h.state().viewport().current, View::Left);
    let z = h.state().viewport().zoom();
    h.get_by_label("Zoom in").click();
    h.run_steps(2);
    assert!(h.state().viewport().zoom() > z * 1.2);
    h.get_by_label("Zoom out").click();
    h.run_steps(2);
    assert!((h.state().viewport().zoom() - z).abs() < z * 0.01);
    patch_config(&mut h, json!({ "shortcuts": { "view_cycle": "Ctrl+K" } }));
    chord(&mut h, egui::Modifiers::CTRL, egui::Key::K);
    assert_eq!(h.state().viewport().current, View::Right);
    h.get_by_label("View options").click();
    h.run_steps(2);
    h.get_by_label("Hide lines already cut").click();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "vis_hide_done": true } }));
    if h.query_by_label("Nothing").is_none() {
        h.get_by_label("View options").click();
        h.run_steps(2);
    }
    h.get_by_label("Nothing").click();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "vis_light_level": "off" } }));
}

#[test]
fn lightweight_levels_and_laser_dot() {
    let mut h = loaded("Idle", 0);
    h.state_mut().viewport_mut().lightweight = true;
    h.run_steps(2);
    assert_eq!(h.state().viewport().mode(), VisMode::Light);
    assert_eq!(h.state().viewport().drawn, 0, "box only");
    patch_config(&mut h, json!({ "vis_light_level": "off" }));
    assert_eq!(h.state().viewport().mode(), VisMode::Off);
    h.get_by_label("View is off (lightweight mode)");
    h.state_mut().viewport_mut().lightweight = false;
    let mut m = machine("Idle");
    m.settings.insert(32, "1".into());
    let mut st = status(&m);
    st["file"] = json!({ "name": "square.nc", "revision": 7 });
    set_status(&mut h, st);
    assert_eq!(h.state().viewport().tool_style, "laser_dot");
}

#[test]
fn reading_note_while_the_program_loads() {
    let mut st = status(&machine("Idle"));
    st["file"] = json!({ "name": "big.nc", "revision": 3 });
    let h = harness(Tab::Control, st);
    h.get_by_label("Reading the program…");
    let _ = Role::Button;
}

#[test]
fn mouse_rotates_pans_and_zooms() {
    let mut h = loaded("Idle", 0);
    // An empty spot of the view, away from the cards.
    let at = egui::pos2(800.0, 600.0);
    let drag = |h: &mut egui_kittest::Harness<'static, xsender_ui::app::App>, button: egui::PointerButton| {
        h.event(egui::Event::PointerMoved(at));
        h.run_steps(1);
        h.event(egui::Event::PointerButton { pos: at, button, pressed: true, modifiers: Default::default() });
        h.run_steps(1);
        for i in 1..=5 {
            h.event(egui::Event::PointerMoved(at + egui::vec2(10.0 * i as f32, 6.0 * i as f32)));
            h.run_steps(1);
        }
        h.event(egui::Event::PointerButton { pos: at + egui::vec2(50.0, 30.0), button, pressed: false, modifiers: Default::default() });
        h.run_steps(2);
    };
    let (y0, p0, pan0) = h.state().viewport().camera();
    drag(&mut h, egui::PointerButton::Primary);
    let (y1, p1, pan1) = h.state().viewport().camera();
    assert!(y1 != y0 && p1 != p0, "left drag turns the view");
    assert_eq!(pan1, pan0);
    drag(&mut h, egui::PointerButton::Secondary);
    let (y2, _, pan2) = h.state().viewport().camera();
    assert_eq!(y2, y1, "right drag does not turn");
    assert!(pan2 != pan1, "right drag moves the view");
    let z = h.state().viewport().zoom();
    h.event(egui::Event::PointerMoved(at));
    h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, 120.0), modifiers: Default::default(), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel });
    h.run_steps(10);
    assert!(h.state().viewport().zoom() > z, "wheel zooms in");
}
