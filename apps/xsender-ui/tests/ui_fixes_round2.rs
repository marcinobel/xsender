//! Wave 4, fix round 2 (worker F6; review findings "Re-review safety" m3–m5
//! and "Re-review code" m5, m6): the calibration helper move after a new
//! link or daemon, a save answer that lands after an edit, a circuit test
//! across a daemon restart, and choice groups that fit their card with one
//! alignment per card.

mod common;
use common::*;
use egui::accesskit::Role;
use egui::Rect;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;
use serde_json::{json, Value};
use xsender_core::state::MachineState;
use xsender_ui::app::{App, Tab};

type H = Harness<'static, App>;

/// An idle, homed machine in the middle of its travel (X and Y −300…0, Z
/// −100…0), with steps per mm for X and Y.
fn mid() -> MachineState {
    let mut m = machine("Idle");
    m.status.mpos = [-150.0, -150.0, -50.0];
    m.settings.insert(100, "800".into());
    m.settings.insert(101, "800".into());
    m
}

fn click(h: &mut H, label: &str) {
    assert!(h.query_by_label(label).is_some(), "no `{label}` on the page");
    h.get_by_label(label).click();
    h.run_steps(2);
}

fn disabled(h: &H, label: &str) -> bool {
    assert!(h.query_by_label(label).is_some(), "no `{label}` on the page");
    h.get_by_label(label).accesskit_node().is_disabled()
}

fn set_slot(h: &mut H, key: &str, v: Value) {
    h.state().be.shared.lock().unwrap().slots.insert(key.into(), v);
    h.run_steps(2);
}

fn unset_slot(h: &H, key: &str) {
    h.state().be.shared.lock().unwrap().slots.remove(key);
}

/// The daemon is gone for a moment: the window has no status (as
/// `Backend::lost` leaves it) for a few frames.
fn no_daemon(h: &mut H) {
    h.state().be.shared.lock().unwrap().status = None;
    h.run_steps(3);
}

fn toasts(h: &H) -> Vec<String> {
    h.state().be.shared.lock().unwrap().toasts.iter().map(|t| t.text.clone()).collect()
}

/// Tools › Calibrate with `helper` open, on `m`.
fn calibrate(m: &MachineState, helper: &str) -> H {
    let mut h = harness_sized(Tab::Tools, status(m), 1600.0, 1000.0);
    click(&mut h, "Calibrate");
    click(&mut h, helper);
    h
}

/// Squaring on a machine whose report count is at `seq`, after the move to
/// point 2 answered.
fn squaring_moved_at(seq: u64) -> H {
    let mut m = mid();
    m.status.seq = seq;
    let mut h = calibrate(&m, "XY squaring…");
    set_slot(&mut h, "canned:jog", json!({ "moved": true, "clamped_to_limits": false }));
    click(&mut h, "Move to point 2");
    assert!(disabled(&h, "Move to point 3"), "the next corner waits for a report newer than the answer");
    h
}

// ---- 1. The helper move after a new link or daemon (safety m3) ---------

/// The report count starts again at 0 on a new link: the first report of
/// the new link is newer than the answer on the old one, though its count
/// is lower. Before the fix the move stayed shut until the count passed 500.
#[test]
fn helper_move_opens_after_a_report_on_a_new_link() {
    let mut h = squaring_moved_at(500);
    let mut again = mid();
    again.interruptions = 1;
    again.status.seq = 3;
    set_status(&mut h, status(&again));
    assert!(!disabled(&h, "Move to point 3"), "the move stays shut after a report on the new link (count 3, answer at 500 on the old link)");
}

/// A new daemon starts its counts again too, and its first link can have
/// the same count of interruptions as the old one had. The window saw no
/// daemon in between: what it knew of the old link is gone.
#[test]
fn helper_move_opens_after_a_daemon_restart() {
    let mut h = squaring_moved_at(500);
    no_daemon(&mut h);
    let mut again = mid();
    again.status.seq = 3;
    set_status(&mut h, status(&again));
    assert!(!disabled(&h, "Move to point 3"), "the move stays shut after a report from the new daemon (count 3, answer at 500 on the old daemon)");
}

/// On the same link a report is newer only with a higher count: a frame
/// that still shows an older report than the answer keeps the move shut.
#[test]
fn a_report_older_than_the_answer_keeps_the_move_shut() {
    let mut h = squaring_moved_at(500);
    let mut older = mid();
    older.status.seq = 499;
    set_status(&mut h, status(&older));
    assert!(disabled(&h, "Move to point 3"), "a report from before the answer opened the move");
    older.status.seq = 501;
    set_status(&mut h, status(&older));
    assert!(!disabled(&h, "Move to point 3"), "a newer report on the same link opens it");
}

