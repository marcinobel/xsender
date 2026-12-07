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
    pub at: Instant,
}

#[derive(Default)]
pub struct Shared {
    pub status: Option<Value>,
    pub console: VecDeque<(String, String)>,
    pub toasts: Vec<Toast>,
    pub slots: HashMap<String, Value>,
    pub busy: HashMap<String, Instant>,
    pub daemon_error: Option<String>,
    next_toast: u64,
}

impl Shared {
    pub fn toast(&mut self, text: impl Into<String>, error: bool) {
        self.next_toast += 1;
        let id = self.next_toast;
        self.toasts.push(Toast { id, text: text.into(), error, at: Instant::now() });
        if self.toasts.len() > 5 {
            self.toasts.remove(0);
        }
    }
}

#[derive(Clone)]
pub struct Backend {
    rt: Arc<tokio::runtime::Runtime>,
    client: Arc<Mutex<Option<Client>>>,
    pub shared: Arc<Mutex<Shared>>,
    ctx: egui::Context,
}

const CONSOLE_MAX: usize = 2000;

impl Backend {
    pub fn start(ctx: egui::Context) -> Backend {
        let rt = Arc::new(tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("tokio"));
        let b = Backend { rt, client: Arc::new(Mutex::new(None)), shared: Arc::new(Mutex::new(Shared::default())), ctx };
        let me = b.clone();
        b.rt.spawn(async move { me.run().await });
        b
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
            let mut s = self.shared.lock().unwrap();
            match e {
                Event::Console { dir, text } => {
                    if !text.starts_with('<') {
                        s.console.push_back((dir, text));
                        while s.console.len() > CONSOLE_MAX {
                            s.console.pop_front();
                        }
                    }
                }
                Event::Alarm { code, title, .. } => s.toast(format!("Alarm {code}: {title}"), true),
                Event::Error { code, title, line, .. } => {
                    s.toast(format!("Error {code}: {title}{}", line.map(|l| format!(" (line {l})")).unwrap_or_default()), true)
                }
                Event::Message { text } => s.toast(text, false),
                Event::Approval { op, summary, state, .. } if state == "pending" => s.toast(format!("Agent asks to {op}: {summary}"), false),
                _ => {}
            }
            drop(s);
            self.ctx.request_repaint();
        }
    }

    pub fn connected(&self) -> bool {
        self.client.lock().unwrap().is_some()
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
        self.call_then(op, args, None, Some(move |s: &mut Shared, _v: &Value| s.toast(done.clone(), false)));
    }

    pub fn call_then<F: FnOnce(&mut Shared, &Value) + Send + 'static>(&self, op: &str, args: Value, slot: Option<String>, then: Option<F>) {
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

    pub fn busy(&self, op: &str) -> bool {
        self.shared.lock().unwrap().busy.contains_key(op)
    }

    /// Runs a closure on the runtime (for work like file analysis).
    pub fn spawn_blocking<F: FnOnce() + Send + 'static>(&self, f: F) {
        self.rt.spawn_blocking(f);
    }
}
