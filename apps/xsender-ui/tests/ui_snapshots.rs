//! Visual regression for the key screens, at 1600×1000 and 800×900.
//!
//! The headless harness has no GPU renderer (the `egui_kittest` `snapshot`
//! and `wgpu` features are not enabled), so these are structural snapshots:
//! for each scene the test checks the layout rules that must always hold
//! (safety actions present, cards apart, nothing clipped) and compares a text
//! snapshot – every interactive control with its role, name and rounded
//! rect, plus the state rail colour – against `tests/snapshots/<scene>.txt`.
//!
//! A missing snapshot is written on the first run. To accept a deliberate
//! change, run with `UPDATE_SNAPSHOTS=1` and review the diff.

mod common;
use common::*;
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{json, Value};
use std::path::PathBuf;
use xsender_core::state::{JobState, MachineState, PauseReason};
use xsender_ui::app::Tab;

type H = egui_kittest::Harness<'static, xsender_ui::app::App>;

const SIZES: [(f32, f32); 2] = [(1600.0, 1000.0), (800.0, 900.0)];

fn running() -> MachineState {
    let mut m = machine("Run");
    m.job.state = JobState::Running;
    m.job.total_lines = 200;
    m.job.current_line = 124;
    m
}

fn paused_toolchange() -> MachineState {
    let mut m = machine("Hold");
    m.job.state = JobState::Paused;
    m.job.total_lines = 200;
    m.job.current_line = 9;
    m.job.pause_reason = Some(PauseReason::ToolChange { tool: 2, line: 9 });
    m
}

/// One scene: the tab, the machine and the xsender settings it needs.
struct Scene {
    name: &'static str,
    tab: Tab,
    machine: fn() -> MachineState,
    config: fn() -> Value,
    /// A Settings page to open first.
    page: Option<&'static str>,
}

fn idle() -> MachineState {
    machine("Idle")
}
fn dark() -> Value {
    json!({ "ui_light": false, "ui_density": "comfortable" })
}
fn light() -> Value {
    json!({ "ui_light": true, "ui_density": "comfortable" })
}
fn shop_floor() -> Value {
    json!({ "ui_light": false, "ui_density": "shop_floor" })
}

const SCENES: [Scene; 7] = [
    Scene { name: "control_dark", tab: Tab::Control, machine: idle, config: dark, page: None },
    Scene { name: "control_light", tab: Tab::Control, machine: idle, config: light, page: None },
    Scene { name: "running_dark", tab: Tab::Control, machine: running, config: dark, page: None },
    Scene { name: "paused_toolchange", tab: Tab::Control, machine: paused_toolchange, config: dark, page: None },
    Scene { name: "narrow_running", tab: Tab::Control, machine: running, config: dark, page: None },
    Scene { name: "settings_safety", tab: Tab::Settings, machine: idle, config: dark, page: Some("Safety") },
    Scene { name: "shop_floor", tab: Tab::Control, machine: running, config: shop_floor, page: None },
];

fn render(scene: &Scene, w: f32, hh: f32) -> H {
    let m = (scene.machine)();
    let mut st = status(&m);
    if m.job.state != JobState::None {
        st["file"] = json!({ "name": "star.nc", "revision": 1, "info": { "total_lines": 200 } });
    }
    let mut h = harness_sized(scene.tab, st, w, hh);
    patch_config(&mut h, (scene.config)());
    if let Some(p) = scene.page {
        h.state_mut().open_page(p);
    }
    h.run_steps(6);
    h
}

/// The rules every scene keeps, whatever it looks like.
fn check_rules(h: &H, scene: &Scene, w: f32, hh: f32) {
    let at = format!("{} at {w}×{hh}", scene.name);
    let m = (scene.machine)();
    // Hold/Resume and a Stop are always there.
    assert!(h.query_all_by_label("Stop now").count() >= 1, "{at}: no Stop now");
    assert!(h.query_all_by_label("Hold").count() + h.query_all_by_label("Resume").count() + h.query_all_by_label("Continue job").count() >= 1, "{at}: no Hold or Resume");
    if matches!(m.job.state, JobState::Running | JobState::Paused) {
        assert!(h.query_all_by_label("Stop job").count() >= 1, "{at}: no Stop job while a job is active");
    }
    // Cards never overlap and nothing sticks out of the machine card.
    assert_no_overlap(&h.state().layout_rects().solid());
    let clipped = clipped_within_card(h);
    assert!(clipped.is_empty(), "{at}: controls past the card edge: {clipped:#?}");
}

