//! Window tests: look, size, motion, layout, close guard, keep awake,
//! screen-reader announcements, tips, tooltips, focus and the tools hub.

mod common;
use common::*;
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use xsender_core::state::{AlarmInfo, ConnState, JobState, MachineState};
use xsender_ui::app::Tab;

fn running(line: usize) -> MachineState {
    let mut m = machine("Run");
    m.job.state = JobState::Running;
    m.job.total_lines = 100;
    m.job.current_line = line;
    m
}

/// Picks `label` in the Size drop-down. Fix round 2 (review "Re-review
/// UX" m5) asked for "a drop-down for Size": seven chips did not fit the
/// side panel. The pick and what it saves are as before.
fn pick_size(h: &mut egui_kittest::Harness<'static, xsender_ui::app::App>, label: &str) {
    let size = h.query_all_by_role(Role::ComboBox).find(|n| n.accesskit_node().label().is_some_and(|l| l.starts_with("Size: "))).expect("no Size drop-down");
    size.click();
    h.run_steps(2);
    // The list scrolls: bring the size into view, then click it as a person
    // would (the click also closes the list).
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no `{label}` in the Size list")).scroll_to_me();
    h.run_steps(4);
    h.get_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no `{label}` in the Size list")).click();
}

fn prefs(m: &MachineState) -> egui_kittest::Harness<'static, xsender_ui::app::App> {
    let mut h = harness(Tab::Settings, status(m));
    settings_page(&mut h, "General");
    h
}

#[test]
fn look_size_motion_and_tooltips() {
    let mut h = prefs(&machine("Idle"));
    h.get_by_label("Light").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "ui_light": true } }));
    pick_size(&mut h, "130%");
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "ui_scale": 1.3 } }));
    h.get_by_label("Reduce motion").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "reduce_motion": true } }));
    patch_config(&mut h, json!({ "ui_light": true, "ui_scale": 1.3, "reduce_motion": true }));
    h.run_steps(2);
    assert!(xsender_ui::theme::is_light());
    assert_eq!(xsender_ui::theme::T.panel, xsender_ui::theme::LIGHT.panel);
    assert!((h.ctx.zoom_factor() - 1.3).abs() < 1e-6);
    assert_eq!(h.ctx.style_of(h.ctx.theme()).animation_time, 0.0);
    assert_eq!(h.ctx.theme(), egui::Theme::Light);
    patch_config(&mut h, json!({ "ui_light": false, "ui_scale": 1.0, "reduce_motion": false }));
    h.run_steps(2);
    assert!(!xsender_ui::theme::is_light());
    assert!(h.ctx.style_of(h.ctx.theme()).animation_time > 0.0);

    // Settings explain themselves and name their default.
    h.get_by_label("Keep the screen awake while a job runs").scroll_to_me();
    h.run_steps(3);
    h.get_by_label("Keep the screen awake while a job runs").hover();
    h.run_steps(40);
    h.get_by_label_contains("Stops the computer from sleeping during a job. Default: on");
}

#[test]
fn closing_asks_first_and_warns_about_a_running_job() {
    let mut h = harness(Tab::Control, status(&running(40)));
    let close = |h: &mut egui_kittest::Harness<'static, xsender_ui::app::App>| {
        h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
        h.run_steps(1);
        let cmds = h.output().viewport_output.get(&egui::ViewportId::ROOT).map(|v| v.commands.clone()).unwrap_or_default();
        h.run_steps(1);
        cmds
    };
    let cmds = close(&mut h);
    assert!(cmds.contains(&egui::ViewportCommand::CancelClose), "{cmds:?}");
    h.get_by_label("Close xsender?");
    h.get_by_label_contains("The daemon keeps running it");
    // How to stop the job without the window, and Keep open first and
    // focused, so Enter never closes it (UX-M12).
    h.get_by_label_contains("xsender job_stop");
    assert!(h.get_by_label("Keep open").is_focused());
    assert!(h.get_by_label("Keep open").rect().min.x < h.get_by_label("Yes, close").rect().min.x, "the safe choice comes first");
    h.get_by_label("Keep open").click();
    h.run_steps(2);
    assert!(h.query_by_label("Close xsender?").is_none());
    close(&mut h);
    h.get_by_label("Yes, close").click();
    h.run_steps(1);
    let cmds = h.output().viewport_output.get(&egui::ViewportId::ROOT).map(|v| v.commands.clone()).unwrap_or_default();
    assert!(cmds.contains(&egui::ViewportCommand::Close), "{cmds:?}");

    // Asking switched off and nothing running: the window just closes.
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    patch_config(&mut h, json!({ "ask_on_exit": false }));
    let cmds = close(&mut h);
    assert!(!cmds.contains(&egui::ViewportCommand::CancelClose), "{cmds:?}");
    assert!(h.query_by_label("Close xsender?").is_none());
}

