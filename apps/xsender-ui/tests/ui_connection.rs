//! Window tests for connecting (connect card, connection pill, disconnect
//! during a job), the state indicator and connection alerts.

mod common;
use common::*;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use xsender_core::controller::Event;
use xsender_core::state::{ConnState, JobState};
use xsender_ui::app::Tab;

fn disconnected() -> serde_json::Value {
    let mut m = machine("Idle");
    m.connection.state = ConnState::Disconnected;
    m.connection.target = None;
    status(&m)
}

#[test]
fn network_connect_uses_typed_address() {
    let mut h = harness(Tab::Control, disconnected());
    // gSender's default address for Ethernet boards.
    h.get_all_by_value("192.168.5.1:23").next().unwrap().focus();
    h.run_steps(1);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_all_by_value("192.168.5.1:23").next().unwrap().type_text("10.0.0.7:23");
    h.run_steps(2);
    h.get_by_label("Connect").click();
    h.run_steps(2);
    assert_eq!(last(&h, "connect"), json!({ "tcp": "10.0.0.7:23" }));
}

#[test]
fn usb_connect_lists_ports_and_sends_port_and_baud() {
    let mut h = harness(Tab::Control, disconnected());
    h.state().be.shared.lock().unwrap().slots.insert(
        "canned:ports_list".into(),
        json!([
            { "port": "/dev/cu.usbmodem1101", "kind": "usb", "description": "STMicroelectronics grblHAL (0483:5740)", "recognized": true },
            { "port": "/dev/cu.Bluetooth-Incoming-Port", "kind": "unknown", "description": null, "recognized": false },
        ]),
    );
    h.get_by_label("USB").click();
    h.run_steps(3);
    // Opening the USB form asks for the port list once.
    assert!(recorded(&h).iter().any(|(o, _)| o == "ports_list"));
    h.get_by_label("Port").click();
    h.run_steps(2);
    // Board-looking ports first; the rest under "Other ports" but still selectable.
    h.get_by_label("Other ports");
    h.get_by_label("/dev/cu.Bluetooth-Incoming-Port");
    h.get_by_label("/dev/cu.usbmodem1101").click();
    h.run_steps(2);
    h.get_by_label("Baud").click();
    h.run_steps(2);
    h.get_by_label("250000").click();
    h.run_steps(2);
    h.get_by_label("Connect").click();
    h.run_steps(2);
    assert_eq!(last(&h, "connect"), json!({ "port": "/dev/cu.usbmodem1101", "baud": 250000 }));
}

#[test]
fn connection_pill_shows_target_firmware_and_holds_disconnect() {
    let mut m = machine("Idle");
    m.connection.firmware = Some(xsender_core::protocol::Firmware::GrblHal);
    m.connection.version = Some("1.1f.20250102".into());
    let mut h = harness(Tab::Control, status(&m));
    // One pill: "target · firmware".
    h.get_by_label("tcp://127.0.0.1:23 · GrblHal 1.1f.20250102");
    // State pill in the top bar (a status node) and the controller state in
    // the status bar.
    h.get_by_role_and_label(Role::Status, "Idle");
    assert!(h.get_all_by_label("Idle").count() >= 2);
    // Disconnect sits in the pill's menu, not on the bar.
    assert!(h.query_by_label("Disconnect").is_none());
    h.get_by_label_contains("127.0.0.1:23").click();
    h.run_steps(2);
    h.get_by_label("Disconnect").click();
    h.run_steps(2);
    last(&h, "disconnect");
    // Alarm shows code and title in the state pill.
    let mut m = machine("Alarm");
    m.alarm = Some(xsender_core::state::AlarmInfo { code: 1, title: "Hard limit".into(), help: String::new() });
    set_status(&mut h, status(&m));
    h.get_by_role_and_label(Role::Status, "Alarm 1 · Hard limit");
    set_status(&mut h, disconnected());
    h.get_by_role_and_label(Role::Status, "Disconnected");
    h.get_by_label("Connect");
}

#[test]
fn disconnect_during_a_job_asks_first_and_keep_connected_is_safe() {
    let mut m = machine("Run");
    m.job.state = JobState::Running;
    m.job.total_lines = 100;
    m.job.current_line = 10;
    let mut h = harness(Tab::Control, status(&m));
    h.get_by_label_contains("127.0.0.1:23").click();
    h.run_steps(2);
    h.get_by_label("Disconnect").click();
    h.run_steps(3);
    // A dialog, not a disconnect; the safe choice has the focus.
    assert!(calls(&h, "disconnect").is_empty());
    let keep = h.get_by_label("Keep connected");
    assert!(keep.is_focused(), "Keep connected is focused");
    keep.click();
    h.run_steps(3);
    assert!(calls(&h, "disconnect").is_empty(), "Keep connected records no disconnect");
    assert!(h.query_by_label("Keep connected").is_none());
    // Going ahead disconnects.
    h.get_by_label_contains("127.0.0.1:23").click();
    h.run_steps(2);
    h.get_by_label("Disconnect").click();
    h.run_steps(3);
    h.get_by_label("Disconnect anyway").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "disconnect").len(), 1);
}

#[test]
fn connect_card_offers_the_last_target_and_reconnect_on_start() {
    let mut h = harness(Tab::Settings, disconnected());
    // The card shows on every tab while disconnected.
    h.get_by_role_and_label(Role::Heading, "Connect a machine");
    patch_config(&mut h, json!({ "last_target": { "kind": "tcp", "address": "10.0.0.9:23" } }));
    h.get_by_label("10.0.0.9:23").click();
    h.run_steps(2);
    assert_eq!(last(&h, "connect"), json!({ "tcp": "10.0.0.9:23" }));
    h.get_by_label("Reconnect on start").click();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "auto_reconnect": true } }));
}

#[test]
fn lost_connection_shows_an_alert() {
    let mut s = xsender_ui::backend::Shared::default();
    xsender_ui::backend::apply_event(&mut s, Event::Connection { state: ConnState::Disconnected, message: Some("disconnected by user".into()) });
    assert!(s.toasts.is_empty(), "no alert when the person disconnects");
    xsender_ui::backend::apply_event(&mut s, Event::Connection { state: ConnState::Disconnected, message: Some("read failed: device not configured".into()) });
    assert_eq!(s.toasts.len(), 1);
    assert!(s.toasts[0].error && s.toasts[0].text.contains("Connection lost"));
}
