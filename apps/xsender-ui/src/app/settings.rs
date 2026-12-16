//! Settings tab: the page picker, the search across pages and the Safety
//! page with its rules.

use super::App;
use crate::keymap::ACTIONS;
use crate::theme::{section, space, Tone, T};
use crate::ui_kit::{self, icons::Icon, tone_btn};
use egui::{RichText, Ui};
use serde_json::{json, Value};
use xsender_core::state::{ConnState, MachineState};

/// Pages of the Settings tab under their headings, in picker order:
/// machine setup first, then how work is done, then the window itself.
pub const SETTINGS_GROUPS: [(&str, &[&str]); 3] = [
    ("Machine", &["Safety", "Machine", "Tool change", "Spindle and coolant", "Firmware"]),
    ("Work", &["Jogging", "Jobs and files", "Keyboard"]),
    ("App", &["General", "Notifications"]),
];

/// Pages of the Settings tab, in picker order (`SETTINGS_GROUPS` without
/// the headings).
pub const SETTINGS_PAGES: [&str; 10] = ["Safety", "Machine", "Tool change", "Spindle and coolant", "Firmware", "Jogging", "Jobs and files", "Keyboard", "General", "Notifications"];

/// Pages a search walks through. Keyboard and Firmware have their own
/// finders; the search links to them instead.
const SEARCHED: [&str; 8] = ["Safety", "Machine", "General", "Jogging", "Spindle and coolant", "Tool change", "Jobs and files", "Notifications"];

/// Card bodies at least this wide list the pages down the side; narrower
/// ones use a combo, so the page itself keeps the width it needs.
const SIDE_LIST_MIN_W: f32 = 520.0;
/// Width of the side list.
const SIDE_LIST_W: f32 = 150.0;
/// Width of the page combo.
const PICKER_W: f32 = 150.0;
/// Height of the open page combo: every page shows without scrolling.
const PICKER_H: f32 = 420.0;

/// A search running in this frame: rows whose label does not contain
/// `query` are skipped, and the page name shows above its first match.
pub(super) struct SearchFrame {
    query: String,
    heading: Option<&'static str>,
    hits: usize,
}

/// Which setting a safety rule changes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Store {
    /// A machine rule in the daemon's policy (`policy_set`).
    Policy,
    /// An xsender setting (`config_set`); the key path is in the rule id.
    Config,
}

/// One safety rule on the Safety page.
struct Rule {
    id: &'static str,
    label: &'static str,
    help: &'static str,
    /// Said before turning the rule off, followed by "Turn off?".
    warning: &'static str,
    /// The rule protects by default (so "off" is worth a warning).
    default_on: bool,
    /// Short name for the status bar's list of rules that are off.
    short: &'static str,
    store: Store,
}

static RULES: [Rule; 5] = [
    Rule {
        id: "agent_confirm_motion",
        label: "Ask me before an agent moves the machine",
        help: "Agents (MCP or the command line) wait until you press Allow before any move.",
        warning: "Agents could move the machine while nobody watches.",
        default_on: true,
        short: "agent approval",
        store: Store::Policy,
    },
    Rule {
        id: "require_homing",
        label: "Require homing before a run",
        help: "A run waits until the machine has homed since it was switched on, so every position is known.",
        warning: "Runs may start from a position the machine does not know.",
        default_on: false,
        short: "homing before a run",
        store: Store::Policy,
    },
    Rule {
        id: "block_out_of_bounds",
        label: "Block runs that leave the machine travel",
        help: "Before a run starts, the program is checked against the machine's travel. A program that goes past it does not start.",
        warning: "Runs may crash into the frame.",
        default_on: true,
        short: "travel check",
        store: Store::Policy,
    },
    Rule {
        id: "clamp_to_limits",
        label: "Stop jogs at the machine travel",
        help: "Jogs end at the travel limits instead of running into the end stops.",
        warning: "Jogs may run into the end stops.",
        default_on: true,
        short: "jog limits",
        store: Store::Config,
    },
    Rule {
        id: "confirm_zero",
        label: "Ask before setting work zero",
        help: "Set 0 asks before it changes work zero. Zero all always asks, and every zero can be undone for 8 s.",
        warning: "Set 0 will change work zero at once (you can still undo it for 8 s).",
        default_on: false,
        short: "zero confirm",
        store: Store::Config,
    },
];

