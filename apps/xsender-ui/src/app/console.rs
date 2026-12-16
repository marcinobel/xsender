//! Console: controller output, a command line with up/down history, saved
//! commands, copy and clear, and a pop-out window.

use super::control::{outline_btn, right_aligned};
use super::gate::{self, Gate};
use super::{card_frame, App};
use crate::theme::{layout, space, ty, T};
use crate::ui_kit::{self, icons::{self, Icon}};
use egui::{vec2, Rect, RichText};

/// Width of the Send button.
const SEND_W: f32 = 64.0;
/// Size of the fold caret.
const CARET: f32 = 14.0;
/// Default size of the popped-out console window.
const POPOUT_SIZE: [f32; 2] = [620.0, 360.0];
/// A window shorter than this (points) starts with the console folded, so
/// the view keeps its room (a 1366×768 laptop, plan B2).
const SHORT_WINDOW_H: f32 = 900.0;
/// Size of the icon before the job note.
const NOTE_ICON: f32 = 12.0;
use serde_json::{json, Value};
use std::ops::Range;
use xsender_core::state::{ConnState, MachineState};

/// The log rows wholly inside the visible part `view_top..view_bottom` of
/// a list of `total` rows, `pitch` apart. A row cut by the top edge is left
/// out, so no half row shows under the lines above the log.
fn whole_rows(view_top: f32, view_bottom: f32, pitch: f32, row_h: f32, total: usize) -> Range<usize> {
    let first = ((view_top / pitch).ceil().max(0.0) as usize).min(total);
    let fit = (((view_bottom - row_h) / pitch).floor() + 1.0).max(0.0) as usize;
    first..fit.clamp(first, total)
}

/// What the console may send right now.
pub(super) struct ConsoleGate {
    /// Connected (Send works at all).
    connected: bool,
    /// A job is being sent: motion and settings lines need "Send anyway".
    job: bool,
    /// The derived state while a job is being sent ("Running 40 %",
    /// "Paused · tool change T2"), for the warning row.
    job_state: String,
    /// The quick macro bar's gate.
    macros: Gate,
}

