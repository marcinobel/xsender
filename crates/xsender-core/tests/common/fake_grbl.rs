//! A tiny stand-in for a classic Grbl 1.1 board over TCP, for behaviour the
//! grblHAL simulator cannot show (grbl banner, silent boards, Y-axis rotary).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// Prints `Grbl 1.1h ['$' for help]` and answers `$I` with a grbl version.
    Grbl11,
    /// Never says what it is (no banner, `$I` answers only `ok`).
    Silent,
    /// A grblHAL board with two spindles (PWM and a Modbus VFD).
    HalTwoSpindles,
    /// A classic Grbl 1.1 board that answers nothing, not even `?`, while it
    /// homes (like the TwoTrees TTC450 Ultra): `$H` takes 8 s.
    QuietHoming,
    /// A Grbl 1.1 board that runs each G-code line for 6 status reports,
    /// holds on `!`, and after `~` still answers the first `?` with
    /// `Hold:0`: the report was on its way before the resume landed.
    StaleHold,
}

/// How long a [`Kind::QuietHoming`] board stays silent on `$H`.
pub const QUIET_HOMING: std::time::Duration = std::time::Duration::from_secs(8);

pub struct FakeGrbl {
    pub address: String,
    /// Every line received (real-time bytes excluded).
    pub received: Arc<Mutex<Vec<String>>>,
    /// Set to make the board stop answering (a hung controller).
    pub mute: Arc<AtomicBool>,
    /// True once the sender has fully closed its end of the link (a write to
    /// it failed). A sender that only shuts down writing keeps it false.
    pub peer_closed: Arc<AtomicBool>,
}

pub async fn start(kind: Kind) -> FakeGrbl {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = l.local_addr().unwrap().to_string();
    let received = Arc::new(Mutex::new(Vec::new()));
    let rec = received.clone();
    let mute = Arc::new(AtomicBool::new(false));
    let peer_closed = Arc::new(AtomicBool::new(false));
    let (mute2, closed2) = (mute.clone(), peer_closed.clone());
    tokio::spawn(async move {
        while let Ok((s, _)) = l.accept().await {
            let rec = rec.clone();
            let (mute, closed) = (mute2.clone(), closed2.clone());
            tokio::spawn(async move {
                let (r, mut w) = s.into_split();
                if matches!(kind, Kind::Grbl11 | Kind::QuietHoming | Kind::StaleHold) {
                    let _ = w.write_all(b"\r\nGrbl 1.1h ['$' for help]\r\n").await;
                }
                // StaleHold: status reports left in Run, held, stale Hold due.
                let (mut run_left, mut held, mut stale) = (0u32, false, false);
                let mut r = BufReader::new(r);
                let mut buf = Vec::new();
                loop {
                    let mut b = [0u8; 1];
                    match tokio::io::AsyncReadExt::read(&mut r, &mut b).await {
                        Ok(0) | Err(_) => {
                            // The sender stopped writing. Probe whether it also
                            // closed its read side: writes then fail.
                            for _ in 0..30 {
                                if w.write_all(b"\r\n").await.is_err() || w.flush().await.is_err() {
                                    closed.store(true, Ordering::Relaxed);
                                    break;
                                }
                                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                            }
                            break;
                        }
                        Ok(_) => {}
                    }
                    if mute.load(Ordering::Relaxed) {
                        continue;
                    }
                    match b[0] {
                        b'?' => {
                            let state = if held || std::mem::take(&mut stale) {
                                "Hold:0"
                            } else if run_left > 0 {
                                run_left -= 1;
                                "Run"
                            } else {
                                "Idle"
                            };
                            let _ = w.write_all(format!("<{state}|MPos:0.000,0.000,0.000|FS:0,0|WCO:0.000,0.000,0.000>\r\n").as_bytes()).await;
                        }
                        b'!' if kind == Kind::StaleHold => held = true,
                        b'~' if kind == Kind::StaleHold && held => {
                            held = false;
                            stale = true;
                        }
                        b'\n' => {
                            let line = String::from_utf8_lossy(&buf).trim().to_string();
                            buf.clear();
                            if line.is_empty() {
                                continue;
                            }
                            rec.lock().unwrap().push(line.clone());
                            if kind == Kind::StaleHold && line.starts_with('G') {
                                run_left += 6;
                            }
                            if kind == Kind::QuietHoming && line == "$H" {
                                // Busy homing: read nothing, answer nothing.
                                tokio::time::sleep(QUIET_HOMING).await;
                            }
                            let reply: String = match line.as_str() {
                                "$I" if matches!(kind, Kind::Grbl11 | Kind::QuietHoming | Kind::StaleHold) => "[VER:1.1h.20190825:]\r\n[OPT:V,15,128]\r\nok\r\n".into(),
                                "$I" if kind == Kind::HalTwoSpindles => "[VER:1.1f.20250101:]\r\n[OPT:VNML+,100,1024,3,0]\r\n[FIRMWARE:grblHAL]\r\nok\r\n".into(),
                                "$spindles" if kind == Kind::HalTwoSpindles => "0 - PWM, active as spindle 0\r\n1 - Huanyang VFD\r\nok\r\n".into(),
                                "$$" => "$0=10\r\n$1=25\r\n$22=0\r\n$100=250.000\r\n$101=250.000\r\n$102=250.000\r\n$110=500.000\r\n$130=200.000\r\n$131=200.000\r\n$132=200.000\r\nok\r\n".into(),
                                "$#" => "[G54:0.000,0.000,0.000]\r\n[G92:0.000,0.000,0.000]\r\n[TLO:0.000]\r\n[PRB:0.000,0.000,0.000:0]\r\nok\r\n".into(),
                                "$G" => "[GC:G0 G54 G17 G21 G90 G94 M5 M9 T0 F0 S0]\r\nok\r\n".into(),
                                _ => "ok\r\n".into(),
                            };
                            let _ = w.write_all(reply.as_bytes()).await;
                        }
                        b'\r' => {}
                        c if c >= 0x80 || c == 0x18 || c == b'!' || c == b'~' => {}
                        c => buf.push(c),
                    }
                }
            });
        }
    });
    FakeGrbl { address, received, mute, peer_closed }
}
