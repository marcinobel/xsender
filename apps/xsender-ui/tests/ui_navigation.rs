//! Navigation, dialogs and the console (UI plan 2026-12-16, wave 2, stream
//! S9): the page switches of Tools and Info are the one sub-navigation, the
//! editor, the notification list and the console pop-out use the one
//! dialog frame, and a forgotten saved command can be taken back.

mod common;
use common::*;
use egui::accesskit::Role;
use egui::epaint::{ClippedShape, Shape};
use egui::{Color32, Rect};
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;
use serde_json::{json, Value};
use xsender_core::state::MachineState;
use xsender_ui::app::{App, Tab};
use xsender_ui::theme;

type H = Harness<'static, App>;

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

/// Fills of the rectangles painted exactly over `r` (a segment's frame).
fn fills_at(shapes: &[ClippedShape], r: Rect) -> Vec<Color32> {
    flat(shapes)
        .into_iter()
        .filter_map(|s| match s {
            Shape::Rect(rs) if (rs.rect.min - r.min).length() < 1.0 && (rs.rect.max - r.max).length() < 1.0 => Some(rs.fill),
            _ => None,
        })
        .collect()
}

// ------------------------------------------------------------------ E5b

/// The pages of `list` as (label, rect, selected), in the order shown. Only
/// tabs inside the named tab list count, so a main tab of the same name is
/// not mixed in. (Info's first page is "Overview": the lead's commit 6de937f,
/// "After the tab rename (D6b) two tabs were named Machine (the main tab
/// and the Info page)".)
fn subnav_pages(h: &H, list: &str, pages: &[&str]) -> Result<Vec<(String, Rect, Option<bool>)>, String> {
    let Some(nav) = h.query_by_role_and_label(Role::TabList, list) else {
        return Err(format!("no tab list `{list}`"));
    };
    pages
        .iter()
        .map(|p| {
            let tab = nav.query_by_role_and_label(Role::Tab, p).ok_or_else(|| format!("`{list}` has no tab `{p}`"))?;
            Ok((p.to_string(), tab.rect(), tab.accesskit_node().is_selected()))
        })
        .collect()
}

/// The width a subnav segment needs to show `label` selected: its semibold
/// small text, the check mark (12) and its gap (4), and the side padding.
fn segment_need(h: &H, label: &str) -> f32 {
    let small = h.ctx.global_style().text_styles[&egui::TextStyle::Small].size;
    let text = h.ctx.fonts_mut(|f| f.layout_no_wrap(label.to_string(), egui::FontId::new(small, theme::ty::semibold()), Color32::WHITE).size().x);
    text + 12.0 + 4.0 + 2.0 * theme::space::XS
}

/// Checks one sub-navigation: a tab list of `pages`, only `current`
/// selected, one row of segments one gap apart – equal while every label
/// fits an equal share, else each at least as wide as its label needs –
/// the selected one on the soft accent fill. Returns what is wrong.
fn subnav_faults(h: &H, list: &str, pages: &[&str], current: &str) -> Vec<String> {
    let rows = match subnav_pages(h, list, pages) {
        Ok(r) => r,
        Err(e) => return vec![e],
    };
    let mut bad = vec![];
    for (label, _, selected) in &rows {
        let want = Some(label == current);
        if *selected != want {
            bad.push(format!("{list} › {label}: selected {selected:?}, want {want:?}"));
        }
    }
    let rects: Vec<Rect> = rows.iter().map(|r| r.1).collect();
    if !rects.windows(2).all(|p| (p[0].center().y - p[1].center().y).abs() < 0.5) {
        bad.push(format!("{list}: segments not on one row: {rects:?}"));
    }
    // The segments sit one gap apart, as one component.
    let gaps: Vec<f32> = rects.windows(2).map(|p| p[1].min.x - p[0].max.x).collect();
    if !gaps.windows(2).all(|g| (g[0] - g[1]).abs() < 1.0) {
        bad.push(format!("{list}: segments not evenly spaced: {rects:?}"));
    }
    // Review R2-m3: equal widths while every label fits an equal share; a
    // longer label widens its segment rather than being cut, while the row
    // has room for every need (`subnav_labels_are_never_cut_when_the_row_
    // has_room`, lead's change after S9's report).
    let widths: Vec<f32> = rects.iter().map(|r| r.width()).collect();
    let total: f32 = widths.iter().sum();
    let share = (total / widths.len().max(1) as f32).floor();
    let needs: Vec<f32> = rows.iter().map(|(l, _, _)| segment_need(h, l)).collect();
    if needs.iter().all(|n| *n <= share) || needs.iter().sum::<f32>() > total + 1.0 {
        if !widths.windows(2).all(|w| (w[0] - w[1]).abs() < 1.0) {
            bad.push(format!("{list}: every label fits an equal share ({share}), but the widths differ: {widths:?}"));
        }
    } else {
        for ((label, _, _), (w, need)) in rows.iter().zip(widths.iter().zip(&needs)) {
            if *w < need - 0.5 {
                bad.push(format!("{list} › {label}: {w:.1} wide, its label needs {need:.1}"));
            }
        }
    }
    if let Some((_, r, _)) = rows.iter().find(|(l, _, _)| l == current)
        && !fills_at(&h.output().shapes, *r).contains(&theme::T.accent_soft)
    {
        bad.push(format!("{list} › {current}: no selected fill"));
    }
    bad
}

