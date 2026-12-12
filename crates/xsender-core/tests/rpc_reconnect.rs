//! The agent tools' daemon link survives a daemon restart, and never sends a
//! call twice when the link dropped while it ran.

use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;
use xsender_core::rpc::Reconnecting;
use xsender_core::Origin;

/// Every call in these tests must answer within 5 s: a dead link that waits
/// forever is the bug they guard against.
async fn call(c: &Reconnecting, op: &str) -> anyhow::Result<Value> {
    tokio::time::timeout(std::time::Duration::from_secs(5), c.call(op, json!({}))).await.map_err(|_| anyhow::anyhow!("`{op}` hung"))?
}

/// A stand-in daemon on `path`: answers every request with `tag`, except op
/// `hang`, which it receives and then drops the link without answering (the
/// daemon stopping mid-call). Records every op it received.
fn fake_daemon(path: &std::path::Path, tag: &'static str, seen: Arc<Mutex<Vec<String>>>) -> tokio::task::JoinHandle<()> {
    let _ = std::fs::remove_file(path);
    let l = UnixListener::bind(path).unwrap();
    tokio::spawn(async move {
        // One client at a time, handled inline: aborting the task closes it.
        while let Ok((s, _)) = l.accept().await {
            let (r, mut w) = s.into_split();
            let mut lines = BufReader::new(r).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let v: Value = serde_json::from_str(&line).unwrap();
                let op = v["op"].as_str().unwrap_or("").to_string();
                seen.lock().unwrap().push(op.clone());
                if op == "hang" {
                    break;
                }
                let reply = json!({ "id": v["id"], "ok": true, "result": tag });
                if w.write_all(format!("{reply}\n").as_bytes()).await.is_err() {
                    break;
                }
            }
        }
    })
}

#[tokio::test]
async fn agent_link_survives_a_daemon_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("d.sock");
    let seen1 = Arc::new(Mutex::new(vec![]));
    let d1 = fake_daemon(&path, "first", seen1.clone());
    let c = Reconnecting::new(path.clone(), Origin::Agent, None);
    assert_eq!(call(&c, "status").await.unwrap(), json!("first"));

    // The daemon restarts: the old one goes away, a new one takes the socket.
    d1.abort();
    let _ = d1.await;
    let seen2 = Arc::new(Mutex::new(vec![]));
    let _d2 = fake_daemon(&path, "second", seen2.clone());
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert_eq!(call(&c, "status").await.unwrap(), json!("second"), "linked up again by itself");
}

#[tokio::test]
async fn a_call_cut_off_by_the_daemon_is_not_sent_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("d.sock");
    let seen = Arc::new(Mutex::new(vec![]));
    let _d = fake_daemon(&path, "only", seen.clone());
    let c = Reconnecting::new(path.clone(), Origin::Agent, None);
    let e = call(&c, "hang").await.unwrap_err().to_string();
    assert!(e.contains("may or may not have happened") && e.contains("read `status`"), "{e}");
    // The next call links up again and is the only new request.
    assert_eq!(call(&c, "status").await.unwrap(), json!("only"));
    assert_eq!(*seen.lock().unwrap(), vec!["hang".to_string(), "status".to_string()], "`hang` was sent once");
}

/// After the first link, a stopped daemon is not started again: a person may
/// have stopped it on purpose, to free the port or to restart it with other
/// options. Found by code review of the reconnect change.
#[tokio::test]
async fn a_stopped_daemon_is_not_started_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("d.sock");
    // A stand-in program that records that it was started.
    let marker = dir.path().join("started");
    let exe = dir.path().join("fake-xsender");
    std::fs::write(&exe, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
    std::fs::set_permissions(&exe, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    // SAFETY: only daemon.log goes there; no other test reads this variable.
    unsafe { std::env::set_var("XSENDER_HOME", dir.path()) };

    let d = fake_daemon(&path, "first", Arc::new(Mutex::new(vec![])));
    let c = Reconnecting::new(path.clone(), Origin::Agent, Some(exe));
    assert_eq!(call(&c, "status").await.unwrap(), json!("first"));

    // The person stops the daemon.
    d.abort();
    let _ = d.await;
    let _ = std::fs::remove_file(&path);
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    let r = tokio::time::timeout(std::time::Duration::from_secs(10), c.call("status", json!({}))).await.expect("answers at once");
    let e = r.expect_err("no daemon runs").to_string();
    assert!(e.contains("Ask the person to start xsender"), "{e}");
    assert!(!marker.exists(), "the agent started the daemon again by itself");
}
