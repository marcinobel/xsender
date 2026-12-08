//! Daemon behaviour a person relies on between sessions.

use serde_json::json;
use std::time::{Duration, Instant};
use xsender_core::rpc::Client;
use xsender_core::service::Origin;
use xsender_core::sim::Sim;

const BIN: &str = env!("CARGO_BIN_EXE_xsender");

#[tokio::test]
async fn daemon_reconnects_to_last_machine_on_start() {
    let sim = Sim::start(1.0, None).unwrap();
    let dir = tempfile::Builder::new().prefix("xs").tempdir_in("/tmp").unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("config.toml"), format!("auto_reconnect = true\n\n[last_target]\nkind = \"tcp\"\naddress = \"{}\"\n", sim.address())).unwrap();
    let sock = dir.path().join("d.sock");
    let mut daemon = std::process::Command::new(BIN)
        .arg("daemon")
        .env("XSENDER_HOME", &home)
        .env("XSENDER_SOCKET", &sock)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let t = Instant::now();
    let c = loop {
        if let Ok(c) = Client::connect(&sock, Origin::Ui).await {
            break c;
        }
        assert!(t.elapsed() < Duration::from_secs(10), "daemon did not start");
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    // Nobody asked it to connect: the saved setting does.
    let mut last = json!(null);
    while t.elapsed() < Duration::from_secs(15) {
        last = c.call("status", json!({})).await.unwrap();
        if last["machine"]["connection"]["state"] == json!("connected") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let _ = daemon.kill();
    let _ = daemon.wait();
    assert_eq!(last["machine"]["connection"]["state"], json!("connected"), "{}", last["machine"]["connection"]);
    assert_eq!(last["machine"]["connection"]["target"]["address"], json!(sim.address()));
}

/// Headless start with flags, and several clients sharing one machine.
#[tokio::test]
async fn headless_flags_and_clients_share_one_machine() {
    let sim = Sim::start(1.0, None).unwrap();
    let dir = tempfile::Builder::new().prefix("xs").tempdir_in("/tmp").unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let sock = dir.path().join("own.sock");
    let mut daemon = std::process::Command::new(BIN)
        .args(["daemon", "--socket"])
        .arg(&sock)
        .args(["--connect", &format!("tcp://{}", sim.address()), "--firmware", "grblhal"])
        .env("XSENDER_HOME", &home)
        .env_remove("XSENDER_SOCKET")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let t = Instant::now();
    let ui = loop {
        if let Ok(c) = Client::connect(&sock, Origin::Ui).await {
            break c;
        }
        assert!(t.elapsed() < Duration::from_secs(10), "daemon did not start on --socket");
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let cli = Client::connect(&sock, Origin::Cli).await.unwrap();
    let mut events = Client::subscribe(&sock).await.unwrap();
    while t.elapsed() < Duration::from_secs(15) {
        if ui.call("status", json!({})).await.unwrap()["machine"]["connection"]["state"] == json!("connected") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(ui.call("config_get", json!({})).await.unwrap()["fallback_firmware"], json!("grbl_hal"));
    // One client acts; the other client and the event stream see it.
    cli.call("console_send", json!({ "line": "G10 L20 P1 X12.5" })).await.unwrap();
    cli.call("console_send", json!({ "line": "$#" })).await.unwrap();
    let st = ui.call("status", json!({})).await.unwrap();
    assert_eq!(st["machine"]["offsets"]["G54"][0], json!(-12.5), "{}", st["machine"]["offsets"]);
    let seen = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(e) = events.recv().await {
            if let xsender_core::Event::Console { text, .. } = e {
                if text.contains("G10 L20 P1 X12.5") {
                    return true;
                }
            }
        }
        false
    })
    .await
    .unwrap_or(false);
    assert!(seen, "the event stream shows the other client's command");
    let _ = daemon.kill();
    let _ = daemon.wait();
}