/// Current value of a rule: from the daemon's policy (when known) or the
/// xsender settings.
fn rule_value(rule: &Rule, policy: Option<&Value>, cfg: &Value) -> Option<bool> {
    match (rule.store, rule.id) {
        (Store::Policy, id) => policy.filter(|p| p.is_object()).map(|p| p[id].as_bool().unwrap_or(rule.default_on)),
        (Store::Config, "clamp_to_limits") => cfg.is_object().then(|| cfg["jog"]["clamp_to_limits"].as_bool().unwrap_or(true)),
        (Store::Config, id) => cfg.is_object().then(|| cfg[id].as_bool().unwrap_or(rule.default_on)),
    }
}

/// Short names of the protective rules that are turned off, for the status
/// bar. Agent approval is left out: the status bar names it on its own.
pub fn rules_off(policy: Option<&Value>, cfg: &Value) -> Vec<&'static str> {
    RULES
        .iter()
        .filter(|r| r.default_on && r.id != "agent_confirm_motion")
        .filter(|r| rule_value(r, policy, cfg) == Some(false))
        .map(|r| r.short)
        .collect()
}

impl App {
    /// Whether a settings row with this label shows: always, unless a search
    /// runs and the label does not contain it. The first match of a page
    /// draws the page name above it.
    pub(super) fn row_shown(&mut self, ui: &mut Ui, label: &str) -> bool {
        let Some(s) = self.search.as_mut() else { return true };
        if !label.to_lowercase().contains(&s.query) {
            return false;
        }
        s.hits += 1;
        if let Some(h) = s.heading.take() {
            section(ui, h);
        }
        true
    }

    /// A search runs in this frame.
    pub(super) fn searching(&self) -> bool {
        self.search.is_some()
    }

    /// A titled group of settings: a caption over an inset. During a search
    /// only the matching rows show, without the frame.
    pub(super) fn settings_group(&mut self, ui: &mut Ui, title: &str, add: impl FnOnce(&mut App, &mut Ui)) {
        if self.searching() {
            add(self, ui);
            return;
        }
        section(ui, title);
        ui_kit::inset(ui, Tone::Neutral, |ui| add(self, ui));
    }

    /// Long help under a collapsed "About …" header; hidden during a search.
    pub(super) fn settings_about(&self, ui: &mut Ui, title: &str, text: &str) {
        if !self.searching() {
            ui_kit::about(ui, title, text);
        }
    }

    /// Opens a Settings page, asking first when firmware changes are not
    /// applied.
    pub(super) fn go_settings_page(&mut self, page: &'static str) {
        if self.settings_page == page {
            return;
        }
        if self.settings_page == "Firmware" && !self.settings_pending.is_empty() {
            self.leave_to = Some((super::Tab::Settings, Some(page)));
        } else {
            self.settings_page = page;
        }
    }

