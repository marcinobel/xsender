//! Talks to the xsender daemon. The window never blocks: calls run on a tokio
//! runtime and results land in shared slots that the next frame reads.

use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use xsender_core::controller::Event;
use xsender_core::rpc::{self, Client};
use xsender_core::service::Origin;

#[derive(Clone)]
pub struct Toast {
    pub id: u64,
    pub text: String,
    pub error: bool,
    /// "error", "info" or "success".
    pub kind: &'static str,
    pub at: Instant,
    /// The raw error behind a plain-language message, for "Details".
    pub detail: Option<String>,
}

/// Slot with the last circuit test's answer (`probe_test`).
pub const PROBE_TEST_SLOT: &str = "probe_test";
/// Slot with the link's interruptions and report count at the last
/// calibration helper jog's answer.
pub const JOG_ANSWERED_AT_SLOT: &str = "calibrate_jog_answered_at";
/// Slots whose answers hold only for one daemon link: forgotten when the
/// daemon is lost.
const LINK_SLOTS: [&str; 2] = [PROBE_TEST_SLOT, JOG_ANSWERED_AT_SLOT];

#[derive(Default)]
pub struct Shared {
    /// Offline mode (tests): calls are recorded here instead of sent.
    pub recorded: Vec<(String, Value)>,
    pub status: Option<Value>,
    pub console: VecDeque<(String, String)>,
    pub toasts: Vec<Toast>,
    /// Every notice since start (newest last), for the notification list.
    pub notices: VecDeque<Toast>,
    /// Sound cues waiting to play.
    pub cues: Vec<&'static str>,
    /// Offline mode (tests): cues that would have played.
    pub played: Vec<&'static str>,
    pub slots: HashMap<String, Value>,
    pub busy: HashMap<String, Instant>,
    pub daemon_error: Option<String>,
    next_toast: u64,
}

impl Shared {
    pub fn toast(&mut self, text: impl Into<String>, error: bool) {
        self.notice(text, if error { "error" } else { "info" });
    }
    pub fn toast_ok(&mut self, text: impl Into<String>) {
        self.notice(text, "success");
    }
    /// An error in plain words, with the raw text kept for "Details".
    pub fn toast_error(&mut self, text: impl Into<String>, detail: impl Into<String>) {
        self.notice(text, "error");
        let detail = Some(detail.into());
        if let Some(t) = self.notices.back_mut() {
            t.detail = detail.clone();
        }
        if let Some(t) = self.toasts.last_mut() {
            t.detail = detail;
        }
    }
    fn notice(&mut self, text: impl Into<String>, kind: &'static str) {
        self.next_toast += 1;
        let id = self.next_toast;
        let t = Toast { id, text: text.into(), error: kind == "error", kind, at: Instant::now(), detail: None };
        self.notices.push_back(t.clone());
        while self.notices.len() > 300 {
            self.notices.pop_front();
        }
        self.toasts.push(t);
        if self.toasts.len() > 5 {
            self.toasts.remove(0);
        }
    }
}

#[derive(Clone)]
pub struct Backend {
    offline: bool,
    rt: Arc<tokio::runtime::Runtime>,
    client: Arc<Mutex<Option<Client>>>,
    pub shared: Arc<Mutex<Shared>>,
    ctx: egui::Context,
    /// Wakes the daemon connect loop early (the Retry button).
    retry: Arc<tokio::sync::Notify>,
}

const CONSOLE_MAX: usize = 2000;
const RETRY_EVERY: Duration = Duration::from_secs(2);
/// The daemon was there and has ended. `daemon_error` starts with this text
/// then; the reason why a Retry did not work can follow.
pub const DAEMON_GONE: &str = "The daemon has ended, so the stop buttons here do not work. If the machine moves or its spindle turns, use its emergency button. The window links up again by itself when the daemon is back; Retry starts it.";

