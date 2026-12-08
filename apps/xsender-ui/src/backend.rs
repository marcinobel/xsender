//! Talks to the xsender daemon. The window never blocks: calls run on a tokio
//! runtime and results land in shared slots that the next frame reads.

use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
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
}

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
    fn notice(&mut self, text: impl Into<String>, kind: &'static str) {
        self.next_toast += 1;
        let id = self.next_toast;
        let t = Toast { id, text: text.into(), error: kind == "error", kind, at: Instant::now() };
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
}

const CONSOLE_MAX: usize = 2000;

impl Backend {
    pub fn start(ctx: egui::Context) -> Backend {
        let rt = Arc::new(tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("tokio"));
        let b = Backend { offline: false, rt, client: Arc::new(Mutex::new(None)), shared: Arc::new(Mutex::new(Shared::default())), ctx };
        let me = b.clone();
        b.rt.spawn(async move { me.run().await });
        b
    }

    /// A backend that talks to nobody: tests set `shared.status` and read `shared.recorded`.
    pub fn offline(ctx: egui::Context) -> Backend {
        let rt = Arc::new(tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio"));
        Backend { offline: true, rt, client: Arc::new(Mutex::new(None)), shared: Arc::new(Mutex::new(Shared::default())), ctx }
    }

    async fn run(self) {
        // The daemon binary sits next to this one.
        let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("xsender"))).unwrap_or_else(|| "xsender".into());
        let client = loop {
            match rpc::connect_or_spawn(&exe, Origin::Ui).await {
                Ok(c) => break c,
                Err(e) => {
                    self.shared.lock().unwrap().daemon_error = Some(format!("{e:#}"));
                    self.ctx.request_repaint();
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
        };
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
        tokio::spawn(async move { me.events().await });
        loop {
            match client.call("status", json!({})).await {
                Ok(v) => {
                    self.shared.lock().unwrap().status = Some(v);
                    self.ctx.request_repaint();
                }
                Err(e) => {
                    self.shared.lock().unwrap().daemon_error = Some(format!("{e:#}"));
                    self.ctx.request_repaint();
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    async fn events(self) {
        let Ok(mut rx) = Client::subscribe(&rpc::socket_path()).await else { return };
        while let Some(e) = rx.recv().await {
            apply_event(&mut self.shared.lock().unwrap(), e);
            self.ctx.request_repaint();
        }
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
                Err(e) => s.toast(format!("{op}: {e:#}"), true),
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
            s.toast(format!("T{}", &m[1..]), false);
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
