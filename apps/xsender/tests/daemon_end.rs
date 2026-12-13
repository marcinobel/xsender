//! Hazards H61 and H62 on the real program: the end of xsender, and stop commands with
//! no xsender running.
#[path = "../../../crates/xsender-core/tests/common/fake_grbl11.rs"]
#[allow(dead_code)]
mod fake_grbl11;
use fake_grbl11::Board;
use serde_json::json;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};
use xsender_core::rpc::Client;
use xsender_core::Origin;

const BIN: &str = env!("CARGO_BIN_EXE_xsender");
const T: Duration = Duration::from_secs(20);

fn tmp() -> tempfile::TempDir {
    tempfile::Builder::new().prefix("xs").tempdir_in("/tmp").unwrap()
}
/// The program, ended with the test, also when a check fails.
struct Program(Child);
impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn start(c: &mut Command, dir: &Path, stderr: Stdio) -> Program {
    Program(c.env("XSENDER_HOME", dir).env("XSENDER_SOCKET", dir.join("d.sock")).stdout(Stdio::null()).stderr(stderr).spawn().unwrap())
}
fn quiet(c: &mut Command, dir: &Path) -> Program {
    start(c, dir, Stdio::null())
}
/// A client of the daemon that just started, connected to the board.
async fn linked(dir: &Path, b: &Board) -> Client {
    let t = Instant::now();
    let c = loop {
        if let Ok(c) = Client::connect(&dir.join("d.sock"), Origin::Cli).await {
            break c;
        }
        assert!(t.elapsed() < T, "daemon did not start");
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    c.call("connect", json!({ "tcp": b.address })).await.unwrap();
    c
}
async fn cut_a_part(c: &Client, b: &Board) {
    c.call("file_load_text", json!({ "name": "n.nc", "gcode": "G21 G90\nM3 S8000\nG1 X20 F600\n" })).await.unwrap();
    c.call("job_run", json!({ "force": true })).await.unwrap();
    b.until("cutting", |i| i.state == "Run").await;
}
fn signal(d: &Program, sig: &str) {
    assert!(Command::new("kill").args([sig, &d.0.id().to_string()]).status().unwrap().success());
}
/// Waits for the end of the program without blocking the fake board.
async fn ended(d: &mut Program) -> bool {
    let t = Instant::now();
    while t.elapsed() < T {
        if d.0.try_wait().unwrap().is_some() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    false
}
fn stop_bytes(b: &Board) -> Vec<String> {
    let mut v: Vec<String> = b.rx().into_iter().filter(|l| l == "!" || l == "^X").collect();
    v.dedup();
    v
}

async fn ends_with(sig: &str) {
    ends_with_stderr(sig, false).await
}
/// With `dead_terminal` nobody can read the messages of the program any more.
async fn ends_with_stderr(sig: &str, dead_terminal: bool) {
    let dir = tmp();
    let b = Board::start().await;
    let mut d = start(Command::new(BIN).arg("daemon"), dir.path(), if dead_terminal { Stdio::piped() } else { Stdio::null() });
    let c = linked(dir.path(), &b).await;
    cut_a_part(&c, &b).await;
    drop(d.0.stderr.take());
    signal(&d, sig);
    assert!(ended(&mut d).await, "xsender did not end after {sig}");
    let spindle = b.i.lock().unwrap().spindle;
    assert_eq!((b.state().as_str(), spindle, stop_bytes(&b)), ("Idle", false, vec!["!".to_string(), "^X".into()]), "after {sig}");
    assert!(!dir.path().join("d.sock").exists(), "the socket file is gone");
}

#[tokio::test]
async fn ctrl_c_stops_the_machine_first() {
    ends_with("-INT").await
}
#[tokio::test]
async fn the_end_signal_stops_the_machine_first() {
    ends_with("-TERM").await
}
#[tokio::test]
async fn a_closed_terminal_stops_the_machine_first() {
    ends_with("-HUP").await
}

/// The message about the end cannot be written then; the stop comes first.
#[tokio::test]
async fn a_terminal_that_is_gone_does_not_keep_the_stop_away() {
    ends_with_stderr("-HUP", true).await;
    ends_with_stderr("-INT", true).await;
}

#[tokio::test]
async fn stop_now_still_works_while_xsender_ends() {
    let dir = tmp();
    let b = Board::start().await;
    let mut d = quiet(Command::new(BIN).arg("daemon"), dir.path());
    let c = linked(dir.path(), &b).await;
    cut_a_part(&c, &b).await;
    b.i.lock().unwrap().mute = true;
    signal(&d, "-TERM");
    b.until("the end began", |i| i.rx.contains(&"!".to_string())).await;
    b.clear();
    c.call("soft_reset", json!({})).await.unwrap();
    let t = Instant::now();
    b.until("reset", |i| i.rx.contains(&"^X".to_string())).await;
    assert!(t.elapsed() < Duration::from_secs(1), "the reset came after {:?}", t.elapsed());
    assert!(ended(&mut d).await, "xsender did not end");
}

#[tokio::test]
async fn the_end_of_xsender_sends_no_stop_to_a_resting_machine() {
    let dir = tmp();
    let b = Board::start().await;
    let mut d = quiet(Command::new(BIN).arg("daemon"), dir.path());
    let _c = linked(dir.path(), &b).await;
    signal(&d, "-TERM");
    assert!(ended(&mut d).await, "xsender did not end");
    assert_eq!((b.state().as_str(), stop_bytes(&b)), ("Idle", vec![]));
    assert!(!dir.path().join("d.sock").exists(), "the socket file is gone");
}

/// `nohup xsender daemon` asks to live on when the terminal closes.
#[tokio::test]
async fn a_daemon_started_with_nohup_goes_on_when_the_terminal_closes() {
    let dir = tmp();
    let b = Board::start().await;
    let mut d = quiet(Command::new("sh").args(["-c", &format!("trap '' HUP; exec '{BIN}' daemon")]), dir.path());
    let c = linked(dir.path(), &b).await;
    cut_a_part(&c, &b).await;
    signal(&d, "-HUP");
    tokio::time::sleep(Duration::from_secs(1)).await;
    let alive = d.0.try_wait().unwrap().is_none();
    let state = b.state();
    assert_eq!((alive, state.as_str()), (true, "Run"));
}

async fn cli(dir: &Path, args: &[&str]) -> Output {
    let mut c = Command::new(BIN);
    c.args(args).env("XSENDER_HOME", dir).env("XSENDER_SOCKET", dir.join("d.sock"));
    tokio::task::spawn_blocking(move || c.output().unwrap()).await.unwrap()
}

#[tokio::test]
async fn a_stop_command_without_xsender_fails_and_starts_none() {
    for args in [&["soft-reset"][..], &["feed_hold"], &["jog_stop"], &["job_stop"], &["job_pause"], &["call", "job_stop"]] {
        let dir = tmp();
        let o = cli(dir.path(), args).await;
        let started = dir.path().join("d.sock").exists();
        if started {
            // Ends the daemon that the command started, found by its own socket.
            let _ = Command::new("sh").args(["-c", &format!("lsof -t {} | xargs kill -KILL", dir.path().join("d.sock").display())]).status();
        }
        let err = String::from_utf8_lossy(&o.stderr).to_string();
        assert!(!o.status.success() && err.contains("emergency button"), "{args:?}: {}, {err:?}, {}", o.status, String::from_utf8_lossy(&o.stdout));
        assert!(!started, "{args:?} started a daemon");
    }
}

#[tokio::test]
async fn a_stop_command_reaches_a_running_xsender() {
    let dir = tmp();
    let b = Board::start().await;
    let _d = quiet(Command::new(BIN).arg("daemon"), dir.path());
    let c = linked(dir.path(), &b).await;
    cut_a_part(&c, &b).await;
    let o = cli(dir.path(), &["job_stop"]).await;
    b.until("stopped", |i| i.state == "Idle" && !i.spindle).await;
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}
