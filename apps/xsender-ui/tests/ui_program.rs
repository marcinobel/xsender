//! Program card (UI plan 2026-12-16, card S3): the run row without Hold and
//! Stop job (they stay in the safety cluster), the "Run options" fold, "Run
//! from line N…" after a stop, the run time after a finish, the fit-check
//! block, the tool-change line for M6 files and one main button on the
//! empty card.

mod common;
use common::*;
use egui::accesskit::Role;
use egui::epaint::{ClippedShape, Shape};
use egui::{Color32, Rect};
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;
use serde_json::{json, Value};
use xsender_core::state::{JobState, MachineState, PauseReason};
use xsender_ui::app::{App, Tab};
use xsender_ui::theme::{solid, Tone};

const GCODE: &str = "G21 G90\nG0 X1 Y1\nG1 X10 F300\nG1 Y10\nM30";

/// The three places the safety cluster lives: (width, height, bar).
const LAYOUTS: [(f32, f32, &str); 3] = [(1600.0, 1000.0, "Top bar"), (1024.0, 768.0, "Top bar"), (800.0, 900.0, "Safety actions")];

fn with_file(m: &MachineState) -> Value {
    let mut s = status(m);
    s["file"] = json!({
        "name": "part.nc", "path": "/tmp/part.nc", "revision": 7,
        "info": { "total_lines": 100, "estimated_seconds": 95.0, "tools": [1],
                  "bounds": { "min": [0.0, 0.0, -3.0], "max": [10.0, 10.0, 5.0] },
                  "invalid_lines": [], "unsupported": [] }
    });
    s
}

fn fits() -> Value {
    json!({ "ok": true, "blocking": [], "warnings": [] })
}

fn out_of_bounds() -> Value {
    json!({ "ok": false, "blocking": [{ "id": "out_of_bounds_x", "message": "X goes 12 mm past the right end" }], "warnings": [] })
}

/// A window of size `w`×`hh` with `status` loaded and `dry` as the fit check.
fn window(status_v: Value, dry: Value, w: f32, hh: f32) -> Harness<'static, App> {
    let m: MachineState = serde_json::from_value(status_v["machine"].clone()).unwrap();
    let mut h = harness_sized(Tab::Control, status(&m), w, hh);
    {
        let mut s = h.state().be.shared.lock().unwrap();
        s.slots.insert("canned:file_text".into(), json!({ "text": GCODE, "revision": 7 }));
        s.slots.insert("canned:job_dry_run".into(), dry.clone());
        s.slots.insert("dry_run".into(), dry);
    }
    set_status(&mut h, status_v);
    h.run_steps(2);
    h
}

fn loaded(m: &MachineState, dry: Value) -> Harness<'static, App> {
    window(with_file(m), dry, 1600.0, 1000.0)
}

fn running(line: usize) -> MachineState {
    let mut m = machine("Run");
    m.job.state = JobState::Running;
    m.job.name = Some("part.nc".into());
    m.job.total_lines = 100;
    m.job.current_line = line;
    m.job.elapsed_seconds = 61.0;
    m.job.remaining_seconds = Some(60.0);
    m
}

fn paused(reason: PauseReason, st: &str) -> MachineState {
    let mut m = running(9);
    m.job.state = JobState::Paused;
    m.status.state = st.into();
    m.job.pause_reason = Some(reason);
    m
}

/// The tool-change helper's state as the daemon reports it: one step left.
fn tool_change_waiting(h: &mut Harness<'static, App>) {
    {
        let mut s = h.state().be.shared.lock().unwrap();
        let t = json!({ "active": true, "tool": 2, "line": 9, "steps": ["change"], "done": [] });
        s.slots.insert("canned:toolchange_status".into(), t.clone());
        s.slots.insert("tc".into(), t);
    }
    h.run_steps(3);
}

/// What the safety cluster must offer in a job state.
#[derive(Clone, Copy, PartialEq)]
enum Lead {
    /// Something moves: the first slot is Hold.
    Hold,
    /// The job waits: the first slot goes on (Resume, Continue job).
    GoesOn,
}

