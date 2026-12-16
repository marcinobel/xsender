//! Wave 4 fixes of plan F3 (`docs/ui-plan-2026-12-16.md` section 8a): the
//! Reset preferences confirm, choice rows that keep a group whole (X8),
//! Undo that takes back only its own change, dim firmware `$key` labels and
//! emphasis in the semibold face.

mod common;
use common::*;
use egui::accesskit::Role;
use egui::epaint::{ClippedShape, Shape};
use egui::{Color32, Rect};
use egui_kittest::kittest::Queryable;
use serde_json::{json, Value};
use xsender_core::state::ConnState;
use xsender_ui::app::{App, Tab};
use xsender_ui::theme::{self, solid, Tone, T};

type H = egui_kittest::Harness<'static, App>;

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

/// Fills of the rectangles painted exactly over `r` (a button's frame).
fn fills_at(shapes: &[ClippedShape], r: Rect) -> Vec<Color32> {
    flat(shapes)
        .into_iter()
        .filter_map(|s| match s {
            Shape::Rect(rs) if (rs.rect.min - r.min).length() < 1.0 && (rs.rect.max - r.max).length() < 1.0 => Some(rs.fill),
            _ => None,
        })
        .collect()
}

/// (colour, font family) of every text run whose text is `text`.
fn runs(shapes: &[ClippedShape], text: &str) -> Vec<(Color32, egui::FontFamily)> {
    flat(shapes)
        .into_iter()
        .filter_map(|s| match s {
            Shape::Text(t) if t.galley.text() == text => Some(t.galley.job.sections.iter().map(|sec| (t.override_text_color.unwrap_or(sec.format.color), sec.format.font_id.family.clone())).collect::<Vec<_>>()),
            _ => None,
        })
        .flatten()
        .collect()
}

// ------------------------------------------------- Reset preferences

fn reset_confirm() -> H {
    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    settings_page(&mut h, "General");
    reveal(&mut h, "Reset preferences…");
    h.get_by_label("Reset preferences…").click();
    h.run_steps(8);
    h
}

/// Review R3-m2: a reset turns the keyboard shortcuts back on, also the
/// ones that move the machine – the confirm says so before the answer.
#[test]
fn reset_confirm_says_shortcuts_come_back_on() {
    let h = reset_confirm();
    h.get_by_label("Keyboard shortcuts come back on, including the keys that move the machine.");
}

/// Review R8-m6: a reset changes no machine setting, so its Yes is in the
/// warn tone, not the danger tone of a machine action.
#[test]
fn reset_yes_is_in_the_warn_tone() {
    let h = reset_confirm();
    let fills = fills_at(&h.output().shapes, h.get_by_role_and_label(Role::Button, "Yes, reset preferences").rect());
    assert!(fills.contains(&solid(Tone::Warn).0), "warn fill: {fills:?}");
    assert!(!fills.contains(&solid(Tone::Danger).0), "not the danger fill: {fills:?}");
}

// ------------------------------------------------------ X8 choice rows

/// Opens Settings › `page` (the page picker is a list on a narrow window).
fn open(h: &mut H, page: &str) {
    h.state_mut().open_page(page);
    h.run_steps(3);
}

/// The rect of the visible `label` text (the last one drawn).
fn label_rect(h: &H, label: &str) -> Rect {
    h.get_all_by_label(label).last().unwrap_or_else(|| panic!("no `{label}`")).rect()
}

/// What is wrong with the choice group `options` after `label`: it must
/// be on one line, either on the label's line after it or whole under it,
/// and inside the panel. Only a group wider than its row may wrap, and then
/// it starts a line of its own under the label. (The row is at least as
/// wide as the widest line the group reached, so a wrapped group that is
/// not wider than that could have stayed on one line.)
fn group_faults(h: &H, label: &str, options: &[&str]) -> Vec<String> {
    let l = label_rect(h, label);
    let opts: Vec<Rect> = options.iter().map(|o| label_rect(h, o)).collect();
    let panel = rect_of(h, "Machine panel");
    let mut bad = vec![];
    if opts.iter().any(|o| o.max.x > panel.max.x + 0.5) {
        bad.push(format!("`{label}`: the group {opts:?} runs past the panel {panel:?}"));
    }
    let one_line = opts.windows(2).all(|p| (p[0].center().y - p[1].center().y).abs() < 0.5);
    if !one_line {
        let gap = opts.windows(2).map(|p| p[1].min.x - p[0].max.x).fold(0.0, f32::max);
        let need: f32 = opts.iter().map(|r| r.width()).sum::<f32>() + gap * (opts.len() - 1) as f32;
        let left = opts.iter().map(|r| r.min.x).fold(f32::INFINITY, f32::min);
        let reached = opts.iter().map(|r| r.max.x).fold(f32::NEG_INFINITY, f32::max) - left;
        if need <= reached + 0.5 {
            bad.push(format!("`{label}`: the group breaks inside though it fits a line ({need:.0} ≤ {reached:.0}): {opts:?}"));
        }
        if opts[0].min.y < l.max.y - 0.5 || opts[0].min.x > left + 0.5 {
            bad.push(format!("`{label}` {l:?}: the wrapped group {opts:?} does not start a line of its own under the label"));
        }
        return bad;
    }
    let beside = opts[0].min.x > l.max.x && opts[0].center().y > l.min.y - 0.5 && opts[0].center().y < l.max.y + theme::space::S;
    let under = opts[0].min.y >= l.max.y - 0.5;
    if !beside && !under {
        bad.push(format!("`{label}` {l:?}: the group {:?} is neither on its line nor under it", opts[0]));
    }
    bad
}