/// Controls that start inside the machine card (its full height, so the
/// narrow layout's action bar below it does not count) and end past its
/// right edge.
fn clipped_within_card(h: &H) -> Vec<String> {
    use Role::*;
    let card = rect_of(h, "Machine panel");
    let interactive = |r: Role| matches!(r, Button | CheckBox | TextInput | SpinButton | ComboBox | Tab | Slider | RadioButton);
    h.query_all_by(move |n: &egui_kittest::kittest::AccessKitNode<'_>| {
        interactive(n.role())
            && n.bounding_box().is_some_and(|b| {
                let (x0, y0, x1) = (b.x0 as f32, b.y0 as f32, b.x1 as f32);
                x0 >= card.min.x && x0 < card.max.x && y0 >= card.min.y && y0 < card.max.y && x1 > card.max.x + 0.5
            })
    })
    .map(|n| format!("{:?} {:?} {:?}", n.accesskit_node().role(), n.accesskit_node().label(), n.rect()))
    .collect()
}

/// Interactive controls (role, name, rect rounded to 2 px) and the rail
/// colour, one per line in reading order.
fn snapshot_text(h: &H) -> String {
    use Role::*;
    let interactive = |r: Role| matches!(r, Button | CheckBox | TextInput | SpinButton | ComboBox | Tab | Slider | RadioButton);
    let round = |v: f32| (v / 2.0).round() * 2.0;
    let mut out = format!("rail {:?}\n", h.state().rail_color());
    for n in h.query_all_by(|n: &egui_kittest::kittest::AccessKitNode<'_>| interactive(n.role())) {
        let a = n.accesskit_node();
        let r = n.rect();
        out.push_str(&format!(
            "{:?} {:?} [{} {} {} {}]\n",
            a.role(),
            a.label().unwrap_or_default(),
            round(r.min.x),
            round(r.min.y),
            round(r.max.x),
            round(r.max.y)
        ));
    }
    out
}

fn snapshot_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("snapshots").join(format!("{name}.txt"))
}

/// Compares with the stored snapshot; writes it when missing or when
/// `UPDATE_SNAPSHOTS` is set.
fn compare(name: &str, got: &str) {
    let path = snapshot_path(name);
    let update = std::env::var_os("UPDATE_SNAPSHOTS").is_some();
    match std::fs::read_to_string(&path) {
        Ok(want) if !update => {
            if want != got {
                let first = want.lines().zip(got.lines()).enumerate().find(|(_, (a, b))| a != b);
                panic!(
                    "{name}: the screen changed (first difference at line {}: {:?}). If intended, run with UPDATE_SNAPSHOTS=1 and review tests/snapshots/{name}.txt",
                    first.map(|(i, _)| i + 1).unwrap_or_else(|| want.lines().count().min(got.lines().count()) + 1),
                    first.map(|(_, d)| d)
                );
            }
        }
        _ => {
            std::fs::create_dir_all(path.parent().expect("snapshot folder")).expect("create tests/snapshots");
            std::fs::write(&path, got).expect("write snapshot");
            eprintln!("wrote {}", path.display());
        }
    }
}

fn run_scene(name: &str) {
    let scene = SCENES.iter().find(|s| s.name == name).expect("scene");
    for (w, hh) in SIZES {
        // The narrow scene is about the stacked layout only.
        if scene.name == "narrow_running" && w > 1000.0 {
            continue;
        }
        let h = render(scene, w, hh);
        check_rules(&h, scene, w, hh);
        compare(&format!("{}_{}x{}", scene.name, w as u32, hh as u32), &snapshot_text(&h));
    }
}

#[test]
fn control_dark() {
    run_scene("control_dark");
}

#[test]
fn control_light() {
    run_scene("control_light");
    // Light tokens really are on (thread-local theme).
    assert!(xsender_ui::theme::is_light());
}

#[test]
fn running_dark() {
    run_scene("running_dark");
}

#[test]
fn paused_toolchange_scene() {
    run_scene("paused_toolchange");
}

#[test]
fn narrow_running() {
    run_scene("narrow_running");
}

#[test]
fn settings_safety() {
    run_scene("settings_safety");
}

#[test]
fn shop_floor_scene() {
    run_scene("shop_floor");
    assert_eq!(xsender_ui::theme::density(), xsender_ui::theme::Density::ShopFloor);
}

#[test]
fn snapshot_text_is_stable_between_renders() {
    // Two renders of the same scene give the same text, so the stored
    // snapshots only change when the screen does.
    let scene = &SCENES[2];
    let a = snapshot_text(&render(scene, 1600.0, 1000.0));
    let b = snapshot_text(&render(scene, 1600.0, 1000.0));
    assert_eq!(a, b);
}