/// Clicks page `page` of the tab list `list`.
fn open_subpage(h: &mut H, list: &str, page: &str) {
    h.get_by_role_and_label(Role::TabList, list).get_by_role_and_label(Role::Tab, page).click();
    h.run_steps(3);
}

#[test]
fn every_subnav_is_the_same_component() {
    // Plan E5b: "Tools, Info and Settings page switches use
    // `ui_kit::subnav`". Settings is paused (see the S9 report).
    let mut bad = vec![];

    let mut h = harness(Tab::Tools, status(&machine("Idle")));
    patch_config(&mut h, json!({ "rotary": { "show_tab": true } }));
    let tools = ["Surface", "Calibrate", "Rotary"];
    bad.extend(subnav_faults(&h, "Tools pages", &tools, "Surface"));
    if bad.is_empty() {
        open_subpage(&mut h, "Tools pages", "Calibrate");
        bad.extend(subnav_faults(&h, "Tools pages", &tools, "Calibrate"));
        if h.query_by_label("Movement tuning…").is_none() {
            bad.push("Tools › Calibrate did not open".into());
        }
    }

    let mut h = harness(Tab::Info, status(&machine("Idle")));
    // "Overview", not "Machine": the lead's commit 6de937f, "After the tab
    // rename (D6b) two tabs were named Machine (the main tab and the Info
    // page)". The owner did not name it; it waits for the owner.
    let info = ["Overview", "Jobs", "Maintenance", "About"];
    bad.extend(subnav_faults(&h, "Info pages", &info, "Overview"));
    if subnav_pages(&h, "Info pages", &info).is_ok() {
        open_subpage(&mut h, "Info pages", "About");
        bad.extend(subnav_faults(&h, "Info pages", &info, "About"));
        if h.query_by_label("Save diagnostics…").is_none() {
            bad.push("Info › About did not open".into());
        }
    }
    assert!(bad.is_empty(), "sub-navigation faults:\n{}", bad.join("\n"));
}

const GCODE: &str = "G21 G90\nG0 X1 Y1\nG1 X10 F300\nG1 Y10\nM30";

fn with_file(m: &MachineState) -> Value {
    let mut s = status(m);
    s["file"] = json!({
        "name": "part.nc", "path": "/tmp/part.nc", "revision": 7,
        "info": { "total_lines": 5, "estimated_seconds": 95.0, "tools": [],
                  "feed_range": [300.0, 300.0], "spindle_range": [0.0, 0.0],
                  "bounds": { "min": [0.0, 0.0, 0.0], "max": [10.0, 10.0, 0.0] },
                  "invalid_lines": [], "unsupported": [] }
    });
    s
}

/// Checks that `title` is shown in the one dialog look – a window named
/// `title` holding a level-2 heading `title` and a "Close <title>" button
/// on the heading's row – then closes it with that button and checks it is
/// gone (each of these windows shows exactly while its state is open).
/// Returns what is wrong.
fn dialog_faults(h: &mut H, title: &str) -> Vec<String> {
    let Some(win) = h.query_by_role_and_label(Role::Window, title) else {
        return vec![format!("{title}: no window")];
    };
    let mut bad = vec![];
    match win.query_by_role_and_label(Role::Heading, title) {
        Some(head) => {
            if head.accesskit_node().level() != Some(2) {
                bad.push(format!("{title}: heading level {:?}, want 2", head.accesskit_node().level()));
            }
            match win.query_by_role_and_label(Role::Button, &format!("Close {title}")) {
                Some(close) if (close.rect().center().y - head.rect().center().y).abs() <= 1.0 && close.rect().min.x > head.rect().max.x => {}
                Some(close) => bad.push(format!("{title}: close {:?} is not right of the title {:?} on its row", close.rect(), head.rect())),
                None => bad.push(format!("{title}: no `Close {title}` button")),
            }
        }
        None => bad.push(format!("{title}: no heading `{title}` in the window")),
    }
    if !bad.is_empty() {
        return bad;
    }
    h.get_by_role_and_label(Role::Button, &format!("Close {title}")).click();
    h.run_steps(3);
    if h.query_by_role_and_label(Role::Window, title).is_some() {
        bad.push(format!("{title}: still open after Close"));
    }
    bad
}

