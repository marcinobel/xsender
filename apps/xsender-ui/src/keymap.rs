//! Keyboard shortcuts: the list of bindable actions and the key-chord text
//! format stored in xsender's settings ("Shift+Right", "Ctrl+X", "Backtick").

use egui::{Key, Modifiers};

pub struct Action {
    pub id: &'static str,
    pub label: &'static str,
    pub category: &'static str,
}

macro_rules! actions {
    ($($cat:literal => [$(($id:literal, $label:literal)),* $(,)?]),* $(,)?) => {
        pub const ACTIONS: &[Action] = &[$($(Action { id: $id, label: $label, category: $cat },)*)*];
    };
}

actions! {
    "Jogging" => [
        ("jog_x_plus", "Jog X+"), ("jog_x_minus", "Jog X−"), ("jog_y_plus", "Jog Y+"), ("jog_y_minus", "Jog Y−"),
        ("jog_z_plus", "Jog Z+"), ("jog_z_minus", "Jog Z−"), ("jog_a_plus", "Jog A+"), ("jog_a_minus", "Jog A−"),
        ("jog_xp_yp", "Jog X+ Y+"), ("jog_xp_ym", "Jog X+ Y−"), ("jog_xm_yp", "Jog X− Y+"), ("jog_xm_ym", "Jog X− Y−"),
        ("jog_stop", "Stop jogging"),
        ("jog_preset_rapid", "Jog speed: rapid"), ("jog_preset_normal", "Jog speed: normal"),
        ("jog_preset_precise", "Jog speed: precise"), ("jog_preset_next", "Next jog speed"),
    ],
    "Zeroing" => [
        ("zero_x", "Zero X"), ("zero_y", "Zero Y"), ("zero_z", "Zero Z"), ("zero_a", "Zero A"), ("zero_all", "Zero all"),
        ("goto_zero_x", "Go to X zero"), ("goto_zero_y", "Go to Y zero"), ("goto_zero_z", "Go to Z zero"),
        ("goto_zero_a", "Go to A zero"), ("goto_zero_xy", "Go to XY zero"),
    ],
    "Machine" => [
        ("home", "Home"), ("unlock", "Unlock"), ("soft_reset", "Soft reset"), ("status_report", "Full status report"),
        ("feed_hold", "Feed hold"), ("cycle_start", "Cycle start"),
        ("spindle_cw", "Spindle on CW"), ("spindle_ccw", "Spindle on CCW"), ("spindle_off", "Spindle off"),
        ("coolant_mist", "Mist on"), ("coolant_flood", "Flood on"), ("coolant_off", "Coolant off"),
        ("probe_start", "Probe: open and get ready"), ("probe_confirm", "Probe: start (after the checklist)"),
    ],
    "Job" => [
        ("job_run", "Run job"), ("job_pause", "Pause or resume job"), ("job_stop", "Stop job"),
        ("hold_toggle", "Hold or go on (any motion)"), ("clear_error", "Clear the error or alarm"),
        ("file_open", "Open file"), ("file_unload", "Close file"),
        ("tool_change_ack", "Tool changed (tell grblHAL)"),
        ("rotary_toggle", "Rotary mode on/off"),
    ],
    "Overrides" => [
        ("feed_plus_10", "Feed +10%"), ("feed_minus_10", "Feed −10%"), ("feed_plus_1", "Feed +1%"), ("feed_minus_1", "Feed −1%"), ("feed_reset", "Feed 100%"),
        ("spindle_plus_10", "Spindle +10%"), ("spindle_minus_10", "Spindle −10%"), ("spindle_plus_1", "Spindle +1%"), ("spindle_minus_1", "Spindle −1%"), ("spindle_reset", "Spindle 100%"),
        ("rapid_100", "Rapids 100%"), ("rapid_50", "Rapids 50%"), ("rapid_25", "Rapids 25%"),
    ],
    "View" => [
        ("view_3d", "3D view"), ("view_top", "Top view"), ("view_front", "Front view"), ("view_left", "Left view"), ("view_right", "Right view"),
        ("view_cycle", "Next view"), ("view_zoom_in", "Zoom in"), ("view_zoom_out", "Zoom out"),
        ("view_fit", "Fit program"), ("view_lightweight", "Lightweight view"),
    ],
    "Window" => [
        ("tab_control", "Show Control"), ("tab_probe", "Show Probe"), ("tab_macros", "Show Macros"),
        ("tab_tools", "Show Tools"), ("tab_settings", "Show Settings"), ("tab_info", "Show machine info"),
        ("toggle_console", "Show or hide console"), ("shortcuts_toggle", "Shortcuts on or off"),
    ],
}

