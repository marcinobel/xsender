//! Notification list (All / Errors / Info / Success, clear all) and sound
//! cues.

use crate::ui_kit::{self, icons::Icon};
use super::App;
use crate::theme::{space, T};
use egui::{Align2, RichText};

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
                    if ui.selectable_label(self.notices_tab == t, t).clicked() {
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
            let list: Vec<_> = self.be.shared.lock().unwrap().notices.iter().rev().filter(|t| want.is_none_or(|w| t.kind == w)).cloned().collect();
            if list.is_empty() {
                ui.label(RichText::new("Nothing here.").small().color(T.dim));
            }
            egui::ScrollArea::vertical().max_height(NOTICES_LIST_H).show(ui, |ui| {
                for t in list {
                    let c = match t.kind { "error" => T.err, "success" => T.ok, _ => T.accent };
                    ui.horizontal(|ui| {
                        let ago = t.at.elapsed().as_secs();
                        ui.label(RichText::new(if ago < 60 { format!("{ago} s ago") } else { format!("{} min ago", ago / 60) }).small().color(T.dim));
                        ui.label(RichText::new(&t.text).small().color(c));
                    });
                    // The raw error stays available, out of the way.
                    if let Some(d) = &t.detail {
                        egui::CollapsingHeader::new(RichText::new("Details").small()).id_salt(("notice_detail", t.id)).show(ui, |ui| {
                            ui.label(RichText::new(d).monospace().text_style(egui::TextStyle::Small).color(T.dim));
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
