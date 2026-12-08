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

fn prefs(m: &MachineState) -> egui_kittest::Harness<'static, xsender_ui::app::App> {
    let mut h = harness(Tab::Settings, status(m));
    h.get_by_role_and_label(Role::Button, "xsender").click();
    h.run_steps(2);
    h
}

#[test]
fn look_size_motion_and_tooltips() {
    let mut h = prefs(&machine("Idle"));
    h.get_by_label("Light").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "ui_light": true } }));
    h.get_by_label("130%").click_accesskit();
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
    let wide = h.get_by_role_and_label(Role::Button, "Probe").rect();
    assert!(wide.min.x > 1000.0, "side panel on the right: {wide:?}");
    h.get_by_label("Hide panel").click();
    h.run_steps(2);
    assert!(h.query_by_role_and_label(Role::Button, "Probe").is_none());
    h.run_steps(4);
    h.get_by_label("Show panel").click();
    h.run_steps(2);
    patch_config(&mut h, json!({ "ui_layout": "narrow" }));
    h.run_steps(2);
    let tab = h.get_by_role_and_label(Role::Button, "Probe").rect();
    assert!(tab.min.x < 200.0 && tab.min.y > 400.0, "stacked below the program card: {tab:?}");
}

#[test]
fn tools_hub_opens_each_tool() {
    let mut h = harness(Tab::Tools, status(&machine("Idle")));
    for t in ["Surfacing", "Outline", "Calibrate", "Tool change"] {
        h.get_by_label(t);
    }
    h.get_by_label("Outline").click();
    h.run_steps(2);
    h.get_by_label("Square").click();
    h.run_steps(2);
    assert_eq!(last(&h, "job_outline"), json!({ "style": "square" }));
    h.get_by_label("Calibrate").click();
    h.run_steps(2);
    h.get_by_label("Movement tuning…").click();
    h.run_steps(2);
    h.get_by_label("Movement tuning");
    h.get_by_label("Tool change").click();
    h.run_steps(2);
    h.get_by_label("Fixed tool sensor");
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
    h.get_by_label_contains("Not connected. Pick Network or USB at the top");
    let mut m = machine("Idle");
    m.status.homed = false;
    set_status(&mut h, status(&m));
    h.get_by_label_contains("The machine is not homed.");
}

#[test]
fn watched_folder_menu_and_laser_outline_power() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    assert!(h.query_by_label("Watched").is_none(), "no folder set: no menu");
    h.state().be.shared.lock().unwrap().slots.insert(
        "canned:watch_files".into(),
        json!({ "dir": "/jobs", "files": [{ "name": "new.gcode", "path": "/jobs/new.gcode", "size": 10, "age_s": 5 }] }),
    );
    patch_config(&mut h, json!({ "watch_dir": "/jobs" }));
    h.get_by_label("Watched").click();
    h.run_steps(3);
    assert_eq!(calls(&h, "watch_files").len(), 1);
    h.get_by_label("new.gcode").click();
    h.run_steps(2);
    assert_eq!(last(&h, "file_load"), json!({ "path": "/jobs/new.gcode" }));

    let mut h = prefs(&machine("Idle"));
    let r = h.get_by_role_and_label(Role::SpinButton, "Laser on during outline");
    r.scroll_to_me();
    h.run_steps(2);
    h.get_by_role_and_label(Role::SpinButton, "Laser on during outline").set_value_accesskit(5.0);
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "laser_outline_power": 5.0 } }));
}
