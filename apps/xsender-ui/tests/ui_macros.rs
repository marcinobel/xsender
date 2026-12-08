//! Window tests: macros tab (run, add, edit with rename, delete confirm, move,
//! shortcut, variables helper, quick bar) and the console (send, history,
//! copy, clear, saved commands, pop-out).

mod common;
use common::*;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use serde_json::{json, Value};
use xsender_ui::app::Tab;

fn macros() -> Value {
    json!([
        { "name": "Park", "description": "Lift and go to the back", "gcode": "G53 G0 Z-1\nG53 G0 Y-5" },
        { "name": "Probe Z", "description": "", "gcode": "G38.2 Z-20 F100" }
    ])
}

fn tab() -> egui_kittest::Harness<'static, xsender_ui::app::App> {
    let mut h = harness(Tab::Macros, status(&machine("Idle")));
    {
        let mut s = h.state().be.shared.lock().unwrap();
        s.slots.insert("macros".into(), macros());
        s.slots.insert("canned:macro_list".into(), macros());
        s.slots.insert("mdi".into(), json!([{ "name": "$G", "command": "$G" }]));
        s.slots.insert("canned:mdi_list".into(), json!([{ "name": "$G", "command": "$G" }]));
    }
    h.run_steps(3);
    h
}

#[test]
fn run_move_and_delete_with_a_confirm() {
    let mut h = tab();
    h.get_by_label("Lift and go to the back");
    h.get_by_label("Run Park").click();
    h.run_steps(2);
    assert_eq!(last(&h, "macro_run"), json!({ "name": "Park" }));
    h.get_by_label("Move Park up").click();
    h.run_steps(2);
    assert!(calls(&h, "macro_move").is_empty(), "the first macro cannot move up");
    h.get_by_label("Move Probe Z up").click();
    h.run_steps(2);
    assert_eq!(last(&h, "macro_move"), json!({ "name": "Probe Z", "index": 0 }));
    h.get_by_label("Delete Park").click();
    h.run_steps(2);
    h.get_by_label("Delete Park?");
    h.get_by_label("Keep").click();
    h.run_steps(2);
    assert!(calls(&h, "macro_delete").is_empty());
    h.get_by_label("Delete Park").click();
    h.run_steps(2);
    h.get_by_label("Yes, delete").click();
    h.run_steps(2);
    assert_eq!(last(&h, "macro_delete"), json!({ "name": "Park" }));
}

#[test]
fn macros_are_running_only_when_idle() {
    let mut h = tab();
    set_status(&mut h, status(&machine("Run")));
    h.get_by_label("Run Park").click();
    h.run_steps(2);
    assert!(calls(&h, "macro_run").is_empty());
}

#[test]
fn add_and_edit_with_rename_and_variables() {
    let mut h = tab();
    let n = h.get_by_role_and_label(Role::TextInput, "Name");
    n.focus();
    n.type_text("Corner");
    h.run_steps(1);
    h.get_by_role_and_label(Role::TextInput, "Description").focus();
    h.get_by_role_and_label(Role::TextInput, "Description").type_text("Go to the corner");
    h.run_steps(1);
    h.get_by_label("Insert…").click();
    h.run_steps(2);
    h.get_by_label("Program X max").click();
    h.run_steps(2);
    h.get_by_label("Insert…").click();
    h.run_steps(2);
    h.get_by_label("Wait until the machine stops").click();
    h.run_steps(2);
    h.get_by_label("Save macro").click();
    h.run_steps(2);
    assert_eq!(last(&h, "macro_save"), json!({ "name": "Corner", "gcode": "[xmax]\n%wait", "description": "Go to the corner" }));

    h.get_by_label("Edit Park").click();
    h.run_steps(2);
    h.get_by_label("EDIT MACRO");
    let n = h.get_by_role_and_label(Role::TextInput, "Name");
    n.focus();
    n.type_text(" spot");
    h.run_steps(1);
    h.get_by_label("Save macro").click();
    h.run_steps(2);
    let s = last(&h, "macro_save");
    assert_eq!(s["name"], json!("Park spot"));
    assert_eq!(s["old_name"], json!("Park"));
    assert_eq!(s["gcode"], json!("G53 G0 Z-1\nG53 G0 Y-5"));
}