    pub(super) fn tab_settings(&mut self, ui: &mut Ui, m: &MachineState) {
        self.search = None;
        if ui.available_width() >= SIDE_LIST_MIN_W {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(SIDE_LIST_W);
                    self.settings_side_list(ui);
                });
                ui.separator();
                ui.vertical(|ui| {
                    self.settings_search_field(ui);
                    self.settings_content(ui, m);
                });
            });
        } else {
            ui.horizontal(|ui| {
                self.settings_combo(ui);
                self.settings_search_field(ui);
            });
            self.settings_content(ui, m);
        }
    }

    /// The page picker as a combo (the standard card width).
    fn settings_combo(&mut self, ui: &mut Ui) {
        let mut pick = None;
        let r = egui::ComboBox::from_id_salt("settings_page").width(PICKER_W).height(PICKER_H).selected_text(self.settings_page).show_ui(ui, |ui| {
            for (heading, pages) in SETTINGS_GROUPS {
                section(ui, heading);
                for p in pages {
                    if ui_kit::menu_option(ui, self.settings_page == *p, *p).clicked() {
                        pick = Some(*p);
                    }
                }
            }
        });
        r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, "Settings page"));
        if let Some(p) = pick {
            self.settings_search.clear();
            self.go_settings_page(p);
        }
    }

    /// The page picker as a vertical list (wide cards).
    fn settings_side_list(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = space::XXS;
        for (heading, pages) in SETTINGS_GROUPS {
            section(ui, heading);
            for p in pages {
                if ui_kit::choice(ui, self.settings_page == *p, p).clicked() {
                    self.settings_search.clear();
                    self.go_settings_page(p);
                }
            }
        }
    }

    /// "Search settings" with a clear button. Off while firmware changes
    /// wait, so they are not hidden by a search.
    fn settings_search_field(&mut self, ui: &mut Ui) {
        let blocked = !self.settings_pending.is_empty();
        ui.horizontal(|ui| {
            let side = crate::theme::layout::current().small_h;
            let clear = !self.settings_search.is_empty();
            let w = (ui.available_width() - if clear { side + ui.spacing().item_spacing.x } else { 0.0 }).max(60.0);
            let r = ui.add_enabled(!blocked, egui::TextEdit::singleline(&mut self.settings_search).hint_text("Search settings").desired_width(w));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, !blocked, "Search settings"));
            if blocked {
                ui_kit::tip(r, "Apply or discard the firmware changes first");
            }
            if clear && ui_kit::icon_btn(ui, Icon::Close, "Clear search", true).clicked() {
                self.settings_search.clear();
            }
        });
    }

    fn settings_content(&mut self, ui: &mut Ui, m: &MachineState) {
        ui.separator();
        let q = self.settings_search.trim().to_lowercase();
        if q.is_empty() {
            let page = self.settings_page;
            self.settings_page_body(ui, m, page);
        } else {
            self.settings_search_results(ui, m, &q);
        }
    }

    fn settings_page_body(&mut self, ui: &mut Ui, m: &MachineState, page: &str) {
        let needs_cfg = !matches!(page, "Safety" | "Machine" | "Firmware");
        if needs_cfg && !self.cfg().is_object() {
            if !self.searching() {
                ui.label(RichText::new("Loading settings…").small().color(T.dim));
            }
            return;
        }
        match page {
            "Safety" => self.settings_safety(ui, m),
            "Machine" => self.settings_machine(ui, m),
            "General" => self.settings_general(ui),
            "Jogging" => self.settings_jogging(ui),
            "Spindle and coolant" => self.settings_spindle(ui),
            "Tool change" => {
                let c = self.cfg();
                self.toolchange_settings(ui, &c, Some(m));
            }
            "Jobs and files" => self.settings_jobs(ui),
            "Notifications" => self.settings_notifications(ui),
            "Keyboard" => self.settings_keys(ui),
            _ => self.settings_firmware(ui, m),
        }
    }

    /// Every searched page with only its matching rows, then links into the
    /// Keyboard and Firmware finders.
    fn settings_search_results(&mut self, ui: &mut Ui, m: &MachineState, q: &str) {
        self.search = Some(SearchFrame { query: q.to_string(), heading: None, hits: 0 });
        for p in SEARCHED {
            if let Some(s) = self.search.as_mut() {
                s.heading = Some(p);
            }
            self.settings_page_body(ui, m, p);
        }
        let hits = self.search.take().map(|s| s.hits).unwrap_or(0);
        let keys = ACTIONS.iter().filter(|a| a.label.to_lowercase().contains(q)).count();
        if keys > 0 {
            section(ui, "Keyboard");
            ui.horizontal_wrapped(|ui| {
                ui_kit::help(ui, &format!("{keys} shortcuts match"));
                if ui_kit::btn_sm(ui, "Show the shortcuts", true).clicked() {
                    self.shortcut_filter = q.to_string();
                    self.settings_search.clear();
                    self.go_settings_page("Keyboard");
                }
            });
        }
        if hits == 0 && keys == 0 {
            ui.label(RichText::new(format!("No settings match \u{201c}{q}\u{201d}.")).color(T.dim));
        }
        section(ui, "Firmware");
        let r = ui_kit::btn_sm(ui, "Search the firmware settings", true);
        if ui_kit::tip(r, "Looks for the words in the controller's own settings ($ values)").clicked() {
            self.settings_filter = q.to_string();
            self.settings_search.clear();
            self.go_settings_page("Firmware");
        }
    }

    /// Settings › Safety: the machine rules (from the daemon, so only while
    /// connected) and xsender's own safety settings. Turning a rule off asks
    /// first.
    fn settings_safety(&mut self, ui: &mut Ui, m: &MachineState) {
        let connected = m.connection.state == ConnState::Connected;
        let policy = self.be.shared.lock().unwrap().status.as_ref().map(|s| s["policy"].clone()).filter(|p| p.is_object() && connected);
        let cfg = self.cfg();
        self.settings_group(ui, "Runs and agents", |me, ui| {
            if policy.is_none() {
                if !me.searching() {
                    ui_kit::help(ui, "Connect to set the rules for this machine.");
                }
                return;
            }
            for rule in RULES.iter().filter(|r| r.store == Store::Policy) {
                me.safety_rule(ui, rule, policy.as_ref(), &cfg);
            }
        });
        if !cfg.is_object() {
            return;
        }
        self.settings_group(ui, "Jogging and zero", |me, ui| {
            for rule in RULES.iter().filter(|r| r.store == Store::Config) {
                me.safety_rule(ui, rule, policy.as_ref(), &cfg);
            }
        });
        self.settings_about(ui, "the safety rules", "Rules that are off are listed in the status bar. They apply to this window, the command line and agents alike.");
    }

    /// One rule: a checkbox, a dim description and, after unticking, an
    /// inline "Turn off?" with Keep on as the safe choice.
    fn safety_rule(&mut self, ui: &mut Ui, rule: &'static Rule, policy: Option<&Value>, cfg: &Value) {
        let Some(on) = rule_value(rule, policy, cfg) else { return };
        if !self.row_shown(ui, rule.label) {
            return;
        }
        let mut v = on;
        if ui.checkbox(&mut v, rule.label).changed() {
            if v {
                self.safety_ask = None;
                self.set_rule(rule, true, policy);
            } else {
                self.safety_ask = Some(rule.id);
            }
        }
        ui.horizontal(|ui| {
            ui.add_space(ui.spacing().icon_width + ui.spacing().icon_spacing);
            ui.add(egui::Label::new(RichText::new(rule.help).text_style(egui::TextStyle::Small).color(T.dim)).wrap());
        });
        if self.safety_ask == Some(rule.id) {
            ui_kit::inset(ui, Tone::Warn, |ui| {
                let r = ui.add(egui::Label::new(RichText::new(format!("{} Turn off?", rule.warning)).color(T.text)).wrap());
                ui_kit::a11y::live(&r, true);
                ui.horizontal(|ui| {
                    let keep = tone_btn(ui, "Keep on", Tone::Neutral, true);
                    ui.add_space(space::M);
                    let off = tone_btn(ui, "Turn off", Tone::Danger, true);
                    if keep.clicked() {
                        self.safety_ask = None;
                    } else if off.clicked() {
                        self.safety_ask = None;
                        self.set_rule(rule, false, policy);
                    }
                });
            });
        }
        ui.add_space(space::XS);
    }

    fn set_rule(&self, rule: &Rule, on: bool, policy: Option<&Value>) {
        match (rule.store, rule.id) {
            (Store::Policy, id) => {
                let Some(p) = policy else { return };
                let mut p = p.clone();
                p[id] = json!(on);
                self.be.call("policy_set", json!({ "policy": p }));
            }
            (Store::Config, "clamp_to_limits") => self.cfg_set(json!({ "jog": { "clamp_to_limits": on } })),
            (Store::Config, id) => self.cfg_set(json!({ id: on })),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_pages_are_the_grouped_pages_in_order() {
        let grouped: Vec<&str> = SETTINGS_GROUPS.iter().flat_map(|(_, pages)| pages.iter().copied()).collect();
        assert_eq!(grouped, SETTINGS_PAGES);
    }

    #[test]
    fn rules_off_lists_only_protective_rules() {
        let policy = json!({ "agent_confirm_motion": false, "require_homing": false, "block_out_of_bounds": false });
        let cfg = json!({ "jog": { "clamp_to_limits": false }, "confirm_zero": false });
        assert_eq!(rules_off(Some(&policy), &cfg), vec!["travel check", "jog limits"]);
        let policy = json!({ "agent_confirm_motion": true, "block_out_of_bounds": true });
        let cfg = json!({ "jog": { "clamp_to_limits": true } });
        assert!(rules_off(Some(&policy), &cfg).is_empty());
        // Nothing known yet: nothing listed.
        assert!(rules_off(None, &Value::Null).is_empty());
    }
}
