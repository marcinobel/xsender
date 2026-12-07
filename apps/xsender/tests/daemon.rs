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