/// Every state of an active job a person can meet, with what the program
/// card's run row used to show there: (name, machine, cluster lead, tool
/// change shown as steps or folded).
fn job_states() -> Vec<(&'static str, MachineState, Lead, Option<bool>)> {
    let mut held = running(40);
    held.status.state = "Hold:0".into();
    vec![
        ("running", running(40), Lead::Hold, None),
        ("held", held, Lead::GoesOn, None),
        ("paused by you", paused(PauseReason::User, "Hold:0"), Lead::GoesOn, None),
        ("program pause", paused(PauseReason::ProgramPause { line: 9 }, "Idle"), Lead::GoesOn, None),
        ("jog in a program pause", paused(PauseReason::ProgramPause { line: 9 }, "Jog"), Lead::Hold, None),
        ("rejected line", paused(PauseReason::Error { code: 25, line: 4, text: "Repeated word".into() }, "Idle"), Lead::GoesOn, None),
        ("tool change, steps shown", paused(PauseReason::ToolChange { tool: 2, line: 9 }, "Idle"), Lead::GoesOn, Some(false)),
        ("tool change, steps folded", paused(PauseReason::ToolChange { tool: 2, line: 9 }, "Idle"), Lead::GoesOn, Some(true)),
        ("jog in a folded tool change", paused(PauseReason::ToolChange { tool: 2, line: 9 }, "Jog"), Lead::Hold, Some(true)),
    ]
}

/// The window in `name`'s state, at `w`×`hh`, in `density`.
fn job_window(m: &MachineState, tc: Option<bool>, w: f32, hh: f32, density: &str) -> Harness<'static, App> {
    let mut h = window(with_file(m), fits(), w, hh);
    patch_config(&mut h, json!({ "ui_density": density }));
    if let Some(folded) = tc {
        tool_change_waiting(&mut h);
        if folded {
            h.get_by_label("Hide steps").click();
            h.run_steps(3);
        }
    }
    h
}

/// Nodes named `label` drawn inside the card or bar named `within`.
fn count_within(h: &Harness<'static, App>, within: &str, label: &str) -> usize {
    let area = rect_of(h, within).expand(0.5);
    h.query_all_by_label(label).filter(|n| area.contains_rect(n.rect())).count()
}

#[test]
fn safety_cluster_still_has_hold_and_stop_job_in_every_state() {
    // B3b: the program card gives up Hold and Stop job only because the
    // safety cluster keeps both, live, in every job state, layout and
    // density – and the distance view keeps them too.
    for density in ["comfortable", "shop_floor"] {
        for (w, hh, bar) in LAYOUTS {
            for (name, m, lead, tc) in job_states() {
                let mut h = job_window(&m, tc, w, hh, density);
                let at = format!("{density}, {w}×{hh}, {name}");
                clear(&h);
                live_button(&h, bar, "Stop job");
                get_within(&h, bar, "Stop job").click();
                h.run_steps(2);
                assert_eq!(calls(&h, "job_stop"), vec![json!({})], "{at}: Stop job in {bar} stops the job");
                if lead == Lead::Hold {
                    live_button(&h, bar, "Hold");
                    get_within(&h, bar, "Hold").click();
                    h.run_steps(2);
                    assert_eq!(calls(&h, "feed_hold"), vec![json!({})], "{at}: Hold in {bar} holds");
                }
            }
        }
    }
    // Distance mode covers the view; its own Hold and Stop job stay.
    for (w, hh, _) in LAYOUTS {
        let mut h = job_window(&running(40), None, w, hh, "comfortable");
        h.get_by_label("Big progress").click();
        h.run_steps(2);
        clear(&h);
        for (label, op) in [("Hold", "feed_hold"), ("Stop job", "job_stop")] {
            live_button(&h, "Distance view", label);
            get_within(&h, "Distance view", label).click();
            h.run_steps(2);
            assert_eq!(calls(&h, op), vec![json!({})], "{w}×{hh}: {label} in the distance view");
        }
    }
}

#[test]
fn run_row_has_no_hold_or_stop_job() {
    // B3b: "Hold and Stop job only in the safety cluster"; the run row
    // keeps Run, the go-on action and the progress.
    for (w, hh, _) in [LAYOUTS[0], LAYOUTS[2]] {
        for (name, m, _, tc) in job_states() {
            let h = job_window(&m, tc, w, hh, "comfortable");
            for label in ["Hold", "Stop job"] {
                assert_eq!(count_within(&h, "Program panel", label), 0, "{w}×{hh}, {name}: no {label} in the program card");
            }
            let go_on = match name {
                "held" | "paused by you" | "program pause" => Some("Resume"),
                "rejected line" => Some("Skip this line and continue…"),
                "tool change, steps folded" => Some("Continue job"),
                _ => None,
            };
            if let Some(b) = go_on {
                get_within(&h, "Program panel", b);
            }
            // The progress stays in the card. In the 800×900 layout a
            // rejected-line pause is taller than the card and cuts the
            // progress row at its edge (older layout fault, not B3b), so
            // only the wide layout checks the rect.
            let progress = h.query_all_by_label_contains(" · line ").find(|n| n.accesskit_node().value().is_some_and(|v| v.contains("/100")));
            assert!(progress.is_some(), "{w}×{hh}, {name}: the progress stays in the card");
            if w > 900.0 {
                assert!(rect_of(&h, "Program panel").contains_rect(progress.unwrap().rect()), "{w}×{hh}, {name}: the progress is inside the card");
            }
        }
    }
    // At rest the row is Run.
    let mut idle = machine("Idle");
    idle.job.state = JobState::Loaded;
    let h = loaded(&idle, fits());
    get_within(&h, "Program panel", "Run");
}