impl Backend {
    /// Talks to the daemon, and starts it when there is none yet.
    pub fn start(ctx: egui::Context) -> Backend {
        // The daemon binary sits next to this one.
        let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("xsender"))).unwrap_or_else(|| "xsender".into());
        Self::start_with(ctx, exe)
    }

    /// The same with `exe` as the daemon program.
    pub fn start_with(ctx: egui::Context, exe: PathBuf) -> Backend {
        let rt = Arc::new(tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("tokio"));
        let b = Backend { offline: false, rt, client: Arc::new(Mutex::new(None)), shared: Arc::new(Mutex::new(Shared::default())), ctx, retry: Arc::default() };
        let me = b.clone();
        b.rt.spawn(async move { me.run(exe).await });
        b
    }

    /// A backend that talks to nobody: tests set `shared.status` and read `shared.recorded`.
    pub fn offline(ctx: egui::Context) -> Backend {
        let rt = Arc::new(tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio"));
        Backend { offline: true, rt, client: Arc::new(Mutex::new(None)), shared: Arc::new(Mutex::new(Shared::default())), ctx, retry: Arc::default() }
    }

    async fn run(self, exe: PathBuf) {
        // The first time the window starts the daemon. Later a person may have
        // ended it on purpose, so then only Retry starts it.
        let mut may_start = true;
        let mut was_linked = false;
        loop {
            let found = if may_start { rpc::connect_or_spawn(&exe, Origin::Ui).await } else { Client::connect(&rpc::socket_path(), Origin::Ui).await };
            match found {
                Ok(client) => {
                    self.follow(client).await;
                    may_start = false;
                    was_linked = true;
                    // A Retry from before the link ended does not count.
                    let _ = tokio::time::timeout(Duration::ZERO, self.retry.notified()).await;
                    self.lost(DAEMON_GONE.into());
                }
                // The warning about the stop buttons stays.
                Err(e) if may_start && was_linked => {
                    may_start = false;
                    self.lost(format!("{DAEMON_GONE} {e:#}"));
                }
                Err(e) if may_start => self.lost(format!("{e:#}")),
                Err(_) => {}
            }
            tokio::select! {
                _ = tokio::time::sleep(RETRY_EVERY) => {}
                _ = self.retry.notified() => may_start = true,
            }
        }
    }

    /// No daemon: nothing that the window knew is true any more.
    fn lost(&self, why: String) {
        *self.client.lock().unwrap() = None;
        let mut s = self.shared.lock().unwrap();
        s.status = None;
        // Answers that hold only for this daemon's link (H75, H77) go now,
        // not at the next drawn frame: a minimised window draws none.
        for slot in LINK_SLOTS {
            s.slots.remove(slot);
        }
        s.daemon_error = Some(why);
        drop(s);
        self.ctx.request_repaint();
    }

    /// Shows the machine of this daemon until the daemon ends.
    async fn follow(&self, client: Client) {
        self.shared.lock().unwrap().daemon_error = None;
        *self.client.lock().unwrap() = Some(client.clone());
        // Console history first, then live events.
        if let Ok(Value::Array(lines)) = client.call("console_log", json!({ "limit": 300 })).await {
            let mut s = self.shared.lock().unwrap();
            for l in lines {
                s.console.push_back((l["dir"].as_str().unwrap_or("").into(), l["text"].as_str().unwrap_or("").into()));
            }
        }
        let me = self.clone();
        let events = tokio::spawn(async move { me.events().await });
        while client.is_alive() {
            let answer = client.call("status", json!({})).await;
            {
                let mut s = self.shared.lock().unwrap();
                match answer {
                    Ok(v) => {
                        s.status = Some(v);
                        s.daemon_error = None;
                    }
                    // The end of the link: [`Self::lost`] says it.
                    Err(_) if !client.is_alive() => break,
                    Err(e) => s.daemon_error = Some(format!("{e:#}")),
                }
            }
            self.ctx.request_repaint();
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        events.abort();
    }

    async fn events(self) {
        let Ok(mut rx) = Client::subscribe(&rpc::socket_path()).await else { return };
        while let Some(e) = rx.recv().await {
            apply_event(&mut self.shared.lock().unwrap(), e);
            self.ctx.request_repaint();
        }
    }

    /// Starts the daemon, or reaches it, now instead of at the next try. Does
    /// nothing once connected.
    pub fn retry_daemon(&self) {
        self.retry.notify_one();
    }

    pub fn connected(&self) -> bool {
        self.offline || self.client.lock().unwrap().is_some()
    }

    /// Fire and forget; errors become toasts.
    pub fn call(&self, op: &str, args: Value) {
        self.call_then(op, args, None, None::<fn(&mut Shared, &Value)>);
    }

    /// Calls and stores the result in `slot`.
    pub fn fetch(&self, slot: &str, op: &str, args: Value) {
        self.call_then(op, args, Some(slot.to_string()), None::<fn(&mut Shared, &Value)>);
    }

    /// Calls and shows `done` as a toast when it succeeds.
    pub fn call_toast(&self, op: &str, args: Value, done: &str) {
        let done = done.to_string();
        self.call_then(op, args, None, Some(move |s: &mut Shared, _v: &Value| s.toast_ok(done.clone())));
    }

    pub fn call_then<F: FnOnce(&mut Shared, &Value) + Send + 'static>(&self, op: &str, args: Value, slot: Option<String>, then: Option<F>) {
        if self.offline {
            let mut s = self.shared.lock().unwrap();
            s.recorded.push((op.to_string(), args));
            // A test may have put a canned answer in the slot already; it is
            // handled like a reply from the daemon.
            if let Some(v) = s.slots.get(&format!("canned:{op}")).cloned() {
                if let Some(k) = slot.as_ref() {
                    s.slots.insert(k.clone(), v.clone());
                }
                if let Some(f) = then {
                    f(&mut s, &v);
                }
            }
            return;
        }
        let Some(c) = self.client.lock().unwrap().clone() else {
            self.shared.lock().unwrap().toast("Not connected to the xsender daemon yet", true);
            return;
        };
        let op = op.to_string();
        let shared = self.shared.clone();
        let ctx = self.ctx.clone();
        shared.lock().unwrap().busy.insert(op.clone(), Instant::now());
        self.rt.spawn(async move {
            let r = c.call(&op, args).await;
            let mut s = shared.lock().unwrap();
            s.busy.remove(&op);
            match r {
                Ok(v) => {
                    if let Some(f) = then {
                        f(&mut s, &v);
                    }
                    if let Some(k) = slot {
                        s.slots.insert(k, v);
                    }
                }
                Err(e) => {
                    let raw = format!("{e:#}");
                    s.toast_error(format!("{} failed – {}", op_label(&op), humanize(&raw)), format!("{op}: {raw}"));
                }
            }
            drop(s);
            ctx.request_repaint();
        });
    }

    pub fn is_offline(&self) -> bool {
        self.offline
    }

    pub fn busy(&self, op: &str) -> bool {
        self.shared.lock().unwrap().busy.contains_key(op)
    }

    /// Runs a closure on the runtime (for work like file analysis).
    pub fn spawn_blocking<F: FnOnce() + Send + 'static>(&self, f: F) {
        if self.offline {
            f();
        } else {
            self.rt.spawn_blocking(f);
        }
    }
}

