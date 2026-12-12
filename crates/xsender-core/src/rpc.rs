//! Local daemon protocol: JSON lines over a Unix socket.
//!
//! One daemon owns the machine connection. The CLI, the MCP server and the UI are
//! clients, so a person and an agent see and drive the same machine at once.
//!
//! Request:  `{"id":1,"op":"status","args":{},"origin":"cli"}`
//! Response: `{"id":1,"ok":true,"result":{...}}` or `{"id":1,"ok":false,"error":"..."}`
//! `{"id":2,"op":"__subscribe"}` turns the connection into an event stream:
//! `{"event":{...}}` per controller event.
//! `{"id":3,"op":"__catalog"}` returns the operation catalogue.

use crate::controller::Event;
use crate::service::{catalog, Origin, Service};
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{mpsc, oneshot};

pub fn socket_path() -> PathBuf {
    if let Ok(p) = std::env::var("XSENDER_SOCKET") {
        return PathBuf::from(p);
    }
    crate::config::home_dir().join("xsender.sock")
}

#[derive(Debug, Serialize, Deserialize)]
struct Request {
    id: u64,
    op: String,
    #[serde(default)]
    args: Value,
    #[serde(default = "default_origin")]
    origin: Origin,
}

fn default_origin() -> Origin {
    Origin::Cli
}

/// Serves `svc` on the socket until the process ends.
pub async fn serve(svc: Service, path: &Path) -> Result<()> {
    if path.exists() {
        if UnixStream::connect(path).await.is_ok() {
            bail!("another xsender daemon is already running on {}", path.display());
        }
        std::fs::remove_file(path).ok();
    }
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let listener = UnixListener::bind(path).with_context(|| format!("bind {}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).ok();
    }
    loop {
        let (stream, _) = listener.accept().await?;
        let svc = svc.clone();
        tokio::spawn(async move {
            let _ = handle(svc, stream).await;
        });
    }
}

async fn handle(svc: Service, stream: UnixStream) -> Result<()> {
    let (r, mut w) = stream.into_split();
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    let writer = tokio::spawn(async move {
        while let Some(line) = rx.recv().await {
            if w.write_all(line.as_bytes()).await.is_err() || w.write_all(b"\n").await.is_err() {
                break;
            }
        }
    });
    let mut lines = BufReader::new(r).lines();
    while let Some(line) = lines.next_line().await? {
        let req: Request = match serde_json::from_str(&line) {
            Ok(r) => r,
            Err(e) => {
                let _ = tx.send(json!({ "id": 0, "ok": false, "error": format!("bad request: {e}") }).to_string());
                continue;
            }
        };
        match req.op.as_str() {
            "__subscribe" => {
                let mut ev = svc.controller().subscribe();
                let tx2 = tx.clone();
                let _ = tx.send(json!({ "id": req.id, "ok": true, "result": "subscribed" }).to_string());
                tokio::spawn(async move {
                    loop {
                        match ev.recv().await {
                            Ok(e) => {
                                if tx2.send(json!({ "event": e }).to_string()).is_err() {
                                    break;
                                }
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(_) => break,
                        }
                    }
                });
            }
            "__catalog" => {
                let _ = tx.send(json!({ "id": req.id, "ok": true, "result": catalog() }).to_string());
            }
            _ => {
                let svc = svc.clone();
                let tx = tx.clone();
                tokio::spawn(async move {
                    let r = svc.call(&req.op, req.args, req.origin).await;
                    let msg = match r {
                        Ok(v) => json!({ "id": req.id, "ok": true, "result": v }),
                        Err(e) => json!({ "id": req.id, "ok": false, "error": format!("{e:#}") }),
                    };
                    let _ = tx.send(msg.to_string());
                });
            }
        }
    }
    drop(tx);
    let _ = writer.await;
    Ok(())
}

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value>>>>>;

/// A daemon client. Cheap to clone; calls may run concurrently.
#[derive(Clone)]
pub struct Client {
    tx: mpsc::UnboundedSender<String>,
    pending: Pending,
    next: Arc<AtomicU64>,
    origin: Origin,
    /// False once the daemon closed the connection.
    alive: Arc<std::sync::atomic::AtomicBool>,
}

impl Client {
    pub async fn connect(path: &Path, origin: Origin) -> Result<Client> {
        let s = UnixStream::connect(path).await.with_context(|| format!("connect to xsender daemon at {}", path.display()))?;
        let (r, mut w) = s.into_split();
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        tokio::spawn(async move {
            while let Some(l) = rx.recv().await {
                if w.write_all(l.as_bytes()).await.is_err() || w.write_all(b"\n").await.is_err() {
                    break;
                }
            }
        });
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let p2 = pending.clone();
        let alive = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let alive2 = alive.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(r).lines();
            while let Ok(Some(l)) = lines.next_line().await {
                let Ok(v) = serde_json::from_str::<Value>(&l) else { continue };
                let Some(id) = v.get("id").and_then(|x| x.as_u64()) else { continue };
                if let Some(tx) = p2.lock().unwrap().remove(&id) {
                    let r = if v.get("ok") == Some(&json!(true)) {
                        Ok(v.get("result").cloned().unwrap_or(Value::Null))
                    } else {
                        Err(anyhow!("{}", v.get("error").and_then(|e| e.as_str()).unwrap_or("unknown error")))
                    };
                    let _ = tx.send(r);
                }
            }
            // Daemon gone: fail everything still waiting.
            alive2.store(false, Ordering::SeqCst);
            for (_, tx) in p2.lock().unwrap().drain() {
                let _ = tx.send(Err(anyhow!("xsender daemon closed the connection")));
            }
        });
        Ok(Client { tx, pending, next: Arc::new(AtomicU64::new(1)), origin, alive })
    }

    /// False once the daemon closed this connection (it stopped or restarted).
    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst) && !self.tx.is_closed()
    }

    pub async fn call(&self, op: &str, args: Value) -> Result<Value> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(id, tx);
        // A link that already dropped would never answer: fail now instead of
        // waiting forever (the reader set `alive` before failing the waiters).
        if !self.alive.load(Ordering::SeqCst) {
            self.pending.lock().unwrap().remove(&id);
            bail!("daemon connection closed");
        }
        let req = json!({ "id": id, "op": op, "args": args, "origin": self.origin });
        self.tx.send(req.to_string()).map_err(|_| anyhow!("daemon connection closed"))?;
        rx.await.map_err(|_| anyhow!("daemon connection closed"))?
    }

    /// Opens a separate connection that yields controller events.
    pub async fn subscribe(path: &Path) -> Result<mpsc::UnboundedReceiver<Event>> {
        let s = UnixStream::connect(path).await?;
        let (r, mut w) = s.into_split();
        w.write_all(b"{\"id\":1,\"op\":\"__subscribe\"}\n").await?;
        let (tx, rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            let _keep = w;
            let mut lines = BufReader::new(r).lines();
            while let Ok(Some(l)) = lines.next_line().await {
                if let Ok(v) = serde_json::from_str::<Value>(&l) {
                    if let Some(e) = v.get("event") {
                        if let Ok(e) = serde_json::from_value::<Event>(e.clone()) {
                            if tx.send(e).is_err() {
                                break;
                            }
                        }
                    }
                }
            }
        });
        Ok(rx)
    }
}

