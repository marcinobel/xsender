//! Display: light or dark look, size and density, 3D background, motion,
//! ask before close, keep the screen awake, screen-reader announcements and
//! the tips panel.

use super::App;
use crate::theme::{section, Density, Tone, T};
use crate::ui_kit::{self, Choice, Confirm};
use egui::RichText;
use serde_json::{json, Value};
use xsender_core::state::{ConnState, JobState, MachineState};

/// Program card width when the panels stack: the 3D view keeps the rest.
pub fn narrow_program_width(full: egui::Rect) -> f32 {
    (full.width() * 0.5).clamp(300.0, 420.0)
}

/// How the two side panels sit.
pub fn narrow(cfg: &Value, full: egui::Rect) -> bool {
    match cfg["ui_layout"].as_str().unwrap_or("auto") {
        "narrow" => true,
        "wide" => false,
        _ => full.width() < 900.0 || full.height() > full.width() * 1.1,
    }
}

/// UI size choices (fraction of 100 %).
pub const SCALES: [f64; 7] = [0.85, 1.0, 1.15, 1.3, 1.5, 1.75, 2.0];
/// Range a saved UI size is kept in.
const SCALE_RANGE: (f64, f64) = (0.75, 2.0);

/// 3D view background: follow the window look, or always dark or light.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ViewBackground {
    Follow,
    Dark,
    Light,
}

impl ViewBackground {
    pub const ALL: [(ViewBackground, &'static str); 3] = [(ViewBackground::Follow, "Follow window"), (ViewBackground::Dark, "Dark"), (ViewBackground::Light, "Light")];

    /// Value of the `vis_background` config key.
    pub fn key(self) -> &'static str {
        match self {
            ViewBackground::Follow => "follow",
            ViewBackground::Dark => "dark",
            ViewBackground::Light => "light",
        }
    }

    /// Reads `vis_background`. The daemon fills in "follow" when it was never
    /// picked, so the older `vis_light_theme` switch from a settings file
    /// written before it still picks Light there; picking a background
    /// clears that switch (see `view_background_picker`).
    pub fn from_cfg(c: &Value) -> ViewBackground {
        match c["vis_background"].as_str() {
            Some("dark") => ViewBackground::Dark,
            Some("light") => ViewBackground::Light,
            _ if c["vis_light_theme"].as_bool() == Some(true) => ViewBackground::Light,
            _ => ViewBackground::Follow,
        }
    }

    /// True when the view draws its light colours.
    pub fn light(self, window_light: bool) -> bool {
        match self {
            ViewBackground::Follow => window_light,
            ViewBackground::Dark => false,
            ViewBackground::Light => true,
        }
    }
}

/// UI size in percent from the config, kept in range.
fn scale_pct(c: &Value) -> u32 {
    (c["ui_scale"].as_f64().unwrap_or(1.0).clamp(SCALE_RANGE.0, SCALE_RANGE.1) * 100.0).round() as u32
}

#[derive(Default)]
pub struct Display {
    /// (light, density, reduce motion) last applied.
    applied: Option<(bool, Density, bool)>,
    /// UI size (percent) last read from the config.
    cfg_scale: Option<u32>,
    /// Zoom (percent) the window was last set to, by the config or the keyboard.
    zoom_now: u32,
    /// The OS reduce-motion setting was copied into an unset config once.
    motion_seeded: bool,
    pub close_ask: bool,
    pub close_ok: bool,
    awake: Option<std::process::Child>,
    awake_on: bool,
}

fn job_active(m: &Option<MachineState>) -> bool {
    m.as_ref().is_some_and(|m| matches!(m.job.state, JobState::Running | JobState::Paused))
}

/// Text for the screen reader: machine state and job progress in steps.
pub fn announcement(m: &MachineState, step: u32) -> String {
    let st = match &m.alarm {
        Some(a) if m.status.state == "Alarm" => format!("Alarm {}: {}", a.code, a.title),
        _ => format!("Machine {}", m.status.state),
    };
    if step == 0 || !matches!(m.job.state, JobState::Running | JobState::Paused) {
        return st;
    }
    let pct = (m.job.current_line * 100 / m.job.total_lines.max(1)) as u32;
    format!("{st}. Job {}% done", pct / step * step)
}

/// Tip texts. Alarm, door and connection tips repeat what the alert banner,
/// the state pill or the connect card already say, so only the others are
/// offered as a banner hint.
const TIP_NOT_CONNECTED: &str = "Not connected. Choose Network or USB in the Connect a machine card, then Connect. No machine? Run `xsender sim` and connect to 127.0.0.1:23000.";
const TIP_HOME_FIRST: &str = "The machine must home first. Press Home and keep clear.";
const TIP_LIMIT: &str = "A limit was hit. Unlock, then jog away from the limit slowly before you do anything else.";
const TIP_ALARM: &str = "Read the alarm text at the top. Unlock clears it once the cause is fixed.";
const TIP_DOOR: &str = "The safety door is open. Close it, then press Resume.";
const TIP_HOLD: &str = "The machine is on hold. Resume goes on; Stop now stops.";
const TIP_NO_PROGRAM: &str = "No program loaded. Open a file in the program card, or drop one on the window.";
const TIP_VIEW_OFF: &str = "The 3D view is off for this file (lightweight mode). Switch it back on in View options › Lightweight mode.";
const TIP_NOT_HOMED: &str = "The machine is not homed. Positions and limits are only right after homing.";
const TIP_ALL_GOOD: &str = "All good. Shortcuts are listed in Settings → Keyboard.";
/// Tips that another part of the window already covers.
const COVERED_TIPS: [&str; 7] = [TIP_NOT_CONNECTED, TIP_HOME_FIRST, TIP_LIMIT, TIP_ALARM, TIP_DOOR, TIP_HOLD, TIP_ALL_GOOD];
/// Tips the empty program card covers while it shows.
const COVERED_BY_EMPTY_CARD_TIPS: [&str; 1] = [TIP_NO_PROGRAM];

/// Plain help for an alarm, for the alert banner.
pub fn alarm_help(code: u32) -> &'static str {
    match code {
        11 => TIP_HOME_FIRST,
        1 | 2 => TIP_LIMIT,
        _ => "Find and fix the cause, then unlock. Positions may be wrong after an alarm.",
    }
}