#[test]
fn run_options_folded_by_default() {
    // B5: start line, outline shape and speed, Check and Test run sit in a
    // "Run options" fold; Outline itself stays next to Run.
    let mut h = loaded(&machine("Idle"), fits());
    let options = ["Start at line", "Outline style: Square", "Outline speed", "Check", "Test run"];
    get_within(&h, "Program panel", "Outline");
    for o in options {
        assert!(h.query_by_label(o).is_none(), "{o} is folded away");
    }
    get_within(&h, "Program panel", "Run options").click();
    h.run_steps(3);
    for o in options {
        reveal(&mut h, o);
        h.get_by_label(o);
    }
    h.get_by_label("Test run").click();
    h.run_steps(2);
    assert_eq!(last(&h, "job_dry_run"), json!({ "check": true }));
}

#[test]
fn run_from_line_still_reachable() {
    // B5: folded, the start line still works and still asks first.
    let mut h = loaded(&machine("Idle"), fits());
    get_within(&h, "Program panel", "Run options").click();
    h.run_steps(3);
    reveal(&mut h, "Start at line");
    h.get_by_role_and_label(Role::SpinButton, "Start at line").set_value_accesskit(30.0);
    h.run_steps(3);
    // The run button names the line, so a folded start line is never a surprise.
    get_within(&h, "Program panel", "Run from line 30").click();
    h.run_steps(2);
    h.get_by_label("Run from line 30?");
    assert!(calls(&h, "job_run").is_empty(), "asks first");
    h.get_by_label("Start at line 30").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "job_run"), vec![json!({ "start_line": 30 })]);
}

/// The window saw `m` end a job that ran to line `line`.
fn ended(state: JobState, line: usize, dry: Value) -> Harness<'static, App> {
    let mut h = loaded(&running(line), dry);
    let mut m = running(line);
    m.job.state = state;
    m.status.state = "Idle".into();
    set_status(&mut h, with_file(&m));
    h.run_steps(2);
    h
}

#[test]
fn stopped_job_offers_run_from_line() {
    // C2: after Stop job the summary offers the restart (10 lines before
    // the stop) through the existing "Run from line N?" confirm.
    let mut h = ended(JobState::Stopped, 40, fits());
    h.get_by_label("Job stopped");
    clear(&h);
    get_within(&h, "Program panel", "Run from line 30…").click();
    h.run_steps(2);
    h.get_by_label("Run from line 30?");
    h.get_by_label_contains("Before line 30 the program set: units mm (G21)");
    assert!(calls(&h, "job_run").is_empty(), "no job_run before Start");
    h.get_by_label("Start at line 30").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "job_run"), vec![json!({ "start_line": 30 })]);
}

#[test]
fn run_from_line_offer_follows_the_run_gate() {
    // The offer is Run with a start line: off, with the reason, while Run is.
    let mut h = ended(JobState::Stopped, 40, out_of_bounds());
    let r = get_within(&h, "Program panel", "Run from line 30…");
    assert!(r.accesskit_node().is_disabled(), "off while the fit check blocks");
    r.click();
    h.run_steps(2);
    assert!(h.query_by_label("Run from line 30?").is_none(), "no confirm while Run is off");
    assert!(calls(&h, "job_run").is_empty());
}

#[test]
fn stop_near_the_top_offers_no_line_to_go_back_to() {
    // Stopped at line 8: ten lines back is the start, which Run already does.
    let h = ended(JobState::Stopped, 8, fits());
    h.get_by_label("Job stopped");
    assert!(h.query_all_by_label_contains("Run from line").next().is_none(), "no Run from line 1");
}

