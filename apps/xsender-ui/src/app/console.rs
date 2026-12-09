//! Console: controller output, a command line with up/down history, saved
//! commands, copy and clear, and a pop-out window.

use super::control::{outline_btn, right_aligned};
use super::gate::{self, Gate};
use super::{card_frame, App};
use crate::theme::{layout, ty, T};
use crate::ui_kit::{self, icons::{self, Icon}};
use egui::{vec2, Rect, RichText};

/// Width of the Send button.
const SEND_W: f32 = 64.0;
/// Size of the fold caret.
const CARET: f32 = 14.0;
use serde_json::{json, Value};
use xsender_core::state::{ConnState, MachineState};

/// What the console may send right now.
pub(super) struct ConsoleGate {
    /// Connected (Send works at all).
    connected: bool,
    /// A job is being sent: motion and settings lines need "Send anyway".
    job: bool,
    /// The quick macro bar's gate.
    macros: Gate,
}

impl ConsoleGate {
    fn of(m: Option<&MachineState>) -> ConsoleGate {
        ConsoleGate {
            connected: m.is_some_and(|m| m.connection.state == ConnState::Connected),
            job: m.is_some_and(gate::job_active),
            macros: m.map(gate::machine_free).unwrap_or_else(|| Gate::closed("Connect a machine first")),
        }
    }
}

/// A line that can move the machine or change something on it. Only the
/// read-only reports pass: anything else – G, M, $ settings, but also a bare
/// axis word (`X100` moves in the current motion mode), `S`, `T`, a line
/// number or a leading comment – counts.
fn changes_machine(line: &str) -> bool {
    let l = line.trim().to_ascii_uppercase();
    const READ_ONLY: [&str; 9] = ["", "?", "$", "$G", "$#", "$I", "$$", "$HELP", "$E"];
    !READ_ONLY.contains(&l.as_str())
}

#[cfg(test)]
mod tests {
    use super::changes_machine;

    #[test]
    fn only_read_only_reports_skip_the_question() {
        for l in ["?", "$G", "$#", "$I", "$$", " $g "] {
            assert!(!changes_machine(l), "{l}");
        }
        for l in ["X100", "N10 G0 X5", "(c) G0 Z-5", "S12000", "T2", "G10 L20 P0 X0", "$X", "$H", "M3", "G0 X1", "$100=80", "z-5"] {
            assert!(changes_machine(l), "{l}");
        }
    }
}

impl App {
    pub(super) fn console_card(&mut self, ctx: &egui::Context, _full: Rect, m: &Option<MachineState>) {
        let idle = ConsoleGate::of(m.as_ref());
        let bar = self.cfg()["macro_bar"].as_bool().unwrap_or(false);
        if self.console_popout {
            let mut open = true;
            egui::Window::new("Console").open(&mut open).default_size([620.0, 360.0]).resizable(true).show(ctx, |ui| {
                self.console_body(ui, 300.0, &idle, bar, true);
            });
            if !open {
                self.console_popout = false;
            }
            return;
        }
        // The stacked layout leaves no console rect: the console is a tab in
        // the machine card there, and the view toolbar can pop it out.
        let rect = self.rects.console;
        super::layout::card(ctx, "console_card", "Console panel", rect, card_frame().inner_margin(egui::Margin::symmetric(10, 6)), |ui| {
            self.console_body(ui, rect.height(), &idle, bar, false);
        });
    }

    /// The Console tab of the machine card (stacked layout): the same body
    /// as the pop-out window, filling the card.
    pub(super) fn console_tab(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let idle = ConsoleGate::of(Some(m));
        let bar = self.cfg()["macro_bar"].as_bool().unwrap_or(false);
        let h = ui.available_height();
        self.console_body(ui, h, &idle, bar, true);
    }

    /// Sends a console line, unless it changes the machine while a job runs:
    /// then it waits for "Send anyway".
    fn console_send(&mut self, line: &str, g: &ConsoleGate) {
        if g.job && changes_machine(line) {
            self.console_confirm = Some(line.to_string());
        } else {
            self.be.call("console_send", json!({ "line": line }));
        }
    }

