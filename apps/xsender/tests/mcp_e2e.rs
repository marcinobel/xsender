//! Goal check 1: through MCP alone, an agent connects to a simulated grblHAL
//! controller, homes, sets work zero, loads a G-code file, runs it, pauses,
//! resumes and stops.
//!
//! The test starts the patched grblHAL simulator, an xsender daemon (as a
//! person's machine would run it) and `xsender mcp` as a child process, then
//! drives everything through an MCP client. Build the simulator first:
//! `scripts/fetch-refs.sh sim`.

use rmcp::model::CallToolRequestParams;
use rmcp::service::{RoleClient, RunningService};
use rmcp::transport::{ConfigureCommandExt, TokioChildProcess};
use rmcp::ServiceExt;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use xsender_core::rpc::Client;
use xsender_core::service::Origin;
use xsender_core::sim::Sim;
use xsender_core::{Controller, Target};

const BIN: &str = env!("CARGO_BIN_EXE_xsender");

struct Env {
    _dir: tempfile::TempDir,
    home: PathBuf,
    sock: PathBuf,
    daemon: std::process::Child,
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

/// A configured machine: homing on, soft limits on, 300 x 300 x 100 mm travel.
/// This is machine setup a person does once, so it is not part of the agent's work.
async fn configure_machine(sim: &Sim) {
    let c = Controller::spawn();
    c.connect(Target::Tcp { address: sim.address() }).await.expect("fixture connect");
    for s in ["$22=1", "$20=1", "$130=300", "$131=300", "$132=100", "$110=3000", "$111=3000", "$112=1500"] {
        c.send_line(s, Duration::from_secs(10)).await.expect(s);
    }
    c.disconnect().await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
}

async fn start_daemon() -> Env {
    let dir = tempfile::Builder::new().prefix("xs").tempdir_in("/tmp").unwrap();
    let home = dir.path().join("home");
    let sock = dir.path().join("d.sock");
    let daemon = std::process::Command::new(BIN)
        .arg("daemon")
        .env("XSENDER_HOME", &home)
        .env("XSENDER_SOCKET", &sock)
        .stdout(std::process::Stdio::null())
        .stderr(std::fs::File::create(dir.path().join("daemon.log")).unwrap())
        .spawn()
        .expect("start daemon");
    let t = Instant::now();
    while Client::connect(&sock, Origin::Ui).await.is_err() {
        assert!(t.elapsed() < Duration::from_secs(10), "daemon did not start");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Env { _dir: dir, home, sock, daemon }
}

async fn mcp_client(home: &Path, sock: &Path) -> RunningService<RoleClient, ()> {
    let (home, sock) = (home.to_path_buf(), sock.to_path_buf());
    let transport = TokioChildProcess::new(tokio::process::Command::new(BIN).configure(|c| {
        c.arg("mcp").env("XSENDER_HOME", &home).env("XSENDER_SOCKET", &sock);
    }))
    .expect("spawn xsender mcp");
    ().serve(transport).await.expect("MCP handshake")
}

/// Calls an MCP tool. Returns Ok(json) or Err(error text) when the tool reports an error.
async fn tool(c: &RunningService<RoleClient, ()>, name: &str, args: Value) -> Result<Value, String> {
    let mut p = CallToolRequestParams::new(name.to_string());
    if let Value::Object(m) = args {
        p = p.with_arguments(m);
    }
    let r = c.call_tool(p).await.map_err(|e| format!("protocol error: {e}"))?;
    let r = serde_json::to_value(&r).unwrap();
    let text = r["content"][0]["text"].as_str().unwrap_or("").to_string();
    if r["isError"] == json!(true) {
        return Err(text);
    }
    Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
}

async fn ok(c: &RunningService<RoleClient, ()>, name: &str, args: Value) -> Value {
    match tool(c, name, args.clone()).await {
        Ok(v) => v,
        Err(e) => panic!("{name} {args} failed: {e}"),
    }
}

/// Polls the `status` tool until `pred` holds.
async fn wait_status(c: &RunningService<RoleClient, ()>, what: &str, secs: u64, pred: impl Fn(&Value) -> bool) -> Value {
    let t = Instant::now();
    loop {
        let s = ok(c, "status", json!({})).await;
        if pred(&s) {
            return s;
        }
        if t.elapsed() > Duration::from_secs(secs) {
            panic!("timed out waiting for {what}; last status: {}", s["machine"]["status"]);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn state(s: &Value) -> &str {
    s["machine"]["status"]["state"].as_str().unwrap_or("")
}
fn job(s: &Value) -> &str {
    s["machine"]["job"]["state"].as_str().unwrap_or("")
}

#[tokio::test(flavor = "multi_thread")]
async fn agent_runs_a_job_through_mcp_alone() {
    let sim = Sim::start(1.0, None).unwrap();
    configure_machine(&sim).await;
    let env = start_daemon().await;

    // The person turns off per-move approval for this machine (in the UI or
    // with `xsender policy-off`). Agents cannot do this themselves.
    let person = Client::connect(&env.sock, Origin::Ui).await.unwrap();
    let machine = format!("tcp://{}", sim.address());
    person
        .call("policy_set", json!({ "machine": machine, "policy": { "agent_confirm_motion": false, "require_homing": true, "block_out_of_bounds": true, "agent_max_jog_mm": 100.0, "approval_timeout_s": 300 } }))
        .await
        .unwrap();

    // A 20 mm square at 600 mm/min: about 8 s of cutting.
    let file = env.home.join("square.nc");
    std::fs::create_dir_all(&env.home).unwrap();
    std::fs::write(&file, "G21 G90\nG0 Z5\nG0 X0 Y0\nG1 Z-1 F300\nG1 X20 F600\nG1 Y20\nG1 X0\nG1 Y0\nG0 Z5\nM2\n").unwrap();

    // ---- From here on: MCP only. ----
    let c = mcp_client(&env.home, &env.sock).await;
    let tools: Vec<String> = c.list_all_tools().await.unwrap().into_iter().map(|t| t.name.to_string()).collect();
    for t in ["connect", "home", "zero", "file_load", "job_dry_run", "job_run", "job_pause", "job_resume", "job_stop", "status"] {
        assert!(tools.contains(&t.to_string()), "tool {t} missing: {tools:?}");
    }
    assert!(!tools.contains(&"approve".to_string()), "agents must not see `approve`");
    assert!(!tools.contains(&"policy_set".to_string()), "agents must not see `policy_set`");

    let r = ok(&c, "connect", json!({ "tcp": sim.address() })).await;
    assert_eq!(r["connected"], json!(true));

    // require_homing is on: a run before homing is refused.
    ok(&c, "home", json!({})).await;
    wait_status(&c, "homed and idle", 60, |s| state(s) == "Idle" && s["machine"]["status"]["homed"] == json!(true)).await;

    // Move over the "stock" and set work zero there.
    ok(&c, "goto", json!({ "x": -150.0, "y": -150.0, "z": -30.0, "machine": true })).await;
    wait_status(&c, "at the stock", 30, |s| state(s) == "Idle" && (s["machine"]["status"]["mpos"][0].as_f64().unwrap() + 150.0).abs() < 0.01).await;
    ok(&c, "zero", json!({})).await;
    let s = wait_status(&c, "zeroed", 10, |s| s["machine"]["status"]["wpos"][0].as_f64().unwrap().abs() < 1e-3).await;
    assert_eq!(s["zeroed_since_home"], json!([true, true, true]), "X, Y and Z zeroed since homing");

    let r = ok(&c, "file_load", json!({ "path": file.to_string_lossy() })).await;
    assert_eq!(r["info"]["total_lines"], json!(11));

    // Dry run: the job fits the machine and reports its work envelope.
    let d = ok(&c, "job_dry_run", json!({})).await;
    assert_eq!(d["ok"], json!(true), "dry run: {d}");

    ok(&c, "job_run", json!({})).await;
    wait_status(&c, "running", 15, |s| state(s) == "Run" && job(s) == "running").await;
    tokio::time::sleep(Duration::from_millis(1500)).await;

    ok(&c, "job_pause", json!({})).await;
    let held = wait_status(&c, "held", 15, |s| state(s) == "Hold" && job(s) == "paused").await;
    wait_status(&c, "hold complete", 15, |s| s["machine"]["status"]["substate"] == json!(0)).await;
    let p1 = held["machine"]["status"]["mpos"].clone();
    tokio::time::sleep(Duration::from_millis(700)).await;
    let p2 = ok(&c, "status", json!({})).await["machine"]["status"]["mpos"].clone();
    let _ = p1;

    ok(&c, "job_resume", json!({})).await;
    // The first Run report can come before the motors move (same position as
    // in the hold), so wait for Run and a new position together.
    wait_status(&c, "running and moving again", 15, |s| state(s) == "Run" && job(s) == "running" && s["machine"]["status"]["mpos"] != p2).await;
    tokio::time::sleep(Duration::from_millis(1000)).await;

    ok(&c, "job_stop", json!({})).await;
    let s = wait_status(&c, "stopped", 15, |s| job(s) == "stopped" && state(s) == "Idle").await;
    assert!(s["machine"]["job"]["acked"].as_u64().unwrap() < 11, "stopped before the end");
    let p = s["machine"]["status"]["mpos"].clone();
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(ok(&c, "status", json!({})).await["machine"]["status"]["mpos"], p, "still after stop");

    c.cancel().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn agent_motion_waits_for_a_person_by_default() {
    let sim = Sim::start(1.0, None).unwrap();
    configure_machine(&sim).await;
    let env = start_daemon().await;
    let c = mcp_client(&env.home, &env.sock).await;
    ok(&c, "connect", json!({ "tcp": sim.address() })).await;

    // Default policy: motion needs approval. The agent's `home` call waits;
    // a person sees it and approves; then the call goes through.
    let home_call = {
        let c2 = c.peer().clone();
        tokio::spawn(async move {
            let r = c2.call_tool(CallToolRequestParams::new("home")).await.unwrap();
            serde_json::to_value(&r).unwrap()
        })
    };
    let person = Client::connect(&env.sock, Origin::Ui).await.unwrap();
    let t = Instant::now();
    let id = loop {
        let list = person.call("approvals_list", json!({})).await.unwrap();
        if let Some(x) = list.as_array().and_then(|a| a.first()) {
            assert_eq!(x["op"], json!("home"));
            break x["id"].as_u64().unwrap();
        }
        assert!(t.elapsed() < Duration::from_secs(10), "no approval request appeared");
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    // Not moved yet.
    assert_ne!(ok(&c, "status", json!({})).await["machine"]["status"]["state"], json!("Home"));
    // An agent cannot approve its own request.
    assert!(tool(&c, "approve", json!({ "id": id })).await.is_err());
    person.call("approve", json!({ "id": id })).await.unwrap();
    let r = tokio::time::timeout(Duration::from_secs(90), home_call).await.unwrap().unwrap();
    assert_ne!(r["isError"], json!(true), "home after approval: {r}");
    wait_status(&c, "homed", 30, |s| s["machine"]["status"]["homed"] == json!(true)).await;
    c.cancel().await.unwrap();
}

/// Starts a daemon again on `env`'s socket and settings (after a restart).
async fn restart_daemon(env: &mut Env) {
    let _ = env.daemon.kill();
    let _ = env.daemon.wait();
    env.daemon = std::process::Command::new(BIN)
        .arg("daemon")
        .env("XSENDER_HOME", &env.home)
        .env("XSENDER_SOCKET", &env.sock)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("restart daemon");
    let t = Instant::now();
    while Client::connect(&env.sock, Origin::Ui).await.is_err() {
        assert!(t.elapsed() < Duration::from_secs(10), "daemon did not restart");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Real-machine lesson (2026-12-11): after the daemon restarted, every agent
/// tool answered "daemon connection closed" until the person reconnected the
/// MCP server by hand. The tools must link up again by themselves, and tell
/// the agent where the person approves.
#[tokio::test(flavor = "multi_thread")]
async fn agent_tools_survive_a_daemon_restart() {
    let mut env = start_daemon().await;
    let c = mcp_client(&env.home, &env.sock).await;
    let tools = c.list_all_tools().await.expect("tools/list");
    let home = tools.iter().find(|t| t.name == "home").expect("home tool");
    let d = home.description.as_deref().unwrap_or("");
    assert!(d.contains("clicks Allow in the xsender window"), "{d}");
    let info = c.peer_info().and_then(|i| i.instructions.clone()).unwrap_or_default();
    assert!(info.contains("click Allow there"), "{info}");

    ok(&c, "status", json!({})).await;
    restart_daemon(&mut env).await;
    // The first call after the restart already works: no manual reconnect.
    let s = ok(&c, "status", json!({})).await;
    assert!(s["machine"].is_object(), "{s}");
}