/// A daemon operation in plain words ("job_run" → "Run job"), for messages.
pub fn op_label(op: &str) -> String {
    let known = match op {
        "connect" => "Connect",
        "disconnect" => "Disconnect",
        "job_run" => "Run job",
        "job_pause" => "Pause job",
        "job_resume" => "Resume job",
        "job_stop" => "Stop job",
        "job_dry_run" => "Fit check",
        "job_outline" => "Outline",
        "file_load" => "Open program",
        "file_reload" => "Reload program",
        "file_save" => "Save program",
        "file_unload" => "Close program",
        "home" => "Home",
        "unlock" => "Unlock",
        "soft_reset" => "Stop now",
        "feed_hold" => "Hold",
        "cycle_start" => "Resume",
        "jog" | "jog_continuous" => "Jog",
        "jog_stop" => "Stop jog",
        "goto" | "goto_zero" | "goto_corner" => "Go to",
        "park" => "Park",
        "zero" | "set_position" => "Set zero",
        "probe" => "Probe",
        "spindle" => "Spindle",
        "coolant" => "Coolant",
        "console_send" => "Send command",
        "macro_run" => "Run macro",
        "settings_set" => "Change firmware setting",
        "config_set" => "Save settings",
        "policy_set" => "Change safety rules",
        "approve" => "Allow agent request",
        "deny" => "Deny agent request",
        "toolchange_step" | "toolchange_continue" => "Tool change",
        "rotary_mode" => "Rotary mode",
        _ => "",
    };
    if !known.is_empty() {
        return known.to_string();
    }
    let words = op.replace('_', " ");
    let mut c = words.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// A daemon error in plain words. The raw text stays in the notice's
/// details; this is what the toast shows.
pub fn humanize(err: &str) -> String {
    // Advice for a machine that nobody can stop from here: shown as it is.
    if err.contains("emergency button") {
        return sentence(err);
    }
    let low = err.to_lowercase();
    let plain = [
        ("connection refused", "Nothing answered at that address. Check the address and that the machine is on."),
        ("timed out", "The controller did not answer in time."),
        ("timeout", "The controller did not answer in time."),
        ("not connected", "The machine is not connected."),
        ("no such file", "The file was not found."),
        ("permission denied", "xsender is not allowed to open it."),
        ("broken pipe", "The connection to the machine dropped."),
        ("device not configured", "The USB device went away. Check the cable."),
        ("resource busy", "Another program is using that port."),
    ];
    if let Some((_, text)) = plain.iter().find(|(k, _)| low.contains(k)) {
        return (*text).to_string();
    }
    // anyhow's "{:#}" joins context and cause with ": "; the outer part is the
    // most readable on its own.
    sentence(err.split(": ").next().unwrap_or(err))
}

/// With a capital letter and a full stop.
fn sentence(text: &str) -> String {
    let mut c = text.trim().chars();
    let mut s: String = c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default();
    if !s.is_empty() && !s.ends_with(['.', '!', '?']) {
        s.push('.');
    }
    s
}

/// What the window does with one daemon event (kept pure so tests can feed events).
pub fn apply_event(s: &mut Shared, e: Event) {
    match e {
        Event::Console { dir, text } => {
            if !text.starts_with('<') {
                s.console.push_back((dir, text));
                while s.console.len() > CONSOLE_MAX {
                    s.console.pop_front();
                }
            }
        }
        Event::Alarm { code, title, .. } => {
            s.cues.push("alarm");
            s.toast(format!("Alarm {code}: {title}"), true)
        }
        Event::Error { code, title, line, .. } => {
            s.cues.push("alarm");
            s.toast(format!("Error {code}: {title}{}", line.map(|l| format!(" (line {l})")).unwrap_or_default()), true)
        }
        Event::Job { state: xsender_core::state::JobState::Completed, .. } => {
            s.cues.push("job_done");
            s.toast_ok("Job finished");
        }
        Event::Job { state: xsender_core::state::JobState::Paused, message: Some(m) } if m.starts_with("tool change") => {
            s.cues.push("tool_change");
            // "Tool change: tool 2 (line 40)", in the card's words: the card
            // says which step comes first.
            s.toast(format!("T{}", m[1..].replacen("insert tool", "tool", 1)), false);
        }
        Event::Probe { ok: true, .. } => s.cues.push("probe_ok"),
        Event::Message { text } => s.toast(text, false),
        Event::Approval { op, summary, state, .. } if state == "pending" => s.toast(format!("Agent asks to {op}: {summary}"), false),
        Event::Connection { state: xsender_core::state::ConnState::Disconnected, message } => {
            let why = message.unwrap_or_default();
            if why != "disconnected by user" {
                s.toast(format!("Connection lost: {why}"), true);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// H75: a passed circuit test, and the calibration jog mark, belong to
    /// one daemon link. When the daemon is lost they are forgotten at once,
    /// also while the window draws no frame (minimised), so a new daemon
    /// never inherits them.
    #[test]
    fn a_lost_daemon_forgets_the_answers_of_its_link() {
        let be = Backend::offline(egui::Context::default());
        {
            let mut s = be.shared.lock().unwrap();
            s.slots.insert("probe_test".into(), json!({ "for": { "round": 1, "interruptions": 1 }, "answer": { "triggered": true } }));
            s.slots.insert("calibrate_jog_answered_at".into(), json!([1, 500]));
            s.slots.insert("recent_files".into(), json!(["a.nc"]));
        }
        be.lost("gone".into());
        let s = be.shared.lock().unwrap();
        assert_eq!(s.slots.get("probe_test"), None, "the circuit test of the lost daemon still counts");
        assert_eq!(s.slots.get("calibrate_jog_answered_at"), None, "the jog mark of the lost daemon is kept");
        assert_eq!(s.slots.get("recent_files"), Some(&json!(["a.nc"])), "a slot not tied to the link is kept");
    }
}