    /// The warning row while a job runs, and the "Send anyway" confirm.
    fn console_job_warning(&mut self, ui: &mut egui::Ui, g: &ConsoleGate) {
        if !g.job {
            self.console_confirm = None;
            return;
        }
        ui.label(RichText::new("A job is running: commands run between job lines.").small().color(T.warn));
        let Some(line) = self.console_confirm.clone() else { return };
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("Send {line} now?")).small().color(T.warn));
            if ui_kit::btn_sm(ui, "Send anyway", true).clicked() {
                self.be.call("console_send", json!({ "line": line }));
                self.console_confirm = None;
            }
            if ui_kit::btn_sm(ui, "Don't send", true).clicked() {
                self.console_confirm = None;
            }
        });
    }

    fn console_body(&mut self, ui: &mut egui::Ui, h: f32, g: &ConsoleGate, bar: bool, popped: bool) {
        if bar {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Macros").small().color(T.dim));
                self.macro_bar(ui, &g.macros);
            });
        }
        ui.horizontal(|ui| {
            if !popped {
                // Caret and title in one control that reports whether it is open.
                let icon = if self.console_open { Icon::CaretDown } else { Icon::CaretRight };
                let id = egui::IdSalt::new("console_caret");
                let atoms = (egui::Atom::custom(id, vec2(CARET, CARET)), RichText::new("Console").strong());
                let r = egui::Button::new(atoms).frame(false).atom_ui(ui);
                if let Some(rect) = r.rect(id) {
                    icons::paint(ui.painter(), rect, icon, T.text);
                }
                let open = self.console_open;
                r.response.ctx.accesskit_node_builder(r.response.id, |n| n.set_expanded(open));
                if ui_kit::tip(r.response, if open { "Fold the console" } else { "Unfold the console" }).clicked() {
                    self.console_open = !self.console_open;
                }
            }
            right_aligned(ui, if popped { "console_tools_popped" } else { "console_tools" }, |ui| {
                if !popped && ui_kit::btn_sm(ui, "Pop out", true).on_hover_text("Open the console in its own window").clicked() {
                    self.console_popout = true;
                }
                if ui_kit::btn_sm(ui, "Copy", true).on_hover_text("Copy the last 50 lines").clicked() {
                    let text: Vec<String> = {
                        let s = self.be.shared.lock().unwrap();
                        let n = s.console.len();
                        s.console.iter().skip(n.saturating_sub(50)).map(|(d, t)| format!("{} {t}", if d == "out" { ">" } else { "<" })).collect()
                    };
                    ui.ctx().copy_text(text.join("\n"));
                }
                if ui_kit::btn_sm(ui, "Clear", true).on_hover_text("Clear the console").clicked() {
                    self.be.shared.lock().unwrap().console.clear();
                    self.be.call("console_clear", json!({}));
                }
            });
        });
        if !popped && !self.console_open {
            return;
        }
        self.console_job_warning(ui, g);
        // Saved commands.
        if !self.be.shared.lock().unwrap().slots.contains_key("mdi") && !self.be.busy("mdi_list") && self.be.connected() {
            self.be.fetch("mdi", "mdi_list", json!({}));
        }
        let saved = self.be.shared.lock().unwrap().slots.get("mdi").and_then(|v| v.as_array().cloned()).unwrap_or_default();
        let lines: Vec<(String, String)> = self.be.shared.lock().unwrap().console.iter().cloned().collect();
        let list_h = if popped {
            (h - 74.0 - if bar { 30.0 } else { 0.0 }).max(60.0)
        } else {
            // The docked card has a fixed height: the list takes what the
            // input row and the saved commands leave.
            let m = crate::theme::layout::current();
            let gap = ui.spacing().item_spacing.y;
            let below = m.control_h + gap + if saved.is_empty() { 0.0 } else { m.small_h + gap };
            (ui.available_height() - below).max(15.0)
        };
        egui::ScrollArea::vertical().id_salt("console").stick_to_bottom(true).auto_shrink([false, false]).max_height(list_h).show_rows(ui, 15.0, lines.len(), |ui, range| {
            for (dir, text) in &lines[range] {
                let (pre, c) = match dir.as_str() {
                    "out" => ("›", T.accent),
                    _ if text.starts_with("error") || text.starts_with("ALARM") => ("‹", T.err),
                    _ => ("‹", T.dim),
                };
                ui.horizontal(|ui| {
                    ui.set_height(15.0);
                    ui.label(RichText::new(pre).monospace().size(ty::MONO).color(c));
                    ui.label(RichText::new(text).monospace().size(ty::MONO).color(if dir == "out" { T.text } else { T.dim }));
                });
            }
        });
        ui.horizontal(|ui| {
            // The field takes what Send and Save leave.
            let side = SEND_W + layout::current().small_h + 2.0 * ui.spacing().item_spacing.x;
            let field_w = (ui.available_width() - side).max(80.0);
            let r = ui.add(egui::TextEdit::singleline(&mut self.console_input).desired_width(field_w).font(egui::TextStyle::Monospace).hint_text("G-code or $ command"));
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
            let h = layout::current().small_h;
            let send_btn = outline_btn(ui, None, "Send", "Send", T.accent, vec2(SEND_W, h), g.connected);
            let send_btn = if g.connected { ui_kit::tip(send_btn, "Send the line (Enter)") } else { ui_kit::tip(send_btn, "Connect first") };
            let send = send_btn.clicked() || (g.connected && r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
            let line = self.console_input.trim().to_string();
            if send && !line.is_empty() {
                self.console_send(&line, g);
                if self.console_hist.last() != Some(&line) {
                    self.console_hist.push(line.clone());
                }
                self.console_hist_pos = None;
                self.console_input.clear();
                r.request_focus();
            }
            let save = ui_kit::icon_btn(ui, Icon::Bookmark, "Save command", !line.is_empty());
            if save.clicked() {
                self.be.call_then("mdi_save", json!({ "name": line, "command": line }), Some("mdi".into()), None::<fn(&mut crate::backend::Shared, &Value)>);
            }
        });
        if !saved.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Saved").small().color(T.dim));
                for s in &saved {
                    let name = s["name"].as_str().unwrap_or("").to_string();
                    let cmd = s["command"].as_str().unwrap_or("").to_string();
                    let r = ui_kit::btn_sm(ui, RichText::new(&name).monospace().size(ty::MONO), g.connected);
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, g.connected, format!("Send saved {name}")));
                    let r = if g.connected { r } else { ui_kit::tip(r, "Connect first") };
                    if r.on_hover_text(&cmd).clicked() {
                        self.console_send(&cmd, g);
                    }
                    if ui_kit::icon_btn(ui, crate::ui_kit::icons::Icon::Close, &format!("Forget saved {name}"), true).clicked() {
                        self.be.call_then("mdi_delete", json!({ "name": name }), Some("mdi".into()), None::<fn(&mut crate::backend::Shared, &Value)>);
                    }
                }
            });
        }
    }
}