#[test]
fn screen_stays_awake_only_while_a_job_runs() {
    let awake = |h: &egui_kittest::Harness<'static, xsender_ui::app::App>| h.state().be.shared.lock().unwrap().slots.get("awake").cloned();
    let mut h = harness(Tab::Control, status(&running(10)));
    assert_eq!(awake(&h), Some(json!(true)));
    set_status(&mut h, status(&machine("Idle")));
    assert_eq!(awake(&h), Some(json!(false)));
    patch_config(&mut h, json!({ "keep_awake": false }));
    set_status(&mut h, status(&running(20)));
    assert_eq!(awake(&h), Some(json!(false)));
}

#[test]
fn screen_reader_hears_state_and_progress_in_steps() {
    let mut h = harness(Tab::Control, status(&running(47)));
    let node = h.get_by_label("Machine Run. Job 40% done");
    assert_eq!(node.accesskit_node().live(), egui::accesskit::Live::Polite);
    patch_config(&mut h, json!({ "announce_step": 25 }));
    h.get_by_label("Machine Run. Job 25% done");
    let mut m = machine("Alarm");
    m.alarm = Some(AlarmInfo { code: 2, title: "Soft limit".into(), help: String::new() });
    set_status(&mut h, status(&m));
    h.get_by_label("Alarm 2: Soft limit");
}

#[test]
fn keyboard_focus_moves_with_tab() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    assert!(h.query_by(|n: &egui_kittest::kittest::AccessKitNode<'_>| n.is_focused()).is_none());
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    let first = h.get_by(|n: &egui_kittest::kittest::AccessKitNode<'_>| n.is_focused()).accesskit_node().id();
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    let second = h.get_by(|n: &egui_kittest::kittest::AccessKitNode<'_>| n.is_focused()).accesskit_node().id();
    assert_ne!(first, second, "Tab moves on to the next control");
}

#[test]
fn panel_hides_and_stacks_in_narrow_layout() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    let wide = h.get_by_role_and_label(Role::Tab, "Probe").rect();
    assert!(wide.min.x > 1000.0, "side panel on the right: {wide:?}");
    h.get_by_label("Hide panel").click();
    h.run_steps(2);
    assert!(h.query_by_role_and_label(Role::Tab, "Probe").is_none());
    h.run_steps(4);
    h.get_by_label("Show panel").click();
    h.run_steps(2);
    patch_config(&mut h, json!({ "ui_layout": "narrow" }));
    h.run_steps(2);
    let tab = h.get_by_role_and_label(Role::Tab, "Probe").rect();
    let program = h.get_by_label("Program panel").rect();
    assert!(tab.min.x < 200.0 && tab.min.y > program.max.y, "stacked below the program card {program:?}: {tab:?}");
}

#[test]
fn tools_hub_opens_each_tool() {
    // Plan item D1: "Remove Tools › Tool and Tools › Outline; TOOL_PAGES =
    // Surfacing, Calibrate, Rotary". Outline stays in the program card and
    // the tool-change settings in Settings (tests in ui_calibration.rs).
    let mut h = harness(Tab::Tools, status(&machine("Idle")));
    patch_config(&mut h, json!({ "rotary": { "show_tab": true } }));
    // Short labels on one segmented switch.
    for t in ["Surface", "Calibrate", "Rotary"] {
        h.get_by_label(t);
    }
    h.get_by_label("Calibrate").click();
    h.run_steps(2);
    h.get_by_label("Movement tuning…").click();
    h.run_steps(2);
    h.get_by_label("Work it out");
    h.get_by_label("Rotary").click();
    h.run_steps(2);
    h.get_by_label("Turn rotary mode on");
    h.get_by_label("Surface").click();
    h.run_steps(2);
    h.get_by_label("Make and load");
}

#[test]
fn tips_follow_the_machine_state() {
    let mut m = machine("Alarm");
    m.alarm = Some(AlarmInfo { code: 11, title: "Homing required".into(), help: String::new() });
    let mut h = harness(Tab::Info, status(&m));
    h.get_by_label("• The machine must home first. Press Home and keep clear.");
    h.get_by_label_contains("No program loaded.");
    let mut m = machine("Idle");
    m.connection.state = ConnState::Disconnected;
    set_status(&mut h, status(&m));
    h.get_by_label_contains("Not connected. Choose Network or USB in the Connect a machine card");
    let mut m = machine("Idle");
    m.status.homed = false;
    set_status(&mut h, status(&m));
    h.get_by_label_contains("The machine is not homed.");
}

#[test]
fn watched_folder_menu_and_laser_outline_power() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    // The watched folder is a section of the program card's ⋯ menu.
    h.get_by_label("More program actions").click();
    h.run_steps(2);
    assert!(h.query_by_label("WATCHED FOLDER").is_none(), "no folder set: no section");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(calls(&h, "watch_files").is_empty());
    h.state().be.shared.lock().unwrap().slots.insert(
        "canned:watch_files".into(),
        json!({ "dir": "/jobs", "files": [{ "name": "new.gcode", "path": "/jobs/new.gcode", "size": 10, "age_s": 5 }] }),
    );
    patch_config(&mut h, json!({ "watch_dir": "/jobs" }));
    h.get_by_label("More program actions").click();
    h.run_steps(3);
    assert_eq!(calls(&h, "watch_files").len(), 1);
    h.get_by_label("WATCHED FOLDER");
    h.get_by_label("new.gcode").click();
    h.run_steps(2);
    assert_eq!(last(&h, "file_load"), json!({ "path": "/jobs/new.gcode" }));

    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    settings_page(&mut h, "Spindle and coolant");
    let r = h.get_by_role_and_label(Role::SpinButton, "Laser on during outline");
    r.scroll_to_me();
    h.run_steps(2);
    h.get_by_role_and_label(Role::SpinButton, "Laser on during outline").set_value_accesskit(5.0);
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "laser_outline_power": 5.0 } }));
}

