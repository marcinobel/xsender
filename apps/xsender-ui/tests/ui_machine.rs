//! Window tests: Settings > Machine (machine profiles, TwoTrees models) and
//! the rotary bed touch for a known rotary axis height.

mod common;
use common::*;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use xsender_ui::app::Tab;

fn ultra_travel() -> xsender_core::state::MachineState {
    let mut m = machine("Idle");
    for (k, v) in [(130, "465"), (131, "465"), (132, "100")] {
        m.settings.insert(k, v.into());
    }
    m
}

/// Real-machine lesson: the board names itself in `$I`; the window suggests
/// the profile from that name even when the travel does not match, and the
/// Info tab shows the name, the board's firmware and the axes.
#[test]
fn profile_suggested_from_the_board_name() {
    let mut m = machine("Idle");
    m.connection.machine = Some("LKS_TTC-450Ultra".into());
    m.connection.vendor_firmware = Some("1.0.41".into());
    m.status.a = Some(0.0);
    let mut h = harness(Tab::Settings, status(&m));
    settings_page(&mut h, "Machine");
    h.get_by_label("The board says it is a TwoTrees TTC450 Ultra.");
    h.get_by_label("Use TwoTrees TTC450 Ultra");
    let mut h = harness(Tab::Info, status(&m));
    h.run_steps(2);
    h.get_by_label("LKS_TTC-450Ultra");
    h.get_by_label("1.0.41");
    h.get_by_label("XYZA");
}

#[test]
fn profile_suggested_chosen_and_written_after_a_confirm() {
    let mut h = harness(Tab::Settings, status(&ultra_travel()));
    settings_page(&mut h, "Machine");
    h.get_by_label("The machine's travel matches the TwoTrees TTC450 Ultra.");
    h.get_by_label("Use TwoTrees TTC450 Ultra").click();
    h.run_steps(2);
    assert_eq!(last(&h, "machine_profile_set"), json!({ "id": "twotrees_ttc450_ultra" }));
    patch_config(&mut h, json!({ "machine_profile": "twotrees_ttc450_ultra" }));
    h.run_steps(2);
    assert!(h.query_by_label("Use TwoTrees TTC450 Ultra").is_none());
    h.get_by_label("Work area: X 465 × Y 465 × Z 100 mm");
    h.get_by_label("Rotary: A axis, 35.556 steps/°");
    h.get_by_label("Write these firmware values…").click();
    h.run_steps(2);
    assert!(calls(&h, "machine_profile_set").iter().all(|a| a.get("apply_settings").is_none()), "nothing written before the confirm");
    h.get_by_label("Write now").click();
    h.run_steps(2);
    assert_eq!(last(&h, "machine_profile_set"), json!({ "id": "twotrees_ttc450_ultra", "apply_settings": true }));
    // Picking another profile.
    h.get_by_label("TwoTrees TTC6050").click();
    h.run_steps(2);
    assert_eq!(last(&h, "machine_profile_set"), json!({ "id": "twotrees_ttc6050" }));
}

#[test]
fn profile_locked_in_rotary_mode_and_bed_touch_on_the_rotary_page() {
    let mut m = ultra_travel();
    m.connection.axes = Some("XYZA".into());
    m.status.a = Some(0.0);
    let mut h = harness(Tab::Settings, status(&m));
    patch_config(&mut h, json!({ "machine_profile": "twotrees_ttc450_ultra", "rotary": { "enabled": true, "show_tab": true } }));
    settings_page(&mut h, "Machine");
    h.get_by_label("Turn rotary mode off to change the profile.");
    h.get_by_label("TwoTrees TTC6050").click();
    h.run_steps(2);
    assert!(calls(&h, "machine_profile_set").is_empty());
    let mut h = harness(Tab::Tools, status(&m));
    patch_config(&mut h, json!({ "machine_profile": "twotrees_ttc450_ultra", "rotary": { "enabled": true, "show_tab": true } }));
    h.get_by_label("Rotary").click();
    h.run_steps(3);
    h.get_by_label("Zero").click();
    h.run_steps(2);
    h.get_by_label("Zero Z on the axis: touch the bed (50 mm below the axis)").click_accesskit();
    h.run_steps(2);
    // Plan A1 "One probe-start step for every probe button": the bed touch
    // starts through "Before probing" (here the two-step start untested).
    h.get_by_label("Start without testing…").click_accesskit();
    h.run_steps(2);
    h.get_by_label("Yes, start probing").click_accesskit();
    h.run_steps(2);
    assert_eq!(last(&h, "rotary_probe_z"), json!({ "offset": -50.0 }));
}