#[test]
fn windows_use_dialog_frame() {
    // Plan E5b: "Edit program, Notifications and the Console pop-out use
    // `ui_kit::dialog`".
    let mut bad = vec![];

    let m = machine("Idle");
    let mut h = harness(Tab::Control, status(&m));
    h.state().be.shared.lock().unwrap().slots.insert("canned:file_text".into(), json!({ "text": GCODE, "revision": 7 }));
    set_status(&mut h, with_file(&m));
    h.run_steps(2);
    h.get_by_label("More program actions").click();
    h.run_steps(2);
    h.get_by_label("Edit").click();
    h.run_steps(3);
    bad.extend(dialog_faults(&mut h, "Edit program"));

    let mut h = harness(Tab::Control, status(&machine("Idle")));
    h.get_by_label_contains("Notifications,").click();
    h.run_steps(3);
    bad.extend(dialog_faults(&mut h, "Notifications"));

    let mut h = harness(Tab::Control, status(&machine("Idle")));
    h.get_by_label("Pop out").click();
    h.run_steps(3);
    let console = dialog_faults(&mut h, "Console");
    if console.is_empty() && h.query_by_label("Pop out").is_none() {
        bad.push("Console: closing the pop-out does not dock it again".into());
    }
    bad.extend(console);

    assert!(bad.is_empty(), "dialog faults:\n{}", bad.join("\n"));
}

// ------------------------------------------------------------------ F8b

/// The Control tab with one saved console command, `Modes` = `$G`.
/// Forgetting it empties the list, as the daemon's reply would.
fn saved_command() -> H {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    {
        let mut s = h.state().be.shared.lock().unwrap();
        s.slots.insert("mdi".into(), json!([{ "name": "Modes", "command": "$G" }]));
        s.slots.insert("canned:mdi_list".into(), json!([{ "name": "Modes", "command": "$G" }]));
        s.slots.insert("canned:mdi_delete".into(), json!([]));
    }
    h.run_steps(3);
    h
}

const FORGOT: &str = "Saved command forgotten: Modes";

#[test]
fn forgotten_saved_command_can_be_undone() {
    // Plan F8b: "Console saved commands: \"Forget saved …\" gives an Undo
    // toast".
    let mut h = saved_command();
    assert!(h.query_by_label(FORGOT).is_none(), "no toast before a forget");
    h.get_by_label("Forget saved Modes").click();
    h.run_steps(3);
    assert_eq!(calls(&h, "mdi_delete"), vec![json!({ "name": "Modes" })]);
    assert!(h.query_by_label("Send saved Modes").is_none(), "the list is empty now");
    // The toast stays although the saved row is gone with the last command.
    assert!(h.query_by_label(FORGOT).is_some(), "an undo toast says what was forgotten");
    assert!(calls(&h, "mdi_save").is_empty(), "nothing saved before Undo");
    h.get_by_role_and_label(Role::Button, "Undo").click();
    h.run_steps(3);
    // Name and command both come back, the command not the label.
    assert_eq!(calls(&h, "mdi_save"), vec![json!({ "name": "Modes", "command": "$G" })]);
    assert!(h.query_by_label(FORGOT).is_none(), "the toast closes after Undo");
}

#[test]
fn dismissed_forget_toast_saves_nothing() {
    let mut h = saved_command();
    h.get_by_label("Forget saved Modes").click();
    h.run_steps(3);
    assert!(h.query_by_label(FORGOT).is_some());
    h.get_by_role_and_label(Role::Button, "Dismiss notification").click();
    h.run_steps(3);
    assert!(h.query_by_label(FORGOT).is_none(), "dismissed");
    assert!(calls(&h, "mdi_save").is_empty(), "a dismissed forget stays forgotten");
}