#[test]
fn density_and_3d_background_round_trip_to_config() {
    let mut h = prefs(&machine("Idle"));
    h.get_by_label("Shop floor").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "ui_density": "shop_floor" } }));
    patch_config(&mut h, json!({ "ui_density": "shop_floor" }));
    assert_eq!(xsender_ui::theme::density(), xsender_ui::theme::Density::ShopFloor);
    assert_eq!(h.ctx.style_of(h.ctx.theme()).spacing.interact_size.y, 40.0);
    h.get_by_label("Comfortable").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "ui_density": "comfortable" } }));
    patch_config(&mut h, json!({ "ui_density": "comfortable" }));
    assert_eq!(xsender_ui::theme::density(), xsender_ui::theme::Density::Comfortable);

    // The old "Light view colours" switch is now a three-way 3D background.
    assert!(h.query_by_label("Light view colours").is_none());
    for (label, key) in [("3D background: Light", "light"), ("3D background: Dark", "dark"), ("3D background: Follow window", "follow")] {
        h.get_by_label(label).click_accesskit();
        h.run_steps(2);
        assert_eq!(last(&h, "config_set"), json!({ "patch": { "vis_background": key, "vis_light_theme": false } }));
    }
    let view_light = |h: &mut egui_kittest::Harness<'static, xsender_ui::app::App>, patch: serde_json::Value| {
        patch_config(h, patch);
        h.run_steps(2);
        h.state().viewport().light_theme
    };
    assert!(!view_light(&mut h, json!({ "ui_light": false, "vis_background": "follow" })), "follows the dark window");
    assert!(view_light(&mut h, json!({ "ui_light": true })), "follows the light window");
    assert!(!view_light(&mut h, json!({ "vis_background": "dark" })), "dark view in a light window");
    assert!(view_light(&mut h, json!({ "ui_light": false, "vis_background": "light" })), "light view in a dark window");
    // A settings file from before the three-way choice: the daemon fills in
    // "follow", and the old switch still means a light view …
    assert!(view_light(&mut h, json!({ "vis_background": "follow", "vis_light_theme": true })), "the old switch is kept");
    // … until a background is picked, which clears the old switch.
    assert!(!view_light(&mut h, json!({ "vis_background": "follow", "vis_light_theme": false })), "an explicit Follow sticks");
    patch_config(&mut h, json!({ "ui_light": false }));
}

