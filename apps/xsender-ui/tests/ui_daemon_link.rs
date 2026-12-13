//! Hazard H64: the window finds a restarted xsender again, so its stop buttons
//! work, and shows nothing old meanwhile.
#[path = "../../../crates/xsender-core/tests/common/fake_grbl11.rs"]
#[allow(dead_code)]
mod fake_grbl11;
use fake_grbl11::Board;
use serde_json::{json, Value};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use xsender_core::{rpc, Controller, Origin, Service};
use xsender_ui::backend::Backend;

/// An xsender of its own: its end closes every link to it, as a real end does.
struct Daemon {
    rt: tokio::runtime::Runtime,
    board: Board,
    svc: Service,
}

fn daemon(sock: &Path) -> Daemon {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let sock = sock.to_path_buf();
    let (board, svc) = rt.block_on(async move {
        let board = Board::start().await;
        let svc = Service::new(Controller::spawn());
        svc.call("connect", json!({ "tcp": board.address }), Origin::Cli).await.unwrap();
        tokio::spawn({
            let svc = svc.clone();
            async move { rpc::serve(svc, &sock).await.unwrap() }
        });
        (board, svc)
    });
    Daemon { rt, board, svc }
}
impl Daemon {
    fn end(self) {
        self.rt.shutdown_background();
    }
}

fn until(what: &str, be: &Backend, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        let s = be.shared.lock().unwrap();
        assert!(t.elapsed() < Duration::from_secs(10), "never: {what}; window error {:?}, shows {}", s.daemon_error, s.status.as_ref().map(|v| v["machine"]["connection"]["state"].clone()).unwrap_or(Value::Null));
        drop(s);
        std::thread::sleep(Duration::from_millis(20));
    }
}
fn shows_the_machine(be: &Backend) -> bool {
    be.shared.lock().unwrap().status.as_ref().is_some_and(|v| v["machine"]["connection"]["state"] == json!("connected"))
}
fn says(be: &Backend, text: &str) -> bool {
    be.shared.lock().unwrap().console.iter().any(|(_, t)| t == text)
}

/// One test: the socket path is a setting of the whole process.
#[test]
fn the_window_finds_a_restarted_xsender_and_its_stop_works() {
    let dir = PathBuf::from(format!("/tmp/xsui{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("d.sock");
    // SAFETY: the only test in this program; no other thread runs yet.
    unsafe {
        std::env::set_var("XSENDER_HOME", &dir);
        std::env::set_var("XSENDER_SOCKET", &sock);
    }
    let first = daemon(&sock);
    // Stands in for the xsender program: it leaves a mark for each start.
    let (exe, mark) = (dir.join("xsender"), dir.join("starts"));
    std::fs::write(&exe, format!("#!/bin/sh\necho start >> {}\n", mark.display())).unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let starts = || std::fs::read_to_string(&mark).map_or(0, |s| s.lines().count());
    let be = Backend::start_with(egui::Context::default(), exe);
    until("the first xsender is shown", &be, || shows_the_machine(&be));
    be.call("soft_reset", json!({}));
    until("control: the first board gets the stop", &be, || first.board.rx().contains(&"^X".into()));

    first.end();
    until("the window says that xsender is gone", &be, || be.shared.lock().unwrap().daemon_error.is_some());
    {
        let s = be.shared.lock().unwrap();
        assert!(s.status.is_none(), "an old machine state is still shown: {:?}", s.status);
        let e = s.daemon_error.clone().unwrap();
        assert!(e.contains("emergency button"), "{e}");
    }
    assert!(!be.connected());
    be.call("soft_reset", json!({}));
    assert!(be.shared.lock().unwrap().toasts.last().is_some_and(|t| t.error), "a stop that goes nowhere says so");

    // More than two tries of the window.
    std::thread::sleep(Duration::from_secs(5));
    assert_eq!(starts(), 0, "the window started xsender by itself");
    be.retry_daemon();
    until("Retry starts xsender", &be, || starts() == 1);
    until("the warning stays after a Retry that did not work", &be, || {
        be.shared.lock().unwrap().daemon_error.as_ref().is_some_and(|e| e.contains("emergency button") && e.contains("did not start"))
    });
    // One Retry is one start, also when it did not work.
    std::thread::sleep(Duration::from_secs(5));
    assert_eq!(starts(), 1, "the window started xsender again by itself");

    let second = daemon(&sock);
    until("the second xsender is shown", &be, || shows_the_machine(&be));
    assert_eq!(be.shared.lock().unwrap().daemon_error, None);
    be.call("soft_reset", json!({}));
    until("the second board gets the stop", &be, || second.board.rx().contains(&"^X".into()));
    // Its events come over a second link, which can open later: say it again.
    until("the events of the second xsender arrive", &be, || {
        second.svc.controller().emit(xsender_core::Event::Console { dir: "in".into(), text: "hello again".into() });
        says(&be, "hello again")
    });
    second.end();
    let _ = std::fs::remove_dir_all(&dir);
}