#[test]
fn macro_shortcut_runs_the_macro() {
    let mut h = tab();
    h.get_by_label("Shortcut for Park").click();
    h.run_steps(2);
    chord(&mut h, egui::Modifiers::CTRL, egui::Key::Num1);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "shortcuts": { "macro:Park": "Ctrl+1" } } }));
    patch_config(&mut h, json!({ "shortcuts": { "macro:Park": "Ctrl+1" } }));
    clear(&h);
    chord(&mut h, egui::Modifiers::CTRL, egui::Key::Num1);
    assert_eq!(last(&h, "macro_run"), json!({ "name": "Park" }));
    h.get_by_label("Shortcut for Park: Ctrl+1");
}

#[test]
fn quick_macro_bar() {
    let mut h = tab();
    assert!(h.query_by_label("Quick macro Park").is_none());
    h.get_by_label("Show a quick macro bar above the console").click();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "macro_bar": true } }));
    patch_config(&mut h, json!({ "macro_bar": true }));
    h.get_by_label("Quick macro Park").click();
    h.run_steps(2);
    assert_eq!(last(&h, "macro_run"), json!({ "name": "Park" }));
}

#[test]
fn console_send_history_saved_commands_copy_clear_and_pop_out() {
    let mut h = tab();
    h.state().be.shared.lock().unwrap().console.push_back(("in".into(), "ok".into()));
    for cmd in ["$G", "G0 X1"] {
        let c = h.get_by_label("Console command");
        c.focus();
        c.type_text(cmd);
        h.run_steps(1);
        h.key_press(egui::Key::Enter);
        h.run_steps(2);
    }
    assert_eq!(calls(&h, "console_send"), vec![json!({ "line": "$G" }), json!({ "line": "G0 X1" })]);
    // Up arrow brings back the last commands.
    h.get_by_label("Console command").focus();
    h.run_steps(1);
    h.key_press(egui::Key::ArrowUp);
    h.run_steps(2);
    h.key_press(egui::Key::ArrowUp);
    h.run_steps(2);
    assert_eq!(h.get_by_label("Console command").value().unwrap_or_default(), "$G");
    h.key_press(egui::Key::ArrowDown);
    h.run_steps(2);
    assert_eq!(h.get_by_label("Console command").value().unwrap_or_default(), "G0 X1");
    // Save the command in the list, send a saved one, forget one.
    h.get_by_label("Save command").click();
    h.run_steps(2);
    assert_eq!(last(&h, "mdi_save"), json!({ "name": "G0 X1", "command": "G0 X1" }));
    h.get_by_label("Send saved $G").click();
    h.run_steps(2);
    assert_eq!(last(&h, "console_send"), json!({ "line": "$G" }));
    h.get_by_label("Forget saved $G").click();
    h.run_steps(2);
    assert_eq!(last(&h, "mdi_delete"), json!({ "name": "$G" }));
    // Copy puts the lines on the clipboard.
    h.get_by_label("Copy").click();
    h.run_steps(1);
    let copied = h.output().platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(t) if t.contains("< ok")));
    assert!(copied, "{:?}", h.output().platform_output.commands);
    h.get_by_label("Clear").click();
    h.run_steps(2);
    assert_eq!(calls(&h, "console_clear").len(), 1);
    assert!(h.state().be.shared.lock().unwrap().console.is_empty());
    h.get_by_label("Pop out").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::TextInput, "Console command");
    assert!(h.query_by_label("Pop out").is_none(), "the console is in its own window");
}