/// A stop or an alarm raises the count of interruptions on the same link,
/// and the report count goes on from where it was: without a report after
/// the answer, the position is still the one from before the move.
#[test]
fn an_interruption_without_a_new_report_keeps_the_move_shut() {
    let mut h = squaring_moved_at(500);
    let mut stopped = mid();
    stopped.interruptions = 1;
    stopped.status.seq = 500;
    set_status(&mut h, status(&stopped));
    assert!(disabled(&h, "Move to point 3"), "a raised count of interruptions opened the move without a newer report");
    stopped.status.seq = 501;
    set_status(&mut h, status(&stopped));
    assert!(!disabled(&h, "Move to point 3"), "the next report on the same link opens it");
}

// ---- 3. A save answer that lands after an edit (safety m5) -------------

/// Save, then Measured distance edited before the page shows the answer:
/// the page drops the result (it is no longer the one on the page), but
/// the firmware was written. The window says so, with the axis, both values
/// and the setting, whatever the page shows by then. (Offline the answer
/// comes at once; the toast is made with the answer, so the order of the
/// answer and the edit does not matter.)
#[test]
fn a_save_that_lands_after_an_edit_is_still_told() {
    let mut h = calibrate(&mid(), "Movement tuning…");
    set_slot(&mut h, "canned:jog", json!({ "moved": true, "clamped_to_limits": false }));
    click(&mut h, "Move X+ 100 mm");
    set_slot(&mut h, "canned:calibrate_steps", json!({ "axis": "X", "current": 800.0, "new": 808.0, "applied": false }));
    click(&mut h, "Work it out");
    set_slot(&mut h, "canned:calibrate_steps", json!({ "axis": "X", "current": 800.0, "new": 808.0, "applied": true }));
    click(&mut h, "Save new steps per mm");
    unset_slot(&h, "canned:calibrate_steps");
    h.get_by_label("Measured distance").set_value_accesskit(99.0);
    h.run_steps(2);
    assert!(h.query_by_label("Saved in the firmware.").is_none(), "the page shows a result for a Measured distance it no longer says");
    let want = "X steps per mm saved in the firmware: 800 → 808 ($100).";
    assert!(toasts(&h).iter().any(|t| t == want), "no `{want}` in the toasts: {:?}", toasts(&h));
}

/// A result that is only worked out (not written) says nothing.
#[test]
fn working_it_out_writes_nothing_and_says_nothing() {
    let mut h = calibrate(&mid(), "Movement tuning…");
    set_slot(&mut h, "canned:jog", json!({ "moved": true, "clamped_to_limits": false }));
    click(&mut h, "Move X+ 100 mm");
    set_slot(&mut h, "canned:calibrate_steps", json!({ "axis": "X", "current": 800.0, "new": 808.0, "applied": false }));
    click(&mut h, "Work it out");
    assert!(toasts(&h).iter().all(|t| !t.contains("steps per mm")), "{:?}", toasts(&h));
}

// ---- 4. A circuit test across a daemon restart (safety m5) -------------

const NOT_TESTED: &str = "! Circuit not tested yet – press Test circuit and touch the plate to the bit first.";

fn a_axis_machine() -> MachineState {
    let mut m = machine("Idle");
    m.connection.axes = Some("XYZA".into());
    m.status.a = Some(0.0);
    m.settings.insert(103, "35.556".into());
    m
}

/// Rotary › Zero with "Probe rotary Z" open and its circuit test passed.
fn rotary_probe_tested() -> H {
    let mut h = harness_sized(Tab::Tools, status(&a_axis_machine()), 1600.0, 1000.0);
    patch_config(&mut h, json!({ "machine_profile": "twotrees_ttc450_ultra", "rotary": { "show_tab": true } }));
    h.get_by_label("Rotary").click();
    h.run_steps(3);
    h.get_by_label("Zero").click();
    h.run_steps(3);
    reveal(&mut h, "Probe rotary Z");
    h.get_by_label("Probe rotary Z").click_accesskit();
    h.run_steps(3);
    set_slot(&mut h, "canned:probe_test", json!({ "triggered": true, "pins": "P" }));
    h.get_by_label("Test circuit").click_accesskit();
    h.run_steps(2);
    unset_slot(&h, "canned:probe_test");
    assert!(h.query_by_label("Start probing").is_some(), "the passed test offers Start");
    h
}

/// A new daemon starts at the same count of interruptions as the old one
/// (1 after its first link), so the count cannot tell the two links apart.
/// The window saw no daemon in between: the clip may be off by now.
#[test]
fn daemon_restart_forgets_the_circuit_test() {
    let mut h = rotary_probe_tested();
    no_daemon(&mut h);
    set_status(&mut h, status(&a_axis_machine()));
    assert!(h.query_by_label("Start probing").is_none(), "the test from before the daemon restart still counts");
    assert!(h.query_by_label(NOT_TESTED).is_some(), "the step does not say the circuit is untested");
}

// ---- 6. Choice groups fit their card, one alignment per card -----------

/// The Display card's rows: label, then the first control and every option
/// (the accessible names; 3D background names its options after itself).
const DISPLAY_ROWS: [(&str, &[&str]); 6] = [
    ("Look", &["Dark", "Light"]),
    ("Size", &["Size: 100%"]),
    ("Density", &["Comfortable", "Shop floor"]),
    ("3D background", &["3D background: Follow window", "3D background: Dark", "3D background: Light"]),
    ("Layout", &["Auto", "Side by side", "Stacked"]),
    ("Screen reader: announce progress every", &["Off", "5%", "10%", "25%"]),
];

