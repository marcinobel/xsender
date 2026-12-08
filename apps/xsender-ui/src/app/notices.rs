//! Notification list (All / Errors / Info / Success, clear all) and sound
//! cues.

use super::App;
use crate::theme::T;
use egui::RichText;

impl App {
    pub(super) fn notice_button(&mut self, ui: &mut egui::Ui) {
        let (n, errors) = {
            let s = self.be.shared.lock().unwrap();
            (s.notices.len(), s.notices.iter().any(|t| t.error))
        };
        let text = RichText::new(format!("Notices {n}")).size(12.0).color(if errors { T.err } else { T.dim });
        let r = ui.add(egui::Button::new(text).frame(false));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Notifications ({n})")));
        if r.clicked() {
            self.notices_open = !self.notices_open;
        }
    }

    pub(super) fn notice_window(&mut self, ctx: &egui::Context) {
        if !self.notices_open {
            return;
        }
        let mut open = true;
        egui::Window::new("Notifications").open(&mut open).default_width(420.0).anchor(egui::Align2::RIGHT_TOP, [-720.0, 56.0]).show(ctx, |ui| {
            ui.horizontal(|ui| {
                for t in ["All", "Errors", "Info", "Success"] {
                    if ui.selectable_label(self.notices_tab == t, t).clicked() {
                        self.notices_tab = t;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Clear all").clicked() {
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
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for t in list {
                    let c = match t.kind { "error" => T.err, "success" => T.ok, _ => T.accent };
                    ui.horizontal(|ui| {
                        let ago = t.at.elapsed().as_secs();
                        ui.label(RichText::new(if ago < 60 { format!("{ago} s ago") } else { format!("{} min ago", ago / 60) }).small().color(T.dim));
                        ui.label(RichText::new(&t.text).small().color(c));
                    });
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
