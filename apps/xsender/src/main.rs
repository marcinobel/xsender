//! `xsender` – command line, daemon and MCP server for Grbl/grblHAL CNC machines.
//!
//! Every operation in the catalogue is a command:
//!
//! ```sh
//! xsender connect tcp=127.0.0.1:23            # key=value arguments (values parsed as JSON when they can be)
//! xsender jog x=-10 feed=1000
//! xsender call job_run '{"start_line": 120}'  # raw JSON arguments
//! xsender ops                                  # list operations with their argument schemas
//! xsender mcp                                  # MCP server on stdio, for AI agents
//! ```

mod mcp;

use anyhow::{anyhow, bail, Context, Result};
use clap::{Parser, Subcommand};
use serde_json::{json, Map, Value};
use std::io::{BufRead, Write};
use xsender_core::rpc::{self, Client};
use xsender_core::service::{catalog, is_stop, Origin, Service};
use xsender_core::Controller;

#[derive(Parser)]
#[command(name = "xsender", version, about = "CNC sender for Grbl/grblHAL – CLI, daemon and MCP server", long_about = None)]
struct Cli {
    /// Print compact JSON (one line) instead of pretty JSON.
    #[arg(long, global = true)]
    compact: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run the daemon in the foreground (owns the machine connection). It has
    /// no window: the desktop app, the CLI and MCP agents all talk to it at
    /// the same time and see the same machine.
    Daemon {
        /// Socket to listen on (default: $XSENDER_SOCKET or ~/.xsender/xsender.sock).
        #[arg(long)]
        socket: Option<std::path::PathBuf>,
        /// Connect at start: host:port (or tcp://host:port), or a serial port with an optional @baud.
        #[arg(long)]
        connect: Option<String>,
        /// Firmware to assume when the board does not say: grbl or grblhal.
        #[arg(long)]
        firmware: Option<String>,
    },
    /// Run the MCP server on stdio (for Claude Code and other agents).
    Mcp,
    /// List operations. With a name, show its argument schema.
    Ops { name: Option<String> },
    /// Call an operation with JSON arguments.
    Call { op: String, args: Option<String> },
    /// Show requests from agents that wait for a person.
    Approvals,
    /// Approve an agent request (asks for confirmation on the terminal).
    Approve { id: u64 },
    /// Deny an agent request.
    Deny { id: u64 },
    /// Print controller events as JSON lines until interrupted.
    Watch,
    /// Start the grblHAL simulator (for trying xsender without a machine).
    Sim {
        /// TCP port.
        #[arg(long, default_value_t = 23000)]
        port: u16,
        /// Touch plate block for probing: xmin,xmax,ymin,ymax,ztop (machine mm).
        #[arg(long)]
        probe: Option<String>,
    },
    /// Turn agent motion approval off for the connected machine (asks first).
    PolicyOff,
    /// Turn agent motion approval back on for the connected machine.
    PolicyOn,
    /// Any catalogue operation: `xsender <op> key=value ...`
    #[command(external_subcommand)]
    Op(Vec<String>),
}

/// `host:port`, `tcp://host:port` or `/dev/ttyX[@baud]` → connect arguments.
fn connect_args(t: &str) -> Value {
    if let Some(a) = t.strip_prefix("tcp://") {
        return json!({ "tcp": a });
    }
    let looks_serial = t.starts_with('/') || t.to_uppercase().starts_with("COM");
    if !looks_serial && t.contains(':') {
        return json!({ "tcp": t });
    }
    match t.split_once('@') {
        Some((p, b)) => json!({ "port": p, "baud": b.parse::<u32>().unwrap_or(115200) }),
        None => json!({ "port": t }),
    }
}

fn print(v: &Value, compact: bool) {
    if compact {
        println!("{v}");
    } else {
        println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
    }
}

/// Parses `key=value` pairs; values are JSON when possible, otherwise strings.
/// Dotted keys build objects: `policy.agent_confirm_motion=false`.
fn kv_args(items: &[String]) -> Result<Value> {
    let mut m = Map::new();
    for it in items {
        let (k, v) = it.split_once('=').ok_or_else(|| anyhow!("argument `{it}` is not key=value"))?;
        let val: Value = serde_json::from_str(v).unwrap_or_else(|_| Value::String(v.to_string()));
        let mut parts = k.split('.').peekable();
        let mut cur = &mut m;
        while let Some(p) = parts.next() {
            if parts.peek().is_none() {
                cur.insert(p.to_string(), val.clone());
            } else {
                cur = cur.entry(p.to_string()).or_insert_with(|| json!({})).as_object_mut().ok_or_else(|| anyhow!("`{k}` mixes a value and an object"))?;
            }
        }
    }
    Ok(Value::Object(m))
}