/// Reviews R8-S3, R7-M2: "Monthly" and other options went to a line of
/// their own. Each choice row keeps its group whole, at the narrow and the
/// wide window.
#[test]
fn choice_rows_keep_their_group_whole() {
    // Fix round 2 (review "Re-review UX" m5) asked for "a drop-down for
    // Size" and "shorter labels ('Stacked' not 'Stacked (tablet,
    // portrait)')": Size is no longer a group of chips, and Layout's last
    // option is "Stacked" (tests/ui_fixes_round2.rs checks both).
    let general: [(&str, &[&str]); 5] = [
        ("Look", &["Dark", "Light"]),
        ("Density", &["Comfortable", "Shop floor"]),
        ("Layout", &["Auto", "Side by side", "Stacked"]),
        ("Screen reader: announce progress every", &["Off", "5%", "10%", "25%"]),
        ("If the board does not say, assume", &["Grbl", "grblHAL"]),
    ];
    let mut bad = vec![];
    for (w, hh) in [(800.0, 900.0), (1600.0, 1000.0)] {
        let mut h = harness_sized(Tab::Settings, status(&machine("Idle")), w, hh);
        open(&mut h, "General");
        for (label, opts) in general {
            reveal(&mut h, label);
            bad.extend(group_faults(&h, label, opts).into_iter().map(|f| format!("{w}: {f}")));
        }
        h.state().be.shared.lock().unwrap().slots.insert("settings".into(), json!([]));
        open(&mut h, "Firmware");
        bad.extend(group_faults(&h, "Back up firmware settings", &["Never", "Every connect", "Daily", "Weekly", "Monthly"]).into_iter().map(|f| format!("{w}: {f}")));
        open(&mut h, "Notifications");
        bad.extend(group_faults(&h, "Pop-up messages", &["Hide after a time", "Keep until closed", "Off"]).into_iter().map(|f| format!("{w}: {f}")));
    }
    assert!(bad.is_empty(), "choice rows:\n{}", bad.join("\n"));
}

/// The choices still answer: a click sets the value.
#[test]
fn choice_rows_still_set_their_value() {
    let mut h = harness_sized(Tab::Settings, status(&machine("Idle")), 800.0, 900.0);
    open(&mut h, "General");
    reveal(&mut h, "Side by side");
    h.get_by_label("Side by side").click();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "ui_layout": "wide" } }));
    reveal(&mut h, "grblHAL");
    h.get_by_label("grblHAL").click();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "fallback_firmware": "grbl_hal" } }));
}

// --------------------------------------------------- maintenance Undo

fn maintenance(list: Value) -> H {
    let mut h = harness(Tab::Info, status(&machine("Idle")));
    h.state().be.shared.lock().unwrap().slots.insert("canned:maintenance_list".into(), list);
    h.get_by_role_and_label(Role::TabList, "Info pages").get_by_role_and_label(Role::Tab, "Maintenance").click();
    h.run_steps(4);
    h
}

fn task(name: &str, every: f64, used: f64) -> Value {
    json!({ "name": name, "description": "", "interval_hours": every, "hours_since_reset": used })
}

fn listed(tasks: &[Value]) -> Value {
    Value::Array(tasks.iter().map(|t| json!({ "task": t, "due": false })).collect())
}

/// The list as the daemon has it now (another job counted hours meanwhile).
fn daemon_list(h: &H, tasks: &[Value]) {
    h.state().be.shared.lock().unwrap().slots.insert("maint".into(), listed(tasks));
}

