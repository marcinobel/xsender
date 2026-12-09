//! Window layout: the cards, bars and toolbar never overlap, the rendered
//! cards sit in their layout rects, and the machine card does not move when
//! the tab or the Settings page changes.

mod common;
use common::*;
use egui_kittest::kittest::Queryable;
use xsender_ui::app::{Tab, SETTINGS_PAGES, TOOL_PAGES};

const SIZES: [(f32, f32); 2] = [(1600.0, 1000.0), (800.0, 900.0)];

#[test]
fn layout_rects_do_not_overlap() {
    for (w, hh) in SIZES {
        let h = harness_sized(Tab::Control, status(&machine("Idle")), w, hh);
        let r = h.state().layout_rects();
        assert_no_overlap(&r.solid());
        // Everything is inside the window.
        let full = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, hh));
        for (name, rect) in r.solid() {
            assert!(!rect.is_positive() || full.contains_rect(rect), "{name} {rect:?} leaves the {w}×{hh} window");
        }
    }
}

#[test]
fn rendered_cards_stay_in_their_rects_and_apart() {
    for (w, hh) in SIZES {
        let h = harness_sized(Tab::Control, status(&machine("Idle")), w, hh);
        let r = h.state().layout_rects();
        let mut shown = vec![("program", rect_of(&h, "Program panel")), ("machine", rect_of(&h, "Machine panel"))];
        if r.console.is_positive() {
            shown.push(("console", rect_of(&h, "Console panel")));
        }
        for (name, got) in &shown {
            let want = match *name {
                "program" => r.program,
                "machine" => r.machine,
                _ => r.console,
            };
            assert!(want.expand(0.5).contains_rect(*got), "{w}×{hh}: {name} drawn at {got:?}, layout {want:?}");
        }
        shown.push(("top bar", r.top_bar));
        shown.push(("status bar", r.status_bar));
        assert_no_overlap(&shown);
    }
}

#[test]
fn machine_card_left_edge_is_the_same_on_every_tab_and_page() {
    for (w, hh) in SIZES {
        let mut xs = vec![];
        for tab in Tab::ALL {
            let h = harness_sized(tab, status(&machine("Idle")), w, hh);
            xs.push((format!("{tab:?}"), rect_of(&h, "Machine panel").min.x));
        }
        let mut h = harness_sized(Tab::Settings, status(&machine("Idle")), w, hh);
        for page in SETTINGS_PAGES {
            h.state_mut().open_page(page);
            h.run_steps(3);
            xs.push((format!("Settings › {page}"), rect_of(&h, "Machine panel").min.x));
        }
        let first = xs[0].1;
        for (what, x) in &xs {
            assert_eq!(*x, first, "{w}×{hh}: machine card min.x on {what} is {x}, Control has {first}");
        }
    }
}

#[test]
fn machine_card_width_does_not_follow_its_content() {
    let mut h = harness(Tab::Settings, status(&machine("Idle")));
    let want = h.state().layout_rects().machine.width();
    for page in SETTINGS_PAGES {
        h.state_mut().open_page(page);
        h.run_steps(3);
        let got = rect_of(&h, "Machine panel").width();
        assert!((got - want).abs() < 1.0, "Settings › {page}: card is {got} wide, layout says {want}");
    }
}

#[test]
fn narrow_layout_reserves_the_action_bar_and_drops_the_docked_console() {
    let h = harness_sized(Tab::Control, status(&machine("Idle")), 800.0, 900.0);
    let r = h.state().layout_rects();
    assert!(r.action_bar.is_positive());
    assert!(!r.console.is_positive());
    assert!(h.query_by_label("Console panel").is_none());
}

#[test]
fn hiding_the_panel_widens_the_view_column() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    let before = h.state().layout_rects();
    h.get_by_label("Hide panel").click();
    h.run_steps(3);
    let after = h.state().layout_rects();
    assert!(after.machine.width() < before.machine.width());
    assert!(after.console.max.x > before.console.max.x, "console grows into the freed space");
}

#[test]
fn no_control_is_clipped_by_the_fixed_machine_card_width() {
    let mut bad = vec![];
    for tab in Tab::ALL {
        let h = harness(tab, status(&machine("Idle")));
        bad.extend(clipped_controls(&h).into_iter().map(|c| format!("{tab:?}: {c}")));
    }
    for (tab, pages) in [(Tab::Settings, &SETTINGS_PAGES[..]), (Tab::Tools, &TOOL_PAGES[..])] {
        let mut h = harness(tab, status(&machine("Idle")));
        for page in pages {
            h.state_mut().open_page(page);
            h.run_steps(3);
            bad.extend(clipped_controls(&h).into_iter().map(|c| format!("{tab:?} › {page}: {c}")));
        }
    }
    let mut h = harness(Tab::Info, status(&machine("Idle")));
    for page in ["Statistics", "History", "Maintenance", "About", "Machine"] {
        h.get_by_label(page).click();
        h.run_steps(3);
        bad.extend(clipped_controls(&h).into_iter().map(|c| format!("Info › {page}: {c}")));
    }
    assert!(bad.is_empty(), "controls past the card edge:\n{}", bad.join("\n"));
}