fn confirm(question: &str) -> Result<bool> {
    // Read from the terminal itself, not stdin, so a script or agent cannot answer.
    let tty = std::fs::OpenOptions::new().read(true).write(true).open("/dev/tty").context("approval needs an interactive terminal (no /dev/tty)")?;
    let mut w = tty.try_clone()?;
    write!(w, "{question} [y/N] ")?;
    w.flush()?;
    let mut line = String::new();
    std::io::BufReader::new(tty).read_line(&mut line)?;
    Ok(matches!(line.trim(), "y" | "Y" | "yes"))
}

async fn client(origin: Origin) -> Result<Client> {
    let exe = std::env::current_exe()?;
    rpc::connect_or_spawn(&exe, origin).await
}

/// The client for one operation. A stop starts no daemon: a new one has no link
/// to the machine, so its answer would mean nothing.
async fn client_for(op: &str) -> Result<Client> {
    if !is_stop(op) {
        return client(Origin::Cli).await;
    }
    Client::connect(&rpc::socket_path(), Origin::Cli).await.context("xsender is not running, so nothing was sent to the machine; if it moves or its spindle turns, use its emergency button")
}

/// Whether the starter of this process told it to ignore the hang-up signal, as
/// `nohup` does. A handler of ours would undo that.
fn hangup_is_ignored() -> bool {
    const SIG_IGN: usize = 1;
    unsafe extern "C" {
        fn signal(signum: i32, handler: usize) -> usize;
    }
    let hup = tokio::signal::unix::SignalKind::hangup().as_raw_value();
    // SAFETY: `signal` is the C library's own, with its real signature (a handler
    // is a pointer). Both calls only read and put back how this one signal is
    // handled, before any handler of ours is set.
    unsafe {
        let before = signal(hup, SIG_IGN);
        if before != SIG_IGN {
            signal(hup, before);
        }
        before == SIG_IGN
    }
}

/// Waits until somebody asks this process to end: Ctrl+C, a normal `kill`, or a
/// terminal that closes.
async fn asked_to_end(mind_hangup: bool) -> Result<()> {
    use tokio::signal::unix::{signal, SignalKind};
    let mut term = signal(SignalKind::terminate())?;
    let mut hup = if mind_hangup { Some(signal(SignalKind::hangup())?) } else { None };
    tokio::select! {
        r = tokio::signal::ctrl_c() => r?,
        _ = term.recv() => {}
        _ = async { match &mut hup { Some(h) => h.recv().await, None => std::future::pending().await } } => {}
    }
    Ok(())
}

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