pub fn categories() -> Vec<&'static str> {
    let mut v: Vec<&str> = Vec::new();
    for a in ACTIONS {
        if !v.contains(&a.category) {
            v.push(a.category);
        }
    }
    v
}

/// Jog direction for a jog action: (x, y, z, a) signs.
pub fn jog_dirs(id: &str) -> Option<[f64; 4]> {
    Some(match id {
        "jog_x_plus" => [1.0, 0.0, 0.0, 0.0],
        "jog_x_minus" => [-1.0, 0.0, 0.0, 0.0],
        "jog_y_plus" => [0.0, 1.0, 0.0, 0.0],
        "jog_y_minus" => [0.0, -1.0, 0.0, 0.0],
        "jog_z_plus" => [0.0, 0.0, 1.0, 0.0],
        "jog_z_minus" => [0.0, 0.0, -1.0, 0.0],
        "jog_a_plus" => [0.0, 0.0, 0.0, 1.0],
        "jog_a_minus" => [0.0, 0.0, 0.0, -1.0],
        "jog_xp_yp" => [1.0, 1.0, 0.0, 0.0],
        "jog_xp_ym" => [1.0, -1.0, 0.0, 0.0],
        "jog_xm_yp" => [-1.0, 1.0, 0.0, 0.0],
        "jog_xm_ym" => [-1.0, -1.0, 0.0, 0.0],
        _ => return None,
    })
}

fn key_from(name: &str) -> Option<Key> {
    Some(match name {
        "Right" => Key::ArrowRight,
        "Left" => Key::ArrowLeft,
        "Up" => Key::ArrowUp,
        "Down" => Key::ArrowDown,
        "Backtick" | "`" => Key::Backtick,
        "Plus" | "+" => Key::Plus,
        "Minus" | "-" => Key::Minus,
        "Equals" | "=" => Key::Equals,
        n => Key::from_name(n)?,
    })
}

fn key_name(k: Key) -> String {
    match k {
        Key::ArrowRight => "Right".into(),
        Key::ArrowLeft => "Left".into(),
        Key::ArrowUp => "Up".into(),
        Key::ArrowDown => "Down".into(),
        Key::Backtick => "Backtick".into(),
        Key::Plus => "Plus".into(),
        Key::Minus => "Minus".into(),
        Key::Equals => "Equals".into(),
        k => k.name().to_string(),
    }
}

/// "Ctrl+Shift+X" → modifiers and key. Empty text = not bound.
pub fn parse_chord(s: &str) -> Option<(Modifiers, Key)> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let mut m = Modifiers::NONE;
    let parts: Vec<&str> = s.split('+').collect();
    // "Shift+Plus" splits into ["Shift", "Plus"]; a bare "+" key is written "Plus".
    let (key, mods) = parts.split_last()?;
    for p in mods {
        match p.to_ascii_lowercase().as_str() {
            "shift" => m.shift = true,
            "ctrl" | "control" => m.ctrl = true,
            "alt" | "option" => m.alt = true,
            "cmd" | "command" | "meta" => m.mac_cmd = true,
            _ => return None,
        }
    }
    Some((m, key_from(key)?))
}

pub fn format_chord(m: Modifiers, k: Key) -> String {
    let mut s = String::new();
    if m.ctrl {
        s.push_str("Ctrl+");
    }
    if m.alt {
        s.push_str("Alt+");
    }
    if m.mac_cmd {
        s.push_str("Cmd+");
    }
    if m.shift {
        s.push_str("Shift+");
    }
    s.push_str(&key_name(k));
    s
}

/// The chord matches exactly (no missing or extra modifiers).
pub fn matches(want: Modifiers, have: Modifiers) -> bool {
    want.shift == have.shift && want.ctrl == have.ctrl && want.alt == have.alt && (want.mac_cmd == have.mac_cmd || want.mac_cmd == have.command)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords_round_trip() {
        for c in ["Shift+Right", "Ctrl+X", "Backtick", "Shift+PageUp", "Ctrl+4", "Ctrl+Alt+H", "Shift+Plus", "Space", "Shift+Enter"] {
            let (m, k) = parse_chord(c).unwrap_or_else(|| panic!("parse {c}"));
            assert_eq!(format_chord(m, k), c);
        }
        assert!(parse_chord("").is_none());
        assert!(parse_chord("Hyper+Q").is_none());
    }

    #[test]
    fn every_default_binding_parses_and_has_an_action() {
        for (id, chord) in xsender_core::config::default_shortcuts() {
            assert!(ACTIONS.iter().any(|a| a.id == id), "no action for {id}");
            if !chord.is_empty() {
                assert!(parse_chord(&chord).is_some(), "{id}: {chord}");
            }
        }
        assert!(ACTIONS.len() >= 58);
    }
}
