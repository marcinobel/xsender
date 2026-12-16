//! Notification list (All / Errors / Info / Success, clear all) and sound
//! cues.

use crate::ui_kit::{self, icons::Icon};
use super::{display, App};
use crate::backend::Toast;
use crate::theme::{space, T};
use egui::{Align2, RichText};
use xsender_core::state::{ConnState, MachineState};

/// What an error means and what to do, under the error in the banner and in
/// the list (C5).
pub(super) const ERROR_NEXT: &str = "That action did not finish. Check the machine and the cause, then try again.";

/// The alarm code of an alarm notice ("Alarm 1: Hard limit", the words
/// `backend::apply_event` gives it).
fn alarm_code(text: &str) -> Option<u32> {
    text.strip_prefix("Alarm ")?.split_once(':')?.0.parse().ok()
}

/// The line under a notice: for an error what to do next; for an alarm
/// what it did and what to do while it is on, or "cleared" once it is not.
#[derive(Debug, PartialEq)]
enum NextStep {
    Do(String),
    Cleared,
}

/// `alarm_on` is the code of the alarm the machine is in now; `newest_alarm`
/// the id of the newest alarm notice: only that one can still be on.
fn next_step(t: &Toast, alarm_on: Option<u32>, newest_alarm: Option<u64>) -> Option<NextStep> {
    if let Some(code) = alarm_code(&t.text) {
        let on = alarm_on == Some(code) && newest_alarm == Some(t.id);
        return Some(if on { NextStep::Do(format!("Motion stopped. {}", display::alarm_help(code))) } else { NextStep::Cleared });
    }
    t.error.then(|| NextStep::Do(ERROR_NEXT.to_string()))
}

/// The alarm the machine is in now, if any.
fn alarm_on(m: Option<&MachineState>) -> Option<u32> {
    m.filter(|m| m.connection.state == ConnState::Connected && m.status.state == "Alarm").and_then(|m| m.alarm.as_ref()).map(|a| a.code)
}

/// Width of the Notifications window.
const NOTICES_W: f32 = 420.0;
/// Height of the Notifications list before it scrolls.
const NOTICES_LIST_H: f32 = 320.0;
/// Unread badge on the bell, and how far its centre sits inside the bell's
/// corner (so it is never cut by the window edge).
const BADGE_R: f32 = 7.0;
const BADGE_INSET: f32 = BADGE_R - space::XXS;
/// With no bell drawn yet: the list's top, under the top bar.
const NOTICES_TOP: f32 = 64.0;

impl App {
    /// The bell in the top bar: opens the Notifications window. A badge
    /// counts notices that arrived since the window was last open – red when
    /// one of them is an error.
    pub(super) fn notice_button(&mut self, ui: &mut egui::Ui) {
        let (unread, unread_err) = {
            let s = self.be.shared.lock().unwrap();
            let new: Vec<_> = s.notices.iter().filter(|t| t.id > self.notices_seen).collect();
            (new.len(), new.iter().any(|t| t.error))
        };
        // The name says what matters to a screen reader: the unread count.
        let name = if unread > 0 { format!("Notifications, {unread} unread") } else { "Notifications, none unread".to_string() };
        let r = ui_kit::icon_btn(ui, Icon::Bell, &name, true);
        if unread > 0 {
            let c = r.rect.right_top() + egui::vec2(-BADGE_INSET, BADGE_INSET);
            let fill = if unread_err { T.danger_fill } else { T.accent_fill };
            let fg = if unread_err { T.on_danger } else { T.on_accent };
            ui.painter().circle_filled(c, BADGE_R, fill);
            let text = if unread > 9 { "9+".to_string() } else { unread.to_string() };
            ui.painter().text(c, egui::Align2::CENTER_CENTER, text, egui::TextStyle::Small.resolve(ui.style()), fg);
        }
        self.bell_rect = r.rect;
        if r.clicked() {
            self.notices_open = !self.notices_open;
        }
    }

    /// Marks every notice so far as read.
    fn mark_notices_seen(&mut self) {
        if let Some(last) = self.be.shared.lock().unwrap().notices.back() {
            self.notices_seen = self.notices_seen.max(last.id);
        }
    }