const SIZES: [(f32, f32); 2] = [(1600.0, 1000.0), (800.0, 900.0)];

fn general(w: f32, hh: f32) -> H {
    let mut h = harness_sized(Tab::Settings, status(&machine("Idle")), w, hh);
    h.state_mut().open_page("General");
    h.run_steps(3);
    h
}

/// The rect of the visible node named `label` (the last one drawn).
fn rect(h: &H, label: &str) -> Option<Rect> {
    h.query_all_by_label(label).last().map(|n| n.rect())
}

/// Re-review UX m5: Size (7 chips) and Layout wrapped inside the Display
/// card at 1600×1000. Each group stays on one line inside the panel.
#[test]
fn display_groups_fit_their_card() {
    let mut bad = vec![];
    for (w, hh) in SIZES {
        let mut h = general(w, hh);
        let panel = rect_of(&h, "Machine panel");
        for (label, opts) in DISPLAY_ROWS {
            h.get_all_by_label(label).last().unwrap_or_else(|| panic!("no `{label}`")).scroll_to_me();
            h.run_steps(6);
            let rects: Vec<(&str, Option<Rect>)> = opts.iter().map(|o| (*o, rect(&h, o))).collect();
            if let Some((o, _)) = rects.iter().find(|(_, r)| r.is_none()) {
                bad.push(format!("{w}: `{label}`: no `{o}`"));
                continue;
            }
            let rs: Vec<Rect> = rects.iter().filter_map(|(_, r)| *r).collect();
            if !rs.windows(2).all(|p| (p[0].center().y - p[1].center().y).abs() < 0.5) {
                bad.push(format!("{w}: `{label}`: the group wraps: {rs:?}"));
            }
            if rs.iter().any(|r| r.min.x < panel.min.x - 0.5 || r.max.x > panel.max.x + 0.5) {
                bad.push(format!("{w}: `{label}`: the group {rs:?} runs past the panel {panel:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "Display card:\n{}", bad.join("\n"));
}

/// Re-review UX m5: in one card, a group beside its label next to a group
/// under its label reads as two layouts. If any group of the card drops
/// under its label, all do.
#[test]
fn display_card_has_one_alignment() {
    let mut bad = vec![];
    for (w, hh) in SIZES {
        let mut h = general(w, hh);
        let mut seen = vec![];
        for (label, opts) in DISPLAY_ROWS {
            h.get_all_by_label(label).last().unwrap_or_else(|| panic!("no `{label}`")).scroll_to_me();
            h.run_steps(6);
            let (Some(l), Some(first)) = (rect(&h, label), rect(&h, opts[0])) else {
                bad.push(format!("{w}: `{label}` or `{}` missing", opts[0]));
                continue;
            };
            let beside = first.min.x > l.max.x && first.center().y > l.min.y - 0.5 && first.center().y < l.max.y + 0.5 + (first.height() - l.height()).abs();
            let under = first.min.y >= l.max.y - 0.5;
            seen.push((label, if beside { "beside" } else if under { "under" } else { "neither" }));
        }
        if seen.windows(2).any(|p| p[0].1 != p[1].1) {
            bad.push(format!("{w}: {seen:?}"));
        }
    }
    assert!(bad.is_empty(), "the Display card mixes alignments:\n{}", bad.join("\n"));
}

/// The Size drop-down still sets the size, and a short Layout option name
/// keeps its meaning in the hover text.
#[test]
fn size_drop_down_and_short_layout_names_still_set_their_value() {
    let mut h = general(1600.0, 1000.0);
    assert!(h.query_by_role_and_label(Role::ComboBox, "Size: 100%").is_some(), "no Size drop-down");
    h.get_by_role_and_label(Role::ComboBox, "Size: 100%").click();
    h.run_steps(2);
    h.get_all_by_role_and_label(Role::Button, "130%").last().expect("no `130%` in the Size list").click();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "ui_scale": 1.3 } }));
    reveal(&mut h, "Stacked");
    h.get_by_label("Stacked").click();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "ui_layout": "narrow" } }));
}

/// Re-review UX m5: Axis was chips, Direction a segmented group, one above
/// the other. Both are the same kind of control: the same height and the
/// same gap between options.
#[test]
fn axis_and_direction_are_the_same_kind_of_control() {
    let h = calibrate(&mid(), "Movement tuning…");
    let (x, y) = (rect_of(&h, "X"), rect_of(&h, "Y"));
    let (plus, minus) = (rect_of(&h, "Positive (+)"), rect_of(&h, "Negative (−)"));
    let (axis_gap, dir_gap) = (y.min.x - x.max.x, minus.min.x - plus.max.x);
    assert!((axis_gap - dir_gap).abs() < 0.5, "Axis options are {axis_gap} apart, Direction options {dir_gap}");
    assert!((x.height() - plus.height()).abs() < 0.5, "Axis options are {} high, Direction options {}", x.height(), plus.height());
}
