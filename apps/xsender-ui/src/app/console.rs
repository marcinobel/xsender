//! Console: controller output, a command line with up/down history, saved
//! commands, copy and clear, and a pop-out window.

use super::{card_frame, App};
use crate::theme::T;
use egui::{Align, Id, Layout, Order, Pos2, Rect, RichText};
use serde_json::{json, Value};
use xsender_core::state::MachineState;

impl App {
    pub(super) fn console_card(&mut self, ctx: &egui::Context, full: Rect, m: &Option<MachineState>) {
        let left = full.min.x + 10.0 + 312.0 + 10.0;
        let right = full.max.x - 360.0 - 10.0;
        let w = (right - left).max(200.0);
        let idle = m.as_ref().is_some_and(|m| m.connection.state == xsender_core::state::ConnState::Connected && m.status.state == "Idle");
        let bar = self.cfg()["macro_bar"].as_bool().unwrap_or(false);
        if self.console_popout {
            let mut open = true;
            egui::Window::new("Console").open(&mut open).default_size([620.0, 360.0]).resizable(true).show(ctx, |ui| {
                self.console_body(ui, ui.available_width(), 300.0, idle, bar, true);
            });
            if !open {
                self.console_popout = false;
            }
            return;
        }
        // Stacked layout: no room for the console card (Pop out still works
        // through its shortcut).
        if super::display::narrow(&self.cfg(), full) {
            return;
        }
        let h = if self.console_open { 190.0 } else { 34.0 } + if bar { 30.0 } else { 0.0 };
        let pos = Pos2::new(left, full.max.y - 26.0 - 10.0 - h);
        egui::Area::new(Id::unique("console_card")).fixed_pos(pos).order(Order::Middle).show(ctx, |ui| {
            card_frame().inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                ui.set_width(w - 20.0);
                ui.set_height(h - 12.0);
                self.console_body(ui, w, h, idle, bar, false);
            });
        });
    }

    fn console_body(&mut self, ui: &mut egui::Ui, w: f32, h: f32, idle: bool, bar: bool, popped: bool) {
        if bar {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Macros").small().color(T.dim));
                self.macro_bar(ui, idle);
            });
        }
        ui.horizontal(|ui| {
            if !popped {
                let arrow = if self.console_open { "−" } else { "+" };
                if ui.add(egui::Button::new(RichText::new(format!("{arrow} Console")).strong()).frame(false)).clicked() {
                    self.console_open = !self.console_open;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("Clear").clicked() {
                    self.be.shared.lock().unwrap().console.clear();
                    self.be.call("console_clear", json!({}));
                }
                if ui.small_button("Copy").on_hover_text("Copy the last 50 lines").clicked() {
                    let text: Vec<String> = {
                        let s = self.be.shared.lock().unwrap();
                        let n = s.console.len();
                        s.console.iter().skip(n.saturating_sub(50)).map(|(d, t)| format!("{} {t}", if d == "out" { ">" } else { "<" })).collect()
                    };
                    ui.ctx().copy_text(text.join("\n"));
                }
                if !popped && ui.small_button("Pop out").on_hover_text("Open the console in its own window").clicked() {
                    self.console_popout = true;
                }
            });
        });
        if !popped && !self.console_open {
            return;
        }
        let lines: Vec<(String, String)> = self.be.shared.lock().unwrap().console.iter().cloned().collect();
        let list_h = (h - 74.0 - if bar { 30.0 } else { 0.0 }).max(60.0);
        egui::ScrollArea::vertical().id_salt("console").stick_to_bottom(true).auto_shrink([false, false]).max_height(list_h).show_rows(ui, 15.0, lines.len(), |ui, range| {
            for (dir, text) in &lines[range] {
                let (pre, c) = match dir.as_str() {
                    "out" => ("›", T.accent),
                    _ if text.starts_with("error") || text.starts_with("ALARM") => ("‹", T.err),
                    _ => ("‹", T.dim),
                };
                ui.horizontal(|ui| {
                    ui.set_height(15.0);
                    ui.label(RichText::new(pre).monospace().size(11.0).color(c));
                    ui.label(RichText::new(text).monospace().size(11.0).color(if dir == "out" { T.text } else { T.dim }));
                });
            }
        });
        // Saved commands.
        if !self.be.shared.lock().unwrap().slots.contains_key("mdi") && !self.be.busy("mdi_list") && self.be.connected() {
            self.be.fetch("mdi", "mdi_list", json!({}));
        }
        let saved = self.be.shared.lock().unwrap().slots.get("mdi").and_then(|v| v.as_array().cloned()).unwrap_or_default();
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut self.console_input).desired_width((w - 190.0).max(80.0)).font(egui::TextStyle::Monospace).hint_text("G-code or $ command"));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Console command"));
            // Up and down walk through the commands sent before.
            if r.has_focus() && !self.console_hist.is_empty() {
                let (up, down) = ui.input(|i| (i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown)));
                let n = self.console_hist.len();
                if up {
                    let p = self.console_hist_pos.map_or(n - 1, |p| p.saturating_sub(1));
                    self.console_hist_pos = Some(p);
                    self.console_input = self.console_hist[p].clone();
                } else if down {
                    match self.console_hist_pos {
                        Some(p) if p + 1 < n => {
                            self.console_hist_pos = Some(p + 1);
                            self.console_input = self.console_hist[p + 1].clone();
                        }
                        _ => {
                            self.console_hist_pos = None;
                            self.console_input.clear();
                        }
                    }
                }
            }
            let send = ui.button("Send").clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
            let line = self.console_input.trim().to_string();
            if send && !line.is_empty() {
                self.be.call("console_send", json!({ "line": line }));
                if self.console_hist.last() != Some(&line) {
                    self.console_hist.push(line.clone());
                }
                self.console_hist_pos = None;
                self.console_input.clear();
                r.request_focus();
            }
            if ui.add_enabled(!line.is_empty(), egui::Button::new("Save command")).on_hover_text("Keep this command in the saved list").clicked() {
                self.be.call_then("mdi_save", json!({ "name": line, "command": line }), Some("mdi".into()), None::<fn(&mut crate::backend::Shared, &Value)>);
            }
        });
        if !saved.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Saved").small().color(T.dim));
                for s in &saved {
                    let name = s["name"].as_str().unwrap_or("").to_string();
                    let cmd = s["command"].as_str().unwrap_or("").to_string();
                    let r = ui.add(egui::Button::new(RichText::new(&name).monospace().size(11.0)).small());
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Send saved {name}")));
                    if r.on_hover_text(&cmd).clicked() {
                        self.be.call("console_send", json!({ "line": cmd }));
                    }
                    let r = ui.add(egui::Button::new(RichText::new("×").size(11.0)).small().frame(false));
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Forget saved {name}")));
                    if r.clicked() {
                        self.be.call_then("mdi_delete", json!({ "name": name }), Some("mdi".into()), None::<fn(&mut crate::backend::Shared, &Value)>);
                    }
                }
            });
        }
    }
}