    pub(super) fn notice_window(&mut self, ctx: &egui::Context) {
        if !self.notices_open {
            return;
        }
        self.mark_notices_seen();
        let mut open = true;
        let alarm_on = alarm_on(self.frame_machine.as_ref());
        // Hangs under the bell and stays on screen.
        let bell = self.bell_rect;
        let at = if bell.is_positive() { bell.right_bottom() + egui::vec2(0.0, space::S) } else { ctx.content_rect().right_top() + egui::vec2(-space::M, NOTICES_TOP) };
        egui::Window::new("Notifications")
            .open(&mut open)
            .default_width(NOTICES_W)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(at)
            .constrain(true)
            .collapsible(false)
            .show(ctx, |ui| {
            ui.horizontal(|ui| {
                for t in ["All", "Errors", "Info", "Success"] {
                    if ui_kit::choice(ui, self.notices_tab == t, t).clicked() {
                        self.notices_tab = t;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui_kit::btn_sm(ui, "Clear all", true).clicked() {
                        let mut s = self.be.shared.lock().unwrap();
                        s.notices.clear();
                        s.toasts.clear();
                    }
                });
            });
            ui.separator();
            let want = match self.notices_tab {
                "Errors" => Some("error"),
                "Info" => Some("info"),
                "Success" => Some("success"),
                _ => None,
            };
            let (list, newest_alarm) = {
                let s = self.be.shared.lock().unwrap();
                let newest_alarm = s.notices.iter().rev().find(|t| alarm_code(&t.text).is_some()).map(|t| t.id);
                (s.notices.iter().rev().filter(|t| want.is_none_or(|w| t.kind == w)).cloned().collect::<Vec<_>>(), newest_alarm)
            };

            if list.is_empty() {
                ui.label(RichText::new("Nothing here.").small().color(T.dim));
            }
            egui::ScrollArea::vertical().max_height(NOTICES_LIST_H).show(ui, |ui| {
                for t in list {
                    let c = match t.kind { "error" => T.err, "success" => T.ok, _ => T.accent };
                    let next = next_step(&t, alarm_on, newest_alarm);
                    ui.horizontal(|ui| {
                        let ago = t.at.elapsed().as_secs();
                        ui.label(RichText::new(if ago < 60 { format!("{ago} s ago") } else { format!("{} min ago", ago / 60) }).small().color(T.dim));
                        // A cleared alarm is history: dim, and said so.
                        let c = if next == Some(NextStep::Cleared) { T.dim } else { c };
                        ui.label(RichText::new(&t.text).small().color(c));
                        if next == Some(NextStep::Cleared) {
                            ui_kit::badge(ui, "cleared", T.dim);
                        }
                    });
                    if let Some(NextStep::Do(line)) = &next {
                        ui.label(RichText::new(line).small().color(T.text));
                    }
                    // The raw error stays available, out of the way.
                    if let Some(d) = &t.detail {
                        egui::CollapsingHeader::new(RichText::new("Details").small()).id_salt(("notice_detail", t.id)).show(ui, |ui| {
                            ui.label(RichText::new(d).text_style(crate::theme::ty::mono_small()).color(T.dim));
                        });
                    }
                }
            });
        });
        if !open {
            self.notices_open = false;
        }
    }

    /// Plays waiting cues the person has switched on.
    pub(super) fn play_cues(&mut self) {
        let cues: Vec<&'static str> = std::mem::take(&mut self.be.shared.lock().unwrap().cues);
        if cues.is_empty() {
            return;
        }
        let cfg = self.cfg();
        if !cfg["sounds_on"].as_bool().unwrap_or(true) {
            return;
        }
        let off: Vec<String> = serde_json::from_value(cfg["sounds_off"].clone()).unwrap_or_default();
        for c in cues {
            if off.iter().any(|o| o == c) {
                continue;
            }
            self.sound(c);
        }
    }

    pub(super) fn sound(&mut self, cue: &'static str) {
        if self.be.is_offline() {
            self.be.shared.lock().unwrap().played.push(cue);
        } else {
            crate::sound::play(cue);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn notice(id: u64, text: &str, error: bool) -> Toast {
        Toast { id, text: text.into(), error, kind: if error { "error" } else { "info" }, at: Instant::now(), detail: None }
    }

    #[test]
    fn only_the_newest_notice_of_the_alarm_that_is_on_is_live() {
        let (old, new) = (notice(1, "Alarm 1: Hard limit", true), notice(5, "Alarm 1: Hard limit", true));
        assert_eq!(next_step(&old, Some(1), Some(5)), Some(NextStep::Cleared), "an earlier alarm 1 is over");
        assert!(matches!(next_step(&new, Some(1), Some(5)), Some(NextStep::Do(t)) if t.starts_with("Motion stopped. ")));
        assert_eq!(next_step(&new, Some(2), Some(5)), Some(NextStep::Cleared), "another alarm is on");
        assert_eq!(next_step(&new, None, Some(5)), Some(NextStep::Cleared));
        assert_eq!(next_step(&notice(6, "Probe failed", true), None, Some(5)), Some(NextStep::Do(ERROR_NEXT.into())));
        assert_eq!(next_step(&notice(7, "Program loaded", false), None, Some(5)), None);
    }

    #[test]
    fn alarm_code_reads_only_alarm_notices() {
        assert_eq!(alarm_code("Alarm 12: Fault"), Some(12));
        for t in ["Alarm: no code", "Alarmed 1: x", "Error 20: Unsupported command", "Alarm 1 Hard limit"] {
            assert_eq!(alarm_code(t), None, "{t}");
        }
    }
}
