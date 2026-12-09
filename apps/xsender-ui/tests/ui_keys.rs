//! Window tests: default shortcuts, turning shortcuts off, the shortcut table.

mod common;
use common::*;
use egui::{Key, Modifiers};
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use xsender_ui::app::Tab;
use xsender_ui::viewport::View;

fn idle() -> egui_kittest::Harness<'static, xsender_ui::app::App> {
    let mut m = machine("Idle");
    m.status.a = Some(0.0);
    harness(Tab::Control, status(&m))
}

#[test]
fn default_bindings_follow_gsender() {
    let mut h = idle();
    let shift = Modifiers::SHIFT;
    for (k, axes) in [(Key::Q, json!({ "axes": "X" })), (Key::W, json!({ "axes": "Y" })), (Key::E, json!({ "axes": "Z" })), (Key::Y, json!({ "axes": "A" }))] {
        chord(&mut h, shift, k);
        assert_eq!(last(&h, "zero"), axes);
    }
    // Zero all asks first, from the keyboard too.
    chord(&mut h, shift, Key::R);
    assert_eq!(calls(&h, "zero").len(), 4);
    h.get_by_label("Yes, set zero").click();
    h.run_steps(2);
    assert_eq!(last(&h, "zero"), json!({}));
    for (k, axes) in [(Key::A, "X"), (Key::S, "Y"), (Key::D, "Z"), (Key::F, "XY")] {
        chord(&mut h, shift, k);
        assert_eq!(last(&h, "goto_zero"), json!({ "axes": axes }));
    }
    chord(&mut h, shift, Key::T);
    assert_eq!(last(&h, "console_send"), json!({ "line": "G90 G0 A0" }));
    for (k, v) in [(Key::N, View::Top), (Key::P, View::Front), (Key::O, View::Right), (Key::B, View::Iso)] {
        chord(&mut h, shift, k);
        assert_eq!(h.state().viewport().current, v);
    }
    chord(&mut h, shift, Key::M);
    assert!(h.state().viewport().lightweight);
    chord(&mut h, shift, Key::K);
    last(&h, "file_unload");
    chord(&mut h, Modifiers::CTRL, Key::X);
    assert_eq!(last(&h, "soft_reset"), json!({}));
    chord(&mut h, Modifiers::NONE, Key::Backtick);
    last(&h, "status_full");
    chord(&mut h, Modifiers::CTRL | Modifiers::ALT, Key::H);
    assert_eq!(last(&h, "home"), json!({}));
    chord(&mut h, Modifiers::CTRL, Key::Num6);
    assert_eq!(last(&h, "jog")["a"], json!(10.0));
    chord(&mut h, shift, Key::Plus);
    assert_eq!(last(&h, "override"), json!({ "target": "feed", "action": "plus10" }));
}

#[test]
fn shortcuts_can_be_switched_off_one_by_one_or_all() {
    let mut h = idle();
    patch_config(&mut h, json!({ "shortcuts_disabled": ["zero_x"] }));
    chord(&mut h, Modifiers::SHIFT, Key::Q);
    assert!(calls(&h, "zero").is_empty());
    chord(&mut h, Modifiers::SHIFT, Key::W);
    assert_eq!(calls(&h, "zero").len(), 1);
    // Shift+6 turns all off; it still works while off so it can turn them on.
    chord(&mut h, Modifiers::SHIFT, Key::Num6);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "shortcuts_enabled": false } }));
    patch_config(&mut h, json!({ "shortcuts_enabled": false }));
    chord(&mut h, Modifiers::SHIFT, Key::W);
    assert_eq!(calls(&h, "zero").len(), 1);
    chord(&mut h, Modifiers::SHIFT, Key::Num6);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "shortcuts_enabled": true } }));
}

#[test]
fn shortcut_table_filters_records_clears_and_toggles() {
    let mut h = idle();
    h.get_by_label("Settings").click();
    h.run_steps(2);
    settings_page(&mut h, "Keyboard");
    // Category filter.
    h.get_by_label("View").click();
    h.run_steps(2);
    h.get_by_label("Top view");
    assert!(h.query_by_label("Zero X").is_none());
    // The machine card still sizes to its content (fixed widths come with the
    // layout package), so press "All" through AccessKit, not by position.
    h.get_by_label("All").click_accesskit();
    h.run_steps(2);
    // Record a new key for "Zero X".
    h.get_by_label("Shift+Q").click();
    h.run_steps(2);
    h.get_by_label("Press keys…");
    chord(&mut h, Modifiers::CTRL, Key::Num9);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "shortcuts": { "zero_x": "Ctrl+9" } } }));
    assert!(calls(&h, "zero").is_empty(), "recording does not run the action");
    // Clear and switch off.
    h.get_by_label("Remove the key for Zero X").click();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "shortcuts": { "zero_x": "" } } }));
    h.get_by_label("Zero X on or off").click();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "shortcuts_disabled": ["zero_x"] } }));
    h.get_by_label("Disable all").click();
    h.run_steps(2);
    assert!(last(&h, "config_set")["patch"]["shortcuts_disabled"].as_array().unwrap().len() >= 58);
    h.get_by_label("Enable all").click();
    h.run_steps(2);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "shortcuts_disabled": [] } }));
    // Keyboard map overlay lights bound keys.
    h.get_by_label("Keyboard map").click();
    h.run_steps(2);
    h.get_by_label("PgUp");
    h.get_by_label("Esc");
}

