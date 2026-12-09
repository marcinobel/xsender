//! Window tests: state chip, alarm handling, spindle chip, machine info tab.

mod common;
use common::*;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use xsender_core::state::AlarmInfo;
use xsender_ui::app::Tab;

#[test]
fn state_chip_names_every_controller_state() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    for st in ["Run", "Hold", "Jog", "Check", "Home", "Sleep", "Tool", "Door", "Idle"] {
        set_status(&mut h, status(&machine(st)));
        assert!(h.get_all_by_label(st).count() >= 1, "{st}");
    }
}

#[test]
fn alarm_shows_description_and_offers_unlock_or_home() {
    let mut m = machine("Alarm");
    m.alarm = Some(AlarmInfo { code: 2, title: "Soft limit".into(), help: "Target is outside travel.".into() });
    let mut h = harness(Tab::Info, status(&m));
    h.get_by_label("Alarm 2 · Soft limit");
    h.get_by_label("Target is outside travel.");
    // A limit alarm: the banner's one next step unlocks and slows jogging.
    h.get_by_label("Unlock and jog away").click();
    h.run_steps(2);
    last(&h, "unlock");
    // Unlocked: the next steps stay up until the machine homes.
    let mut idle = machine("Idle");
    idle.status.homed = false;
    set_status(&mut h, status(&idle));
    h.get_by_role_and_label(egui::accesskit::Role::Alert, "After alarm 2");
    h.get_by_label("Jog away from the limit, then Home before running.");
    set_status(&mut h, status(&machine("Home")));
    set_status(&mut h, status(&machine("Idle")));
    assert!(h.query_all_by_label("After alarm 2").next().is_none(), "homing ends the follow-up");
    // A hard limit says the position may be lost; Dismiss also ends it.
    m.alarm = Some(AlarmInfo { code: 1, title: "Hard limit".into(), help: String::new() });
    set_status(&mut h, status(&m));
    set_status(&mut h, status(&idle));
    h.get_by_label("Jog off the switch, then home again before running: the position may be lost.");
    h.get_by_label("Dismiss").click();
    h.run_steps(2);
    assert!(h.query_all_by_label("After alarm 1").next().is_none());
    // Alarm 11: home first, so no Unlock.
    m.alarm = Some(AlarmInfo { code: 11, title: "Homing required".into(), help: String::new() });
    set_status(&mut h, status(&m));
    assert!(h.query_by_label("Unlock").is_none());
    h.get_by_label("Home").click();
    h.run_steps(2);
    last(&h, "home");
}

#[test]
fn spindle_or_laser_chip_in_top_bar() {
    let mut m = machine("Run");
    m.status.accessories.spindle_cw = true;
    m.status.spindle_rpm = 12000.0;
    let mut h = harness(Tab::Control, status(&m));
    h.get_by_label("Spindle 12000");
    m.settings.insert(32, "1".into());
    set_status(&mut h, status(&m));
    h.get_by_label("Laser 12000");
    m.status.accessories.spindle_cw = false;
    set_status(&mut h, status(&m));
    assert!(h.query_by_label_contains("Laser 1").is_none());
}

#[test]
fn info_tab_shows_modes_pins_tool_and_controller_actions() {
    let mut m = machine("Idle");
    m.modal = Some("G1 G55 G17 G21 G90 G94 M3 M8 T2 F500 S12000.".into());
    m.status.pins = "XP".into();
    m.status.tool = Some(2);
    m.connection.firmware = Some(xsender_core::protocol::Firmware::GrblHal);
    m.connection.version = Some("1.1f".into());
    m.settings.insert(1, "25".into());
    let mut h = harness(Tab::Info, status(&m));
    for t in ["G55", "G17 XY", "G21 mm", "G90 absolute", "M3 on CW", "M8 flood", "T2", "X limit", "Probe", "Door"] {
        assert!(h.get_all_by_label(t).count() >= 1, "{t}");
    }
    // Two pins are on (X limit and probe).
    assert_eq!(h.get_all_by_label("on").count(), 2);
    // Top bar and info tab.
    assert_eq!(h.get_all_by_label_contains("GrblHal 1.1f").count(), 2);
    h.get_by_label("Full report").click_accesskit();
    h.run_steps(2);
    last(&h, "status_full");
    // Sleep and Reboot lose the position: each asks first (UX-05).
    for (b, title, yes, op) in [("Sleep", "Put the controller to sleep?", "Yes, sleep", "sleep"), ("Reboot", "Restart the controller?", "Yes, restart", "reboot")] {
        h.get_by_label(b).click_accesskit();
        h.run_steps(2);
        assert!(calls(&h, op).is_empty(), "{b} asks before it is sent");
        h.get_by_label(title);
        h.get_by_label(yes).click();
        h.run_steps(2);
        last(&h, op);
    }
    // The tab stays as chosen while the machine changes.
    set_status(&mut h, status(&machine("Run")));
    assert_eq!(h.state().tab(), Tab::Info);
    h.get_by_label("Full report");
}

#[test]
fn info_tab_is_machine_info_and_links_the_motor_setting() {
    let mut m = machine("Idle");
    m.settings.insert(1, "25".into());
    let mut h = harness(Tab::Info, status(&m));
    h.get_by_role_and_label(egui::accesskit::Role::Tab, "Machine info");
    // The motor hold moved to Settings › Machine; Machine info links to it.
    h.get_by_label("Motors power down when idle");
    h.get_by_label("Motor settings…").click();
    h.run_steps(3);
    assert_eq!(h.state().tab(), Tab::Settings);
    h.get_by_label("Keep motors powered when idle").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "steppers_lock"), json!({ "enabled": true }));
}

#[test]
fn sleep_and_reboot_wait_for_the_job_and_can_be_cancelled() {
    let mut m = machine("Run");
    m.connection.firmware = Some(xsender_core::protocol::Firmware::GrblHal);
    m.job.state = xsender_core::state::JobState::Running;
    let mut h = harness(Tab::Info, status(&m));
    for b in ["Sleep", "Reboot"] {
        assert!(h.get_by_label(b).accesskit_node().is_disabled(), "{b} is off while a job runs");
    }
    // Idle: the dialog's safe answer sends nothing.
    let mut idle = machine("Idle");
    idle.connection.firmware = Some(xsender_core::protocol::Firmware::GrblHal);
    set_status(&mut h, status(&idle));
    h.get_by_label("Reboot").click();
    h.run_steps(2);
    h.get_by_label("Keep running").click();
    h.run_steps(2);
    assert!(calls(&h, "reboot").is_empty());
    assert!(h.query_by_label("Restart the controller?").is_none());
    // Alarm is fine: a reboot or settings change is how it gets fixed.
    let mut alarm = idle.clone();
    alarm.status.state = "Alarm".into();
    set_status(&mut h, status(&alarm));
    assert!(!h.get_by_label("Reboot").accesskit_node().is_disabled());
}

#[test]
fn reboot_needs_grblhal() {
    let mut m = machine("Idle");
    m.connection.firmware = Some(xsender_core::protocol::Firmware::Grbl);
    let mut h = harness(Tab::Info, status(&m));
    h.get_by_label("Reboot").click_accesskit();
    h.run_steps(2);
    assert!(calls(&h, "reboot").is_empty());
}

#[test]
fn hold_offers_resume() {
    let mut h = harness(Tab::Control, status(&machine("Hold")));
    h.get_by_label("Resume").click();
    h.run_steps(2);
    last(&h, "cycle_start");
    set_status(&mut h, status(&machine("Run")));
    h.get_by_label("Hold").click();
    h.run_steps(2);
    last(&h, "feed_hold");
}