/// Review R1-M8, R4-m6: Undo of "Done" puts back that task's hours only;
/// hours counted on the other tasks since stay.
#[test]
fn maintenance_undo_done_restores_only_that_task() {
    let mut h = maintenance(listed(&[task("Grease rails", 10.0, 12.0), task("Check belts", 50.0, 5.0)]));
    h.get_by_label("Done: Grease rails").click();
    h.run_steps(2);
    // The daemon's answer: Grease rails reset, and a job ran since.
    daemon_list(&h, &[task("Grease rails", 10.0, 0.5), task("Check belts", 50.0, 5.5)]);
    h.run_steps(2);
    clear(&h);
    h.get_by_role_and_label(Role::Button, "Undo").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "maintenance_set"), vec![json!({ "tasks": [task("Grease rails", 10.0, 12.0), task("Check belts", 50.0, 5.5)] })]);
}

/// Undo of a delete puts that task back in its place, into the list as it
/// is now.
#[test]
fn maintenance_undo_delete_restores_only_that_task() {
    let mut h = maintenance(listed(&[task("Grease rails", 10.0, 12.0), task("Check belts", 50.0, 5.0)]));
    h.get_by_label("Delete task Grease rails").click();
    h.run_steps(2);
    daemon_list(&h, &[task("Check belts", 50.0, 5.5)]);
    h.run_steps(2);
    clear(&h);
    h.get_by_role_and_label(Role::Button, "Undo").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "maintenance_set"), vec![json!({ "tasks": [task("Grease rails", 10.0, 12.0), task("Check belts", 50.0, 5.5)] })]);
}

// -------------------------------------------------------- console Undo

fn console_with(saved: Value) -> H {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    {
        let mut s = h.state().be.shared.lock().unwrap();
        s.slots.insert("mdi".into(), saved.clone());
        s.slots.insert("canned:mdi_list".into(), saved);
    }
    h.run_steps(3);
    h
}

/// Review R4-m7: a command saved since under the same name stays; Undo
/// does not write the forgotten one over it, and says why.
#[test]
fn console_undo_keeps_a_command_saved_since_under_the_name() {
    let mut h = console_with(json!([{ "name": "Report", "command": "$$" }]));
    h.get_by_label("Forget saved Report").click();
    h.run_steps(3);
    // Meanwhile (another window, the command line) "Report" was saved again.
    h.state().be.shared.lock().unwrap().slots.insert("mdi".into(), json!([{ "name": "Report", "command": "$I" }]));
    h.run_steps(2);
    clear(&h);
    h.get_by_role_and_label(Role::Button, "Undo").click();
    h.run_steps(3);
    assert!(calls(&h, "mdi_save").is_empty(), "the newer Report stays");
    let toasts: Vec<String> = h.state().be.shared.lock().unwrap().toasts.iter().map(|t| t.text.clone()).collect();
    assert!(toasts.contains(&"Not undone: a command named Report was saved since.".to_string()), "{toasts:?}");
}

// ---------------------------------------------------- firmware page

fn fw_rows() -> Value {
    json!([
        { "key": 0, "value": "10", "name": "Step pulse time", "unit": "µs", "kind": "decimal", "group": "Stepper", "changed": false, "help": "" },
        { "key": 130, "value": "300", "name": "X max travel", "unit": "mm", "kind": "decimal", "group": "X-axis", "changed": false, "help": "" }
    ])
}

/// Review R8-m5: the `$key` column is a quiet reference, dim, not the
/// accent colour of things to click.
#[test]
fn firmware_keys_are_dim() {
    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    h.state().be.shared.lock().unwrap().slots.insert("settings".into(), fw_rows());
    settings_page(&mut h, "Firmware");
    for key in ["$0", "$130"] {
        let r = runs(&h.output().shapes, key);
        assert!(!r.is_empty() && r.iter().all(|(c, _)| *c == T.dim), "{key}: {r:?}, want {:?}", T.dim);
    }
}

/// Plan 8a: emphasis uses the semibold face (egui's `strong()` with a
/// colour changes nothing).
#[test]
fn firmware_not_connected_line_is_semibold() {
    let mut off = machine("Idle");
    off.connection.state = ConnState::Disconnected;
    let mut h = harness(Tab::Settings, status(&off));
    settings_page(&mut h, "Firmware");
    let r = runs(&h.output().shapes, "Not connected");
    assert!(!r.is_empty() && r.iter().all(|(_, f)| *f == theme::ty::semibold()), "{r:?}");
}