async fn run() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Daemon { socket, connect, firmware } => {
            tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::from_default_env()).with_writer(std::io::stderr).init();
            let mind_hangup = !hangup_is_ignored();
            let svc = Service::new(Controller::spawn());
            let path = socket.unwrap_or_else(rpc::socket_path);
            eprintln!("xsender daemon listening on {}", path.display());
            if let Some(f) = firmware {
                let v = match f.to_lowercase().replace(['-', '_'], "").as_str() {
                    "grbl" => "grbl",
                    "grblhal" => "grbl_hal",
                    other => bail!("unknown firmware `{other}` (use grbl or grblhal)"),
                };
                svc.call("config_set", json!({ "patch": { "fallback_firmware": v } }), Origin::Cli).await?;
            }
            let cfg = svc.config();
            if let Some(t) = connect {
                let args = connect_args(&t);
                let s2 = svc.clone();
                tokio::spawn(async move {
                    if let Err(e) = s2.call("connect", args, Origin::Cli).await {
                        eprintln!("connect failed: {e:#}");
                    }
                });
            } else if cfg.auto_reconnect && cfg.last_target.is_some() {
                // Reconnect to the last machine if asked to.
                let s2 = svc.clone();
                tokio::spawn(async move {
                    let _ = s2.call("connect", json!({}), Origin::Cli).await;
                });
            }
            // Clients are served until the machine is at rest, so a stop from
            // the window still gets through.
            let served = tokio::select! {
                r = rpc::serve(svc.clone(), &path) => r,
                r = async {
                    asked_to_end(mind_hangup).await?;
                    // `eprintln!` panics when the terminal is gone, and then the
                    // machine would run on. The message may get lost, the stop not.
                    let _ = writeln!(std::io::stderr(), "xsender ends; a machine that moves is stopped first");
                    svc.controller().disconnect().await
                } => {
                    let _ = std::fs::remove_file(&path);
                    return r;
                }
            };
            // The socket failed, so no stop can come in any more.
            svc.controller().disconnect().await?;
            served
        }
        Cmd::Mcp => {
            let exe = std::env::current_exe()?;
            mcp::run(rpc::Reconnecting::new(rpc::socket_path(), Origin::Agent, Some(exe))).await
        }
        Cmd::Ops { name } => {
            let ops = catalog();
            match name {
                Some(n) => {
                    let o = ops.iter().find(|o| o.name == n).ok_or_else(|| anyhow!("no operation `{n}`"))?;
                    print(&json!(o), cli.compact);
                }
                None => {
                    for o in &ops {
                        let risk = format!("{:?}", o.risk).to_lowercase();
                        println!("{:<26} {:<9} {}", o.name, risk, o.summary);
                    }
                }
            }
            Ok(())
        }
        Cmd::Call { op, args } => {
            let a: Value = match args {
                Some(s) => serde_json::from_str(&s).context("arguments must be JSON")?,
                None => json!({}),
            };
            refuse_reserved(&op)?;
            let c = client_for(&op).await?;
            print(&c.call(&op, a).await?, cli.compact);
            Ok(())
        }
        Cmd::Approvals => {
            let c = client(Origin::Cli).await?;
            print(&c.call("approvals_list", json!({})).await?, cli.compact);
            Ok(())
        }
        Cmd::Approve { id } => {
            let c = client(Origin::Cli).await?;
            let list = c.call("approvals_list", json!({})).await?;
            let item = list.as_array().and_then(|a| a.iter().find(|x| x["id"] == json!(id)).cloned()).ok_or_else(|| anyhow!("no pending request {id}"))?;
            let q = format!("Approve agent request {id}: {}?", item["summary"].as_str().unwrap_or(""));
            if !confirm(&q)? {
                bail!("not approved");
            }
            print(&c.call("approve", json!({ "id": id })).await?, cli.compact);
            Ok(())
        }
        Cmd::Deny { id } => {
            let c = client(Origin::Cli).await?;
            print(&c.call("deny", json!({ "id": id })).await?, cli.compact);
            Ok(())
        }
        Cmd::Watch => {
            let _ = client(Origin::Cli).await?;
            let mut rx = Client::subscribe(&rpc::socket_path()).await?;
            while let Some(e) = rx.recv().await {
                println!("{}", serde_json::to_string(&e)?);
            }
            Ok(())
        }
        Cmd::Sim { port, probe } => {
            let bin = xsender_core::sim::Sim::binary().ok_or_else(|| anyhow!("simulator not built: run scripts/fetch-refs.sh sim (or set XSENDER_SIM)"))?;
            let dir = xsender_core::config::home_dir().join("sim");
            std::fs::create_dir_all(&dir)?;
            eprintln!("grblHAL simulator on 127.0.0.1:{port} – connect with: xsender connect tcp=127.0.0.1:{port}");
            let mut cmd = std::process::Command::new(bin);
            cmd.args(["-n", "-p", &port.to_string(), "-t", "1", "-s", "/dev/null", "-b", "/dev/null", "-e"]).arg(dir.join("EEPROM.DAT")).current_dir(&dir);
            if let Some(p) = probe {
                cmd.env("XSENDER_SIM_PROBE", p);
            }
            let status = cmd.status()?;
            if !status.success() {
                bail!("simulator exited with {status}");
            }
            Ok(())
        }
        Cmd::PolicyOff | Cmd::PolicyOn => {
            let off = matches!(cli.cmd, Cmd::PolicyOff);
            let c = client(Origin::Cli).await?;
            let cur = c.call("policy_get", json!({})).await?;
            let machine = cur["machine"].as_str().unwrap_or("").to_string();
            if machine.is_empty() {
                bail!("connect to a machine first");
            }
            if off && !confirm(&format!("Let agents move {machine} without asking you each time?"))? {
                bail!("unchanged");
            }
            let mut p = cur["policy"].clone();
            p["agent_confirm_motion"] = json!(!off);
            print(&c.call("policy_set", json!({ "machine": machine, "policy": p })).await?, cli.compact);
            Ok(())
        }
        Cmd::Op(items) => {
            let (op, rest) = items.split_first().ok_or_else(|| anyhow!("missing operation"))?;
            let op = op.replace('-', "_");
            if !catalog().iter().any(|o| o.name == op) {
                bail!("unknown command `{op}`; see `xsender ops`");
            }
            refuse_reserved(&op)?;
            let a = kv_args(rest)?;
            let c = client_for(&op).await?;
            print(&c.call(&op, a).await?, cli.compact);
            Ok(())
        }
    }
}

/// `approve` goes through the terminal prompt; do not allow it by other paths.
fn refuse_reserved(op: &str) -> Result<()> {
    if op == "approve" {
        bail!("use `xsender approve <id>`, which asks you on the terminal");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connect_targets() {
        assert_eq!(connect_args("tcp://10.0.0.5:23"), json!({ "tcp": "10.0.0.5:23" }));
        assert_eq!(connect_args("router.local:23"), json!({ "tcp": "router.local:23" }));
        assert_eq!(connect_args("/dev/ttyUSB0@250000"), json!({ "port": "/dev/ttyUSB0", "baud": 250000 }));
        assert_eq!(connect_args("COM3"), json!({ "port": "COM3" }));
    }

    #[test]
    fn kv() {
        let v = kv_args(&["x=-10".into(), "feed=1000".into(), "tcp=127.0.0.1:23".into(), "policy.agent_confirm_motion=false".into()]).unwrap();
        assert_eq!(v["x"], json!(-10));
        assert_eq!(v["tcp"], json!("127.0.0.1:23"));
        assert_eq!(v["policy"]["agent_confirm_motion"], json!(false));
    }
}