impl ConsoleGate {
    fn of(m: Option<&MachineState>) -> ConsoleGate {
        ConsoleGate {
            connected: m.is_some_and(|m| m.connection.state == ConnState::Connected),
            job: m.is_some_and(gate::job_active),
            job_state: m.map(|m| gate::display_state(m).0).unwrap_or_default(),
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

/// A saved command that was just forgotten: Undo saves it again, name and
/// command, until the toast expires or is closed.
pub(super) struct ForgottenCommand {
    toast: ui_kit::UndoToast,
    name: String,
    command: String,
}

impl App {
    /// The console starts folded on a short window. Decided once, from the
    /// first frame's size; after that only its caret folds it.
    pub(super) fn fold_console_on_short_window(&mut self, full: Rect) {
        if !self.console_fold_set {
            self.console_fold_set = true;
            if full.height() < SHORT_WINDOW_H {
                self.console_open = false;
            }
        }
    }

    pub(super) fn console_card(&mut self, ctx: &egui::Context, _full: Rect, m: &Option<MachineState>) {
        let idle = ConsoleGate::of(m.as_ref());
        let bar = self.cfg()["macro_bar"].as_bool().unwrap_or(false);
        if self.console_popout {
            let mut open = true;
            ui_kit::dialog(ctx, "Console", &mut open, |w| w.default_size(POPOUT_SIZE).resizable(true), |ui| {
                self.console_body(ui, 300.0, &idle, bar, true, false);
            });
            if !open {
                self.console_popout = false;
            }
            return;
        }
        // The stacked layout leaves no console rect: the console is a tab in
        // the machine card there, with its own Pop out.
        let rect = self.rects.console;
        super::layout::card(ctx, "console_card", "Console panel", rect, card_frame().inner_margin(egui::Margin::symmetric(space::M as i8, space::S as i8)), |ui| {
            self.console_body(ui, rect.height(), &idle, bar, false, true);
        });
    }

    /// The Console tab of the machine card (stacked layout): the same body
    /// as the pop-out window, filling the card, with Pop out.
    pub(super) fn console_tab(&mut self, ui: &mut egui::Ui, m: &MachineState) {
        let idle = ConsoleGate::of(Some(m));
        let bar = self.cfg()["macro_bar"].as_bool().unwrap_or(false);
        let h = ui.available_height();
        let pop_out = !self.console_popout;
        self.console_body(ui, h, &idle, bar, true, pop_out);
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
        // The state as the pill says it: a paused job is not "running".
        // Information, so dim with an icon: amber is kept for the question
        // below, which needs an answer (plan E3b).
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(NOTE_ICON, NOTE_ICON), egui::Sense::hover());
            icons::paint(ui.painter(), rect, Icon::Info, T.dim);
            ui.label(RichText::new(format!("A job is active ({}): commands run between job lines.", g.job_state)).small().color(T.dim));
        });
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

    /// `popped`: shown on its own (window or tab), so it has no fold caret
    /// and fills `h`. `pop_out`: offer Pop out.
    fn console_body(&mut self, ui: &mut egui::Ui, h: f32, g: &ConsoleGate, bar: bool, popped: bool, pop_out: bool) {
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
                if pop_out && ui_kit::btn_sm(ui, "Pop out", true).on_hover_text("Open the console in its own window").clicked() {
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
        self.console_forgot = self.console_forgot.take().filter(|f| !f.toast.expired(std::time::Instant::now()));
        // The docked card is too short (Shop floor) for the saved commands
        // and the undo toast both: the toast takes the saved row while it
        // shows. The pop-out and the tab have room for both.
        let toast_row = self.console_forgot.is_some();
        let saved_row = !saved.is_empty() && (popped || !toast_row);
        let lines: Vec<(String, String)> = self.be.shared.lock().unwrap().console.iter().cloned().collect();
        let list_h = if popped {
            (h - 74.0 - if bar { 30.0 } else { 0.0 }).max(60.0)
        } else {
            // The docked card has a fixed height: the list takes what the
            // input row and the saved commands leave.
            let m = crate::theme::layout::current();
            let gap = ui.spacing().item_spacing.y;
            // The undo toast: one row of small buttons, its padding and edge.
            let row = if toast_row { m.small_h.max(ui.spacing().interact_size.y) + 2.0 * (space::S + 1.0) } else if saved_row { m.small_h } else { 0.0 };
            let below = m.control_h + gap + if row > 0.0 { row + gap } else { 0.0 };
            (ui.available_height() - below).max(ty::MONO_LINE)
        };
        // Whole rows only: the list sticks to the bottom, so a height that
        // is not a whole number of rows slices the top line.
        let row_h = ty::MONO_LINE;
        let pitch = row_h + ui.spacing().item_spacing.y;
        let rows = ((list_h + ui.spacing().item_spacing.y) / pitch).floor().max(1.0);
        let list_h = rows * pitch - ui.spacing().item_spacing.y;
        let spacing = ui.spacing().item_spacing.y;
        // Exactly `list_h`: egui's least height for a list that scrolls
        // (64) would push the command line out of the docked card.
        egui::ScrollArea::vertical()
            .id_salt("console")
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .max_height(list_h)
            .min_scrolled_height(list_h)
            .show_viewport(ui, |ui, view| {
            ui.set_height((pitch * lines.len() as f32 - spacing).max(0.0));
            let top = ui.max_rect().top();
            for i in whole_rows(view.min.y, view.max.y, pitch, row_h, lines.len()) {
                let (dir, text) = &lines[i];
                let (pre, c) = match dir.as_str() {
                    "out" => ("›", T.accent),
                    _ if text.starts_with("error") || text.starts_with("ALARM") => ("‹", T.err),
                    _ => ("‹", T.dim),
                };
                // Every row takes exactly `row_h` at its fixed place: a
                // taller row (`ui.horizontal` is at least the control height)
                // made the list jump every frame while it stuck to the bottom.
                let rect = Rect::from_min_size(egui::pos2(ui.max_rect().left(), top + i as f32 * pitch), vec2(ui.max_rect().width(), row_h));
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
                    ui.label(RichText::new(pre).monospace().size(ty::MONO).color(c));
                    ui.add(egui::Label::new(RichText::new(text).monospace().size(ty::MONO).color(if dir == "out" { T.text } else { T.dim })).truncate());
                });
            }
        });
        ui.horizontal(|ui| {
            // The field takes what Send and Save leave.
            let side = SEND_W + layout::current().small_h + 2.0 * ui.spacing().item_spacing.x;
            let field_w = (ui.available_width() - side).max(80.0);
            // Field and Send share one height (the density's control height)
            // with the text centred in the field.
            let h = layout::current().control_h;
            let pad_y = ((h - ty::MONO_LINE) / 2.0).max(0.0);
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.console_input)
                    .desired_width(field_w)
                    .font(egui::TextStyle::Monospace)
                    .margin(vec2(space::S, pad_y))
                    .min_size(vec2(0.0, h))
                    .hint_text("G-code or $ command"),
            );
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
            let send_btn = outline_btn(ui, None, "Send", "Send", T.accent, vec2(SEND_W, h), g.connected);
            let send_btn = if g.connected { ui_kit::tip(send_btn, "Send the line (Enter)") } else { ui_kit::tip(send_btn, "Connect first") };
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let send = send_btn.clicked() || (g.connected && enter);
            let line = self.console_input.trim().to_string();
            // Enter keeps the line focused even when nothing is sent (an
            // empty line, or no machine): text typed on afterwards must
            // not land on the shortcuts ("G0 F500" → Shift+F, UX-M10).
            if enter {
                r.request_focus();
            }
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
        if saved_row {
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
                        // A newer forget replaces the offer, as in the
                        // maintenance list.
                        self.console_forgot = Some(ForgottenCommand { toast: ui_kit::UndoToast::new(format!("Saved command forgotten: {name}")), name, command: cmd });
                    }
                }
            });
        }
        self.forgotten_command_toast(ui);
    }

    /// A different command was saved under the forgotten one's name since
    /// (review R4-m7): saving the old one again would write over it. The
    /// forgotten command itself, still listed until the forget answers,
    /// does not count.
    fn saved_since(&self, f: &ForgottenCommand) -> bool {
        let s = self.be.shared.lock().unwrap();
        let saved = s.slots.get("mdi").and_then(|v| v.as_array().cloned()).unwrap_or_default();
        saved.iter().any(|c| c["name"] == json!(f.name) && c["command"] != json!(f.command))
    }

    /// The undo toast of the last forgotten command, until it is used or
    /// closed (`console_body` drops it once it expires). It stays when the
    /// forgotten command was the last one.
    fn forgotten_command_toast(&mut self, ui: &mut egui::Ui) {
        let Some(f) = &self.console_forgot else { return };
        // The countdown bar moves.
        ui.ctx().request_repaint();
        // Saving a command needs the daemon only, not the machine.
        match ui_kit::undo_toast(ui, &f.toast, ui.available_width() - 2.0 * space::M, &Gate::open()) {
            ui_kit::UndoAction::Undo => {
                if let Some(f) = self.console_forgot.take() {
                    if self.saved_since(&f) {
                        self.be.shared.lock().unwrap().toast(format!("Not undone: a command named {} was saved since.", f.name), false);
                    } else {
                        self.be.call_then("mdi_save", json!({ "name": f.name, "command": f.command }), Some("mdi".into()), None::<fn(&mut crate::backend::Shared, &Value)>);
                    }
                }
            }
            ui_kit::UndoAction::Dismiss => self.console_forgot = None,
            ui_kit::UndoAction::None => {}
        }
    }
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