#[test]
fn a_second_forget_replaces_the_undo() {
    // In the pop-out, where the saved row stays next to the toast.
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    {
        let mut s = h.state().be.shared.lock().unwrap();
        let two = json!([{ "name": "Modes", "command": "$G" }, { "name": "Report", "command": "$$" }]);
        s.slots.insert("mdi".into(), two.clone());
        s.slots.insert("canned:mdi_list".into(), two);
    }
    h.run_steps(3);
    h.get_by_label("Pop out").click();
    h.run_steps(3);
    h.get_by_label("Forget saved Modes").click();
    h.run_steps(3);
    h.get_by_label("Forget saved Report").click();
    h.run_steps(3);
    assert!(h.query_by_label(FORGOT).is_none(), "one toast: the newest forget");
    assert!(h.query_by_label("Saved command forgotten: Report").is_some(), "the toast names the newest forget");
    h.get_by_role_and_label(Role::Button, "Undo").click();
    h.run_steps(3);
    assert_eq!(calls(&h, "mdi_save"), vec![json!({ "name": "Report", "command": "$$" })]);
}

#[test]
fn forget_toast_keeps_the_console_in_its_card() {
    // The docked console card has a fixed height, too short in Shop floor
    // for the log, the command line, the saved commands and a toast. While
    // the undo toast shows it takes the saved commands' row, so the command
    // line and Undo stay inside the card; the row comes back after it.
    for density in ["comfortable", "shop_floor"] {
        let mut h = harness(Tab::Control, status(&machine("Idle")));
        patch_config(&mut h, json!({ "ui_density": density }));
        {
            let mut s = h.state().be.shared.lock().unwrap();
            let two = json!([{ "name": "Modes", "command": "$G" }, { "name": "Report", "command": "$$" }]);
            s.slots.insert("mdi".into(), two.clone());
            s.slots.insert("canned:mdi_list".into(), two);
        }
        h.run_steps(3);
        h.get_by_label("Forget saved Modes").click();
        h.run_steps(3);
        let card = rect_of(&h, "Console panel");
        for (role, label) in [(Role::TextInput, "Console command"), (Role::Button, "Undo")] {
            let r = h.query_by_role_and_label(role, label).unwrap_or_else(|| panic!("{density}: no `{label}` after a forget")).rect();
            assert!(r.max.y <= card.max.y + 0.5, "{density}: {label} {r:?} past the bottom of the console card {card:?}");
        }
        assert!(h.query_by_label("Send saved Report").is_none(), "{density}: the toast takes the saved row");
        h.get_by_role_and_label(Role::Button, "Dismiss notification").click();
        h.run_steps(3);
        let r = h.get_by_role_and_label(Role::Button, "Send saved Report").rect();
        assert!(r.max.y <= card.max.y + 0.5, "{density}: the saved row is back inside the card: {r:?}");
    }
}

#[test]
fn popped_console_shows_saved_commands_and_the_toast() {
    // The pop-out window has room for both.
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    {
        let mut s = h.state().be.shared.lock().unwrap();
        let two = json!([{ "name": "Modes", "command": "$G" }, { "name": "Report", "command": "$$" }]);
        s.slots.insert("mdi".into(), two.clone());
        s.slots.insert("canned:mdi_list".into(), two);
    }
    h.run_steps(3);
    h.get_by_label("Pop out").click();
    h.run_steps(3);
    h.get_by_label("Forget saved Modes").click();
    h.run_steps(3);
    assert!(h.query_by_label("Saved command forgotten: Modes").is_some(), "the toast shows");
    assert!(h.query_by_label("Send saved Report").is_some(), "the saved row stays in the pop-out");
}

#[test]
fn subnav_labels_are_never_cut_when_the_row_has_room() {
    // S9 found "Maintenance" cut to "Maintenan…" on the wide layout: equal
    // segments were narrower than its text, though the row as a whole had
    // room. Each page, selected (semibold, with its check mark), must get a
    // segment as wide as its text, check and padding.
    let mut h = harness(Tab::Info, status(&machine("Idle")));
    h.run_steps(2);
    let small = h.ctx.global_style().text_styles[&egui::TextStyle::Small].size;
    for page in ["Overview", "Jobs", "Maintenance", "About"] {
        open_subpage(&mut h, "Info pages", page);
        let tab = h.get_by_role_and_label(Role::TabList, "Info pages").get_by_role_and_label(Role::Tab, page).rect();
        let text = h.ctx.fonts_mut(|f| f.layout_no_wrap(page.to_string(), egui::FontId::new(small, theme::ty::semibold()), Color32::WHITE).size().x);
        let need = text + 12.0 + 4.0 + 2.0 * theme::space::XS;
        assert!(tab.width() >= need, "`{page}` selected: segment {:.1} wide, its text, check and padding need {need:.1}", tab.width());
    }
}