/// Tips that fit the machine's state right now.
pub fn tips(m: &MachineState, status: &Option<Value>, light_level_off: bool) -> Vec<&'static str> {
    let mut t = Vec::new();
    let connected = m.connection.state == ConnState::Connected;
    if !connected {
        t.push(TIP_NOT_CONNECTED);
    }
    match m.status.state.as_str() {
        "Alarm" if m.alarm.as_ref().is_some_and(|a| a.code == 11) => t.push(TIP_HOME_FIRST),
        "Alarm" if m.alarm.as_ref().is_some_and(|a| a.code == 1 || a.code == 2) => t.push(TIP_LIMIT),
        "Alarm" => t.push(TIP_ALARM),
        "Door" => t.push(TIP_DOOR),
        "Hold" | "Hold:0" | "Hold:1" => t.push(TIP_HOLD),
        _ => {}
    }
    let file = status.as_ref().map(|s| s["file"].clone()).unwrap_or(Value::Null);
    if file.is_null() || file["name"].is_null() {
        t.push(TIP_NO_PROGRAM);
    } else if light_level_off {
        t.push(TIP_VIEW_OFF);
    }
    if connected && m.status.state == "Idle" && !m.status.homed {
        t.push(TIP_NOT_HOMED);
    }
    if t.is_empty() {
        t.push(TIP_ALL_GOOD);
    }
    t
}