/// A daemon client that survives a daemon restart: before each call it checks
/// the link and connects again when the daemon went away. A call that was
/// already sent when the link dropped is not sent again: it may have run (a
/// move, a setting), so the caller is told to read the state first.
pub struct Reconnecting {
    path: std::path::PathBuf,
    origin: Origin,
    /// Start this program's daemon when none runs – on the first link only.
    /// After that a person may have stopped the daemon on purpose (to free
    /// the port, or to restart it with other options): starting it again
    /// would take the machine back behind their back.
    spawn: Option<std::path::PathBuf>,
    cur: tokio::sync::Mutex<Option<Client>>,
}

impl Reconnecting {
    pub fn new(path: std::path::PathBuf, origin: Origin, spawn: Option<std::path::PathBuf>) -> Reconnecting {
        Reconnecting { path, origin, spawn, cur: tokio::sync::Mutex::new(None) }
    }

    /// The live client, connecting (again) when there is none.
    pub async fn client(&self) -> Result<Client> {
        let mut cur = self.cur.lock().await;
        if let Some(c) = cur.as_ref().filter(|c| c.is_alive()) {
            return Ok(c.clone());
        }
        let c = match (&self.spawn, cur.is_none()) {
            (Some(exe), true) => connect_or_spawn_at(&self.path, exe, self.origin).await?,
            (_, first) => Client::connect(&self.path, self.origin).await.map_err(|e| {
                if first {
                    e
                } else {
                    anyhow!("the xsender daemon is not running (it was stopped or restarted). Ask the person to start xsender again; the next call links up by itself. ({e})")
                }
            })?,
        };
        *cur = Some(c.clone());
        Ok(c)
    }

    pub async fn call(&self, op: &str, args: Value) -> Result<Value> {
        let c = self.client().await?;
        match c.call(op, args).await {
            Err(e) if !c.is_alive() => Err(anyhow!(
                "the link to the xsender daemon dropped while `{op}` was running, so it may or may not have happened; \
                 read `status` before trying again (the next call links up again): {e:#}"
            )),
            r => r,
        }
    }
}

/// Connects to the daemon, starting `exe daemon` in the background if none runs.
pub async fn connect_or_spawn(exe: &Path, origin: Origin) -> Result<Client> {
    connect_or_spawn_at(&socket_path(), exe, origin).await
}

async fn connect_or_spawn_at(path: &Path, exe: &Path, origin: Origin) -> Result<Client> {
    let path = path.to_path_buf();
    if let Ok(c) = Client::connect(&path, origin).await {
        return Ok(c);
    }
    let log = crate::config::home_dir().join("daemon.log");
    std::fs::create_dir_all(crate::config::home_dir()).ok();
    let out = std::fs::OpenOptions::new().create(true).append(true).open(&log)?;
    std::process::Command::new(exe)
        .arg("daemon")
        .stdin(std::process::Stdio::null())
        .stdout(out.try_clone()?)
        .stderr(out)
        .spawn()
        .context("start xsender daemon")?;
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        if let Ok(c) = Client::connect(&path, origin).await {
            return Ok(c);
        }
    }
    bail!("xsender daemon did not start; see {}", log.display())
}