#[test]
fn a_key_that_is_taken_is_refused_when_recording() {
    let mut h = idle();
    h.get_by_label("Settings").click();
    h.run_steps(2);
    settings_page(&mut h, "Keyboard");
    h.get_by_label("All").click_accesskit();
    h.run_steps(2);
    // Shift+W is Zero Y by default: giving it to Zero X too is refused (UX-20).
    h.get_by_label("Shift+Q").click();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::SHIFT, Key::W);
    h.run_steps(2);
    assert!(calls(&h, "config_set").is_empty(), "a taken key is not saved twice");
    h.get_by_label_contains("Shift+W is already the key for Zero Y");
    assert!(calls(&h, "zero").is_empty(), "recording does not run the action");
}

#[test]
fn the_shortcuts_toggle_key_works_even_when_switched_off() {
    // The key that turns shortcuts back on must not be turned off itself
    // (L9): it ignores the off list.
    let mut h = idle();
    patch_config(&mut h, json!({ "shortcuts": { "shortcuts_toggle": "Ctrl+Shift+K" }, "shortcuts_disabled": ["shortcuts_toggle"] }));
    clear(&h);
    chord(&mut h, Modifiers::CTRL | Modifiers::SHIFT, Key::K);
    assert_eq!(last(&h, "config_set"), json!({ "patch": { "shortcuts_enabled": false } }));
}

#[test]
fn window_actions_are_bindable() {
    let mut h = idle();
    patch_config(&mut h, json!({ "shortcuts": { "tab_info": "Ctrl+I", "tab_probe": "Ctrl+P", "toggle_console": "Ctrl+J" } }));
    chord(&mut h, Modifiers::CTRL, Key::I);
    assert_eq!(h.state().tab(), Tab::Info);
    chord(&mut h, Modifiers::CTRL, Key::P);
    assert_eq!(h.state().tab(), Tab::Probe);
    let open = h.state().console_open();
    chord(&mut h, Modifiers::CTRL, Key::J);
    assert_eq!(h.state().console_open(), !open);
}

#[test]
fn safety_keys_on_f_keys_work_while_typing_and_keys_are_taken() {
    let mut h = idle();
    patch_config(&mut h, json!({ "shortcuts": { "feed_hold": "F5", "view_top": "F6" } }));
    let field = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Console command");
    field.focus();
    field.type_text("$");
    h.run_steps(2);
    chord(&mut h, Modifiers::NONE, Key::F5);
    assert_eq!(calls(&h, "feed_hold"), vec![json!({})], "an F-key hold works while typing");
    // The window opens in the 3D view; an everyday F-key waits while typing.
    assert_eq!(h.state().viewport().current, View::Iso);
    chord(&mut h, Modifiers::NONE, Key::F6);
    assert_eq!(h.state().viewport().current, View::Iso, "everyday keys wait while typing");
    // … and runs out of the text box (positive control).
    h.key_press(Key::Escape);
    h.run_steps(3);
    chord(&mut h, Modifiers::NONE, Key::F6);
    assert_eq!(h.state().viewport().current, View::Top);
}

#[test]
fn a_fired_shortcut_is_taken_from_the_focused_control() {
    let mut h = idle();
    let feed = |h: &egui_kittest::Harness<'static, xsender_ui::app::App>| h.get_by_label("Feed override").accesskit_node().numeric_value();
    reveal(&mut h, "Feed override");
    h.get_by_label("Feed override").focus();
    h.run_steps(2);
    assert_eq!(feed(&h), Some(100.0));
    // Positive control: the focused slider does take a bare arrow key.
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    assert_eq!(calls(&h, "override"), vec![json!({ "target": "feed", "value": 101 })], "the slider moves with a bare arrow");
    clear(&h);
    // Shift+Right is jog X+: the jog runs, and the slider never sees the key.
    chord(&mut h, Modifiers::SHIFT, Key::ArrowRight);
    h.run_steps(20);
    assert_eq!(calls(&h, "jog").len(), 1, "the jog key ran");
    assert_eq!(last(&h, "jog")["x"], json!(5.0));
    assert!(calls(&h, "override").is_empty(), "the slider did not see the jog key");
    assert_eq!(feed(&h), Some(100.0));
}