/// Whether the empty program card, while it shows, already says `tip`, so
/// the hint banner skips it (plan F3).
pub fn covered_by_empty_program_card(tip: &str) -> bool {
    COVERED_BY_EMPTY_CARD_TIPS.contains(&tip)
}

/// The first tip worth a dismissible hint banner, skipping tips another part
/// of the window covers and the ones in `dismissed`.
pub fn banner_tip(m: &MachineState, status: &Option<Value>, light_level_off: bool, dismissed: &[&'static str]) -> Option<&'static str> {
    tips(m, status, light_level_off).into_iter().find(|t| !COVERED_TIPS.contains(t) && !dismissed.contains(t))
}

impl App {
    /// Applies the display settings and the guards each frame.
    pub(super) fn display_tick(&mut self, ctx: &egui::Context, m: &Option<MachineState>) {
        let c = self.cfg();
        let light = c["ui_light"].as_bool().unwrap_or(false);
        let density = crate::theme::density_override().unwrap_or_else(|| Density::from_key(c["ui_density"].as_str().unwrap_or("")));
        let still = self.reduce_motion_setting(&c);
        if self.display.applied != Some((light, density, still)) {
            self.display.applied = Some((light, density, still));
            crate::theme::set_light(ctx, light);
            crate::theme::set_density(ctx, density);
            crate::theme::set_reduce_motion(ctx, still);
        }
        self.sync_zoom(ctx, &c);

        // Keep the screen awake while a job runs.
        let want = c["keep_awake"].as_bool().unwrap_or(true) && job_active(m);
        if want != self.display.awake_on {
            self.display.awake_on = want;
            if self.be.is_offline() {
                self.be.shared.lock().unwrap().slots.insert("awake".into(), json!(want));
            } else if want {
                self.display.awake = keep_awake_process();
            } else if let Some(mut p) = self.display.awake.take() {
                let _ = p.kill();
                let _ = p.wait();
            }
        }

        // Ask before the window closes.
        if ctx.input(|i| i.viewport().close_requested()) && !self.display.close_ok
            && (c["ask_on_exit"].as_bool().unwrap_or(true) || job_active(m))
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.display.close_ask = true;
        }
        if self.display.close_ask {
            // "Keep open" first and focused, like every other confirm: the
            // window's Stop buttons go when it closes (UX-M12).
            let body = if job_active(m) {
                "A job is running. The daemon keeps running it after the window closes, and this window's Stop buttons go with it. To stop the job without the window, run `xsender job_stop` in a terminal, or open xsender again."
            } else {
                "The daemon keeps the machine connection; open xsender again to come back."
            };
            let c = Confirm { id: "close_ask", title: "Close xsender?", body, safe: "Keep open", risky: "Yes, close", risky_tone: Tone::Neutral };
            match ui_kit::confirm_modal(ctx, &c) {
                Choice::Open => {}
                Choice::Safe => self.display.close_ask = false,
                Choice::Risky => {
                    self.display.close_ask = false;
                    self.display.close_ok = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }

        // Screen reader: a polite live region with state and progress.
        if let Some(m) = m.as_ref() {
            let text = announcement(m, c["announce_step"].as_u64().unwrap_or(10) as u32);
            egui::Area::new(egui::Id::unique("announce")).fixed_pos(egui::pos2(-100.0, -100.0)).show(ctx, |ui| {
                let r = ui.allocate_response(egui::Vec2::ZERO, egui::Sense::hover());
                let t = text.clone();
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, t.clone()));
                ctx.accesskit_node_builder(r.id, |n| n.set_live(egui::accesskit::Live::Polite));
            });
        }
    }

    /// The saved "Reduce motion" choice. While the user has never set it, the
    /// operating system's setting is used and saved once.
    fn reduce_motion_setting(&mut self, c: &Value) -> bool {
        if let Some(on) = c["reduce_motion"].as_bool() {
            return on;
        }
        if !c.is_object() {
            return false;
        }
        let os = crate::theme::os_reduce_motion();
        if let (Some(on), false) = (os, self.display.motion_seeded) {
            self.display.motion_seeded = true;
            self.cfg_set(json!({ "reduce_motion": on }));
        }
        os.unwrap_or(false)
    }

    /// Applies the saved UI size, and saves a size picked with the keyboard
    /// (Cmd/Ctrl +, −, 0), so it is kept next time.
    fn sync_zoom(&mut self, ctx: &egui::Context, c: &Value) {
        let want = scale_pct(c);
        if self.display.cfg_scale != Some(want) {
            self.display.cfg_scale = Some(want);
            self.display.zoom_now = want;
            ctx.set_zoom_factor(want as f32 / 100.0);
            return;
        }
        let now = (ctx.zoom_factor() * 100.0).round() as u32;
        if now != self.display.zoom_now && c.is_object() {
            self.display.zoom_now = now;
            let saved = (now as f64 / 100.0).clamp(SCALE_RANGE.0, SCALE_RANGE.1);
            self.cfg_set(json!({ "ui_scale": saved }));
        }
    }

    /// "3D background" choice; shared by the Display settings and the view
    /// options menu.
    pub(super) fn view_background_picker(&mut self, ui: &mut egui::Ui, c: &Value) {
        super::prefs::choice_row(ui, "3D background", |ui| {
            let bg = ViewBackground::from_cfg(c);
            for (v, t) in ViewBackground::ALL {
                let r = ui_kit::choice(ui, bg == v, t);
                // Screen readers hear "3D background: Dark", not a second bare "Dark"
                // next to the window look choice.
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), bg == v, format!("3D background: {t}")));
                if r.on_hover_text("Background of the 3D view. Default: Follow window").clicked() {
                    // The older switch would otherwise turn Follow back into Light.
                    self.cfg_set(json!({ "vis_background": v.key(), "vis_light_theme": false }));
                }
            }
        });
    }

    pub(super) fn display_settings(&mut self, ui: &mut egui::Ui, c: &Value) {
        self.settings_group(ui, "Display", |me, ui| {
            if me.row_shown(ui, "Look") {
                super::prefs::choice_row(ui, "Look", |ui| {
                    let light = c["ui_light"].as_bool().unwrap_or(false);
                    for (v, t) in [(false, "Dark"), (true, "Light")] {
                        if ui_kit::choice(ui, light == v, t).on_hover_text("Colours of the whole window. Default: Dark").clicked() {
                            me.cfg_set(json!({ "ui_light": v }));
                        }
                    }
                });
            }
            if me.row_shown(ui, "Size") {
                // A drop-down: seven sizes as chips do not fit one line of
                // the side panel.
                super::prefs::choice_row(ui, "Size", |ui| {
                    let scale = c["ui_scale"].as_f64().unwrap_or(1.0);
                    let shown = format!("{:.0}%", scale * 100.0);
                    let r = egui::ComboBox::from_id_salt("ui_scale").selected_text(&shown).show_ui(ui, |ui| {
                        for v in SCALES {
                            if ui_kit::menu_option(ui, (scale - v).abs() < 0.01, format!("{:.0}%", v * 100.0)).clicked() {
                                me.cfg_set(json!({ "ui_scale": v }));
                            }
                        }
                    });
                    r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("Size: {shown}")));
                    r.response.on_hover_text("Makes text and controls bigger or smaller. Cmd/Ctrl + and − also change it and are saved. Default: 100%");
                });
            }
            if me.row_shown(ui, "Density") {
                super::prefs::choice_row(ui, "Density", |ui| {
                    let forced = crate::theme::density_override();
                    let d = forced.unwrap_or_else(|| Density::from_key(c["ui_density"].as_str().unwrap_or("")));
                    for v in Density::ALL {
                        let tip = "Shop floor: bigger buttons, thicker edges and a stronger focus ring, for gloves and reading from a distance. Default: Comfortable";
                        let r = ui_kit::choice_btn(ui, d == v, v.label(), forced.is_none(), egui::vec2(0.0, crate::theme::layout::current().small_h));
                        let r = if forced.is_some() { r.on_disabled_hover_text(format!("Set by {} when xsender-ui started", crate::theme::DENSITY_ENV)) } else { r.on_hover_text(tip) };
                        if r.clicked() {
                            me.cfg_set(json!({ "ui_density": v.key() }));
                        }
                    }
                });
            }
            if me.row_shown(ui, "3D background") {
                me.view_background_picker(ui, c);
            }
            if me.row_shown(ui, "Layout") {
                super::prefs::choice_row(ui, "Layout", |ui| {
                    let l = c["ui_layout"].as_str().unwrap_or("auto").to_string();
                    // Short names, so the group fits the side panel; the hover
                    // text says what each one is for.
                    for (v, t, tip) in [
                        ("auto", "Auto", "Stacks the panels when the window is narrow. Default: Auto"),
                        ("wide", "Side by side", "The panels side by side, whatever the window width. Default: Auto"),
                        ("narrow", "Stacked", "The panels one above the other, for a tablet or a portrait screen. Default: Auto"),
                    ] {
                        if ui_kit::choice(ui, l == v, t).on_hover_text(tip).clicked() {
                            me.cfg_set(json!({ "ui_layout": v }));
                        }
                    }
                });
            }
            for (key, text, tip, def) in [
                ("ask_on_exit", "Ask before closing the window", "A running job always asks. Default: on", true),
                ("keep_awake", "Keep the screen awake while a job runs", "Stops the computer from sleeping during a job. Default: on", true),
                ("reduce_motion", "Reduce motion", "No animations. Default: off", false),
            ] {
                let mut on = c[key].as_bool().unwrap_or(def);
                if me.row_shown(ui, text) && ui.checkbox(&mut on, text).on_hover_text(tip).changed() {
                    me.cfg_set(json!({ key: on }));
                }
            }
            if me.row_shown(ui, "Screen reader: announce progress every") {
                super::prefs::choice_row(ui, "Screen reader: announce progress every", |ui| {
                    let step = c["announce_step"].as_u64().unwrap_or(10);
                    for (v, t) in [(0u64, "Off"), (5, "5%"), (10, "10%"), (25, "25%")] {
                        if ui_kit::choice(ui, step == v, t).on_hover_text("Default: 10%").clicked() {
                            me.cfg_set(json!({ "announce_step": v }));
                        }
                    }
                });
            }
        });
    }

    pub(super) fn tips_panel(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let (status, _) = self.snapshot();
        let off = self.view.mode() == crate::viewport::VisMode::Off;
        section(ui, "Tips");
        for t in tips(m, &status, off) {
            ui.label(RichText::new(format!("• {t}")).small().color(T.text));
        }
    }
}

/// Starts a helper that keeps the screen awake until it is stopped.
fn keep_awake_process() -> Option<std::process::Child> {
    #[cfg(target_os = "macos")]
    let c = std::process::Command::new("caffeinate").args(["-di", "-w", &std::process::id().to_string()]).spawn();
    #[cfg(target_os = "linux")]
    let c = std::process::Command::new("systemd-inhibit").args(["--what=idle:sleep", "--who=xsender", "--why=CNC job running", "sleep", "infinity"]).spawn();
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let c: std::io::Result<std::process::Child> = Err(std::io::Error::other("not supported"));
    c.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_no_program_tip_is_covered_by_the_empty_card() {
        assert!(covered_by_empty_program_card(TIP_NO_PROGRAM), "the empty card says it");
        for t in [TIP_NOT_CONNECTED, TIP_HOME_FIRST, TIP_LIMIT, TIP_ALARM, TIP_DOOR, TIP_HOLD, TIP_VIEW_OFF, TIP_NOT_HOMED, TIP_ALL_GOOD] {
            assert!(!covered_by_empty_program_card(t), "the empty card does not say: {t}");
        }
    }
}