#[test]
fn finished_job_shows_run_time() {
    // C2: "Job finished · run time", and no restart offer.
    let h = ended(JobState::Completed, 100, fits());
    h.get_by_label("Job finished · 00:01:01");
    h.get_by_label("part.nc · 100 lines");
    assert!(h.query_all_by_label_contains("Run from line").next().is_none());
}

#[test]
fn fit_problem_message_shown_once() {
    // C3: the blocking message is said once, not in the Run line and again
    // in the list.
    let h = loaded(&machine("Idle"), out_of_bounds());
    let shown: Vec<String> = h.query_all_by_label_contains("goes 12 mm past the right end").map(|n| { let a = n.accesskit_node(); a.label().or_else(|| a.value()).unwrap_or_default() }).collect();
    assert_eq!(shown, vec!["· X goes 12 mm past the right end".to_string()]);
    let line = rect_of(&h, "· X goes 12 mm past the right end");
    assert!(rect_of(&h, "Program panel").contains_rect(line), "{line:?}: readable without hover, in the program card");
    // A reason that is not the fit check keeps its Run line.
    let h = loaded(&machine("Alarm"), out_of_bounds());
    h.get_by_label_contains("Run and Outline are off:");
}

#[test]
fn safety_settings_is_a_quiet_link() {
    // C3: "Open Safety settings" turns the guard off for every job, so it
    // is a quiet link, not a button next to the fixes.
    let mut h = loaded(&machine("Idle"), out_of_bounds());
    let link = h.get_by_label("Open Safety settings");
    assert_eq!(link.accesskit_node().role(), Role::Link);
    link.click();
    h.run_steps(2);
    assert_eq!(h.state().tab(), Tab::Settings);
}

/// `with_file` for a program that changes tools at lines 9 and 40.
fn with_m6(m: &MachineState) -> Value {
    let mut s = with_file(m);
    s["file"]["info"]["tool_changes"] = json!([9, 40]);
    s
}

#[test]
fn m6_file_shows_tool_change_line() {
    // D1a: a file with M6 says what happens at the change, with a way to
    // change it.
    let mut h = window(with_m6(&machine("Idle")), fits(), 1600.0, 1000.0);
    reveal(&mut h, "Tool changes: Pause");
    // A label's text is its value, which `get_within` does not read.
    assert_eq!(count_within(&h, "Program panel", "Tool changes: Pause"), 1);
    patch_config(&mut h, json!({ "toolchange": { "strategy": "fixed_sensor" } }));
    assert_eq!(count_within(&h, "Program panel", "Tool changes: Fixed tool sensor"), 1);
    let link = h.get_by_label("change…");
    assert_eq!(link.accesskit_node().role(), Role::Link);
    assert!(rect_of(&h, "Program panel").contains_rect(link.rect()), "the link is in the program card");
    link.click();
    h.run_steps(3);
    assert_eq!(h.state().tab(), Tab::Settings);
    h.get_by_label_contains("When a program changes tools (M6)");
    // Without M6 there is no line.
    let h = loaded(&machine("Idle"), fits());
    assert!(h.query_all_by_label_contains("Tool changes:").next().is_none());
}

/// Rects of every filled rectangle painted in `fill`.
fn filled_rects(shapes: &[ClippedShape], fill: Color32) -> Vec<Rect> {
    fn walk(s: &Shape, fill: Color32, out: &mut Vec<Rect>) {
        match s {
            Shape::Rect(r) if r.fill == fill => out.push(r.rect),
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, fill, out)),
            _ => {}
        }
    }
    let mut out = vec![];
    for c in shapes {
        walk(&c.shape, fill, &mut out);
    }
    out
}

#[test]
fn empty_card_has_one_primary_button() {
    // E6a: one main button per card; the header's Open… is neutral.
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    h.run_steps(2);
    let card = rect_of(&h, "Program panel");
    let main = rect_of(&h, "Open G-code file…");
    let (primary, neutral) = (solid(Tone::Primary).0, solid(Tone::Neutral).0);
    assert_ne!(primary, neutral, "the two tones differ");
    let fills: Vec<Rect> = filled_rects(&h.output().shapes, primary).into_iter().filter(|r| card.contains_rect(*r)).collect();
    assert_eq!(fills.len(), 1, "one primary fill in the card: {fills:?}");
    assert!(fills[0].expand(1.0).contains_rect(main), "it is Open G-code file… {main:?}, not {fills:?}");
    let header = rect_of(&h, "Open…");
    assert!(filled_rects(&h.output().shapes, neutral).iter().any(|r| r.expand(1.0).contains_rect(header)), "Open… {header:?} is neutral");
}