#[test]
fn program_card_controls_fit_in_every_job_state() {
    use xsender_core::state::{JobState, PauseReason};
    let reasons = [
        (JobState::Loaded, None),
        (JobState::Running, None),
        (JobState::Paused, Some(PauseReason::User)),
        (JobState::Paused, Some(PauseReason::ToolChange { tool: 2, line: 9 })),
        (JobState::Paused, Some(PauseReason::Error { code: 20, line: 9, text: "Unsupported command".into() })),
        (JobState::Paused, Some(PauseReason::ProgramPause { line: 3 })),
    ];
    let mut bad = vec![];
    for (job, reason) in reasons {
        let mut m = machine("Idle");
        m.job.state = job;
        m.job.total_lines = 20;
        m.job.current_line = 9;
        m.job.pause_reason = reason.clone();
        let mut h = harness(Tab::Control, status(&machine("Idle")));
        {
            let mut s = h.state().be.shared.lock().unwrap();
            s.slots.insert("canned:file_text".into(), serde_json::json!({ "text": "T2 M6\nG0 X1\n", "revision": 7 }));
            let t = serde_json::json!({ "active": true, "tool": 2, "line": 9, "steps": ["change", "set_z"], "done": [] });
            s.slots.insert("canned:toolchange_status".into(), t.clone());
            s.slots.insert("tc".into(), t);
        }
        let mut st = status(&m);
        st["file"] = serde_json::json!({ "name": "a-rather-long-program-name-for-the-card.nc", "path": "/tmp/a.nc", "revision": 7, "info": { "total_lines": 20 } });
        set_status(&mut h, st);
        h.run_steps(3);
        // The tool-change helper also offers its second-step buttons.
        if let Some(n) = h.query_by_label("Skip the steps…") {
            n.click();
            h.run_steps(2);
        }
        bad.extend(clipped_in(&h, "Program panel").into_iter().map(|c| format!("{job:?} {reason:?}: {c}")));
    }
    assert!(bad.is_empty(), "controls past the program card edge:\n{}", bad.join("\n"));
}

/// The narrow DRO keeps each work value next to its axis letter, the
/// machine value next to the work value, and the captions over their
/// columns – no wide empty field between a letter and its number.
#[test]
fn narrow_dro_keeps_values_next_to_their_axis_letters() {
    let mut m = machine("Idle");
    m.status.wpos = [12.5, -340.25, 7.0];
    for (w, hh) in SIZES {
        let h = harness_sized(Tab::Control, status(&m), w, hh);
        let panel = rect_of(&h, "Machine panel");
        let work = h.query_all_by_label_contains("work position").map(|n| n.rect()).collect::<Vec<_>>();
        let machine_pos = h.query_all_by_label_contains("machine position").map(|n| n.rect()).collect::<Vec<_>>();
        assert_eq!(work.len(), 3, "{w}×{hh}: three work values");
        for (i, ax) in ["X", "Y", "Z"].into_iter().enumerate() {
            let v = work[i];
            let letter = h
                .query_all_by_label(ax)
                .map(|n| n.rect())
                .find(|r| panel.contains_rect(*r) && r.max.x <= v.min.x && r.center().y > v.min.y && r.center().y < v.max.y)
                .unwrap_or_else(|| panic!("{w}×{hh}: no {ax} letter beside {v:?}"));
            assert!(v.min.x - letter.max.x < 24.0, "{w}×{hh}: {ax} value {v:?} starts far from its letter {letter:?}");
            assert!(v.max.x - letter.max.x <= 232.0, "{w}×{hh}: {ax} digits end {}px from the letter", v.max.x - letter.max.x);
            assert!(machine_pos[i].min.x - v.max.x < 24.0, "{w}×{hh}: {ax} machine value {:?} far from the work value {v:?}", machine_pos[i]);
        }
        let caption = rect_of(&h, "WORK");
        assert!((caption.min.x - work[0].min.x).abs() < 2.0, "{w}×{hh}: WORK {caption:?} over the value column {:?}", work[0]);
        let caption = rect_of(&h, "MACHINE");
        assert!((caption.min.x - machine_pos[0].min.x).abs() < 2.0, "{w}×{hh}: MACHINE {caption:?} over the machine column {:?}", machine_pos[0]);
    }
}

/// The program facts: each name sits level with its value, and the values
/// end inside the card's padding (they used to run to the card edge).
#[test]
fn program_facts_line_up_and_stay_inside_the_padding() {
    let mut st = status(&machine("Idle"));
    st["file"] = serde_json::json!({
        "name": "facts.nc", "path": "/tmp/facts.nc", "revision": 7,
        "info": { "total_lines": 2708, "estimated_seconds": 754.0, "tools": [1, 2],
                  "bounds": { "min": [-12.5, -97.55, -3.0], "max": [85.0, 0.0, 5.0] },
                  "feed_range": [300.0, 2500.0], "spindle_range": [12000.0, 18000.0] }
    });
    let h = harness(Tab::Control, st);
    let card = rect_of(&h, "Program panel");
    let pad = f32::from(xsender_ui::theme::layout::current().card_pad);
    let in_card = |label: &str| h.query_all_by_label(label).map(|n| n.rect()).find(|r| card.contains_rect(*r)).unwrap_or_else(|| panic!("no `{label}` in the program card"));
    for (key, value) in [
        ("Lines", "2708"),
        ("Run time", "00:12:34"),
        ("Y", "-97.55 → 0.00  (97.55)"),
        ("Tools", "T1 T2"),
        ("Feeds", "300–2500 mm/min"),
        ("Spindle", "12000–18000 rpm"),
    ] {
        let (k, v) = (in_card(key), in_card(value));
        assert!((k.center().y - v.center().y).abs() <= 1.0, "{key} {k:?} is not level with {value} {v:?}");
        assert!(v.max.x <= card.max.x - pad + 0.5, "{value} {v:?} runs into the card's padding (card {card:?})");
    }
}