#[test]
fn ui_size_choices_reach_200_percent_and_keyboard_zoom_is_saved() {
    let mut h = prefs(&machine("Idle"));
    for (label, v) in [("85%", 0.85), ("175%", 1.75), ("200%", 2.0)] {
        pick_size(&mut h, label);
        h.run_steps(2);
        assert_eq!(last(&h, "config_set"), json!({ "patch": { "ui_scale": v } }));
    }
    // Cmd/Ctrl + zooms the window; the new size is saved.
    clear(&h);
    chord(&mut h, egui::Modifiers::COMMAND, egui::Key::Plus);
    h.run_steps(2);
    let z = h.ctx.zoom_factor();
    assert!(z > 1.0, "keyboard zoom in: {z}");
    let saved = last(&h, "config_set")["patch"]["ui_scale"].as_f64().unwrap();
    assert!((saved - z as f64).abs() < 0.006, "saved {saved}, zoom {z}");
    // The saved value coming back does not fight the zoom.
    patch_config(&mut h, json!({ "ui_scale": saved }));
    assert!((h.ctx.zoom_factor() - z).abs() < 1e-3);
    patch_config(&mut h, json!({ "ui_scale": 1.0 }));
    assert!((h.ctx.zoom_factor() - 1.0).abs() < 1e-6);
}

#[test]
fn reduce_motion_is_seeded_from_the_os_only_when_never_set() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    assert!(calls(&h, "config_set").iter().all(|p| p["patch"].get("reduce_motion").is_none()), "a saved choice is kept");
    {
        let mut s = h.state().be.shared.lock().unwrap();
        s.slots.get_mut("config").unwrap().as_object_mut().unwrap().remove("reduce_motion");
    }
    h.run_steps(4);
    let seeded: Vec<_> = calls(&h, "config_set").into_iter().filter(|p| p["patch"].get("reduce_motion").is_some()).collect();
    match xsender_ui::theme::os_reduce_motion() {
        Some(on) => assert_eq!(seeded, vec![json!({ "patch": { "reduce_motion": on } })], "seeded once"),
        None => assert!(seeded.is_empty()),
    }
    // The daemon's own default is "never set" too.
    let h = harness_with_config(Tab::Control, status(&machine("Idle")), 1600.0, 1000.0, xsender_core::config::Config::default());
    let seeded: Vec<_> = calls(&h, "config_set").into_iter().filter(|p| p["patch"].get("reduce_motion").is_some()).collect();
    assert_eq!(seeded.len(), usize::from(xsender_ui::theme::os_reduce_motion().is_some()), "seeded from a fresh daemon config: {seeded:?}");
}

/// Density, 3D background, reduce motion, big progress and the probe corner
/// come back from the daemon's settings when the window starts – built from
/// the core `Config`, so the window reads the keys the daemon keeps (M8).
#[test]
fn window_choices_saved_by_the_daemon_come_back_at_start() {
    let mut cfg = test_config();
    cfg.ui_density = "shop_floor".into();
    cfg.vis_background = "light".into();
    cfg.reduce_motion = Some(true);
    cfg.big_progress = true;
    cfg.probe.corner = xsender_core::generators::Corner::BackRight;
    let mut st = status(&running(50));
    st["file"] = json!({ "name": "part.nc", "revision": 1, "info": { "total_lines": 100 } });
    let h = harness_with_config(Tab::Control, st, 1600.0, 1000.0, cfg.clone());
    assert_eq!(xsender_ui::theme::density(), xsender_ui::theme::Density::ShopFloor);
    assert!(h.state().viewport().light_theme, "light 3D view in the dark window");
    assert!(xsender_ui::theme::reduce_motion());
    rect_of(&h, "Distance view");
    assert!(calls(&h, "config_set").is_empty(), "nothing is saved back: {:?}", calls(&h, "config_set"));

    let mut h = harness_with_config(Tab::Probe, status(&machine("Idle")), 1600.0, 1000.0, cfg);
    h.get_by_label("XYZ").click();
    h.run_steps(2);
    assert_eq!(h.get_by_label("Plate corner: back right").accesskit_node().toggled(), Some(egui::accesskit::Toggled::True));
}
