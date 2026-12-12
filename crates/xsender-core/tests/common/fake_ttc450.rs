//! A stand-in for the real TwoTrees TTC450 Ultra board, built from the
//! traffic recorded on the real machine on 2026-12-11 (board firmware 1.0.41,
//! Grbl 1.1h): no banner on connect, `$I` names the machine, four axes in the
//! status report, the factory settings, and no status reports while homing.
//! The grblHAL simulator behaves differently on each of these points, which is
//! how two link bugs reached the real machine untested.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// How long the board stays silent on `$H` (the real one took over 5 s from
/// the middle of the bed).
pub const HOMING_SILENCE: std::time::Duration = std::time::Duration::from_secs(6);

/// The factory settings `$$` printed on the real board.
pub const FACTORY: &[(u32, &str)] = &[
    (0, "10"), (1, "25"), (2, "0"), (3, "2"), (4, "0"), (5, "1"), (6, "0"), (10, "1"), (11, "0.010"), (12, "0.002"), (13, "0"),
    (20, "1"), (21, "1"), (22, "1"), (23, "3"), (24, "1500.000"), (25, "3000.000"), (26, "250"), (27, "3.000"), (28, "1000.000"),
    (30, "10000"), (31, "0"), (32, "0"), (41, "1"), (43, "0"), (44, "1"), (47, "1"), (48, "1"), (55, "1"), (80, "5.000"), (81, "5.000"),
    (82, "5.000"), (453, "0.000"), (454, "3.000"), (455, "6.000"), (456, "300.000"), (457, "300.000"), (100, "533.330"), (101, "533.000"),
    (102, "800.000"), (103, "35.556"), (110, "3000.000"), (111, "3000.000"), (112, "800.000"), (113, "4000.000"), (120, "500.000"),
    (121, "500.000"), (122, "500.000"), (123, "500.000"), (130, "465.000"), (131, "465.000"), (132, "100.000"), (133, "5000.000"),
];

pub struct FakeTtc450 {
    pub address: String,
    /// Every line received (real-time bytes excluded).
    pub received: Arc<Mutex<Vec<String>>>,
    /// The board's settings now (writes land here).
    pub settings: Arc<Mutex<BTreeMap<u32, String>>>,
}

impl FakeTtc450 {
    /// Lines that wrote a setting (`$103=...`).
    pub fn setting_writes(&self) -> Vec<String> {
        self.received.lock().unwrap().iter().filter(|l| l.starts_with('$') && l.contains('=') && !l.starts_with("$J=")).cloned().collect()
    }
}

struct Board {
    pos: [f64; 4],
    settings: Arc<Mutex<BTreeMap<u32, String>>>,
}

impl Board {
    fn status(&self) -> String {
        let p = self.pos;
        format!("<Idle|MPos:{:.3},{:.3},{:.3},{:.3}|FS:0,0>\r\n", p[0], p[1], p[2], p[3])
    }

    /// The board's answer to one line.
    fn answer(&mut self, line: &str) -> String {
        match line {
            "$I" => "[VER:1.1h,20250811:]\r\n[OPT:VMPH,63,511]\r\n[MSG:mechine:LKS_TTC-450Ultra]\r\n[FW_Version:1.0.41,20250722]\r\nok\r\n".into(),
            "$$" => {
                let s = self.settings.lock().unwrap();
                let mut out: String = s.iter().map(|(k, v)| format!("${k}={v}\r\n")).collect();
                out.push_str("ok\r\n");
                out
            }
            "$#" => {
                let mut out = String::new();
                for k in ["G54", "G55", "G56", "G57", "G58", "G59", "G28", "G30", "G92"] {
                    out.push_str(&format!("[{k}:0.000,0.000,0.000,0.000]\r\n"));
                }
                out.push_str("[TLO:0.000]\r\n[PRB:0.000,0.000,0.000,0.000:0]\r\nok\r\n");
                out
            }
            "$G" => "[GC:G0 G54 G17 G21 G90 G94 M5 M9 T0 F0 S0]\r\nok\r\n".into(),
            "$H" => {
                self.pos = [0.0, 0.0, 0.0, self.pos[3]];
                "ok\r\n".into()
            }
            l if l.starts_with("$J=") => {
                // Relative jogs only (what xsender sends): `$J=G21 G91 X10 A90 F800`.
                for w in l[3..].split_whitespace() {
                    let (c, v) = w.split_at(1);
                    if let (Some(i), Ok(v)) = ("XYZA".find(c), v.parse::<f64>()) {
                        self.pos[i] += v;
                    }
                }
                "ok\r\n".into()
            }
            l if l.starts_with('$') && l.contains('=') => {
                if let Some((k, v)) = l[1..].split_once('=') {
                    if let Ok(k) = k.parse() {
                        self.settings.lock().unwrap().insert(k, v.to_string());
                    }
                }
                "ok\r\n".into()
            }
            _ => "ok\r\n".into(),
        }
    }
}

pub async fn start() -> FakeTtc450 {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = l.local_addr().unwrap().to_string();
    let received = Arc::new(Mutex::new(Vec::new()));
    let settings = Arc::new(Mutex::new(FACTORY.iter().map(|(k, v)| (*k, v.to_string())).collect::<BTreeMap<_, _>>()));
    let (rec, set) = (received.clone(), settings.clone());
    tokio::spawn(async move {
        while let Ok((s, _)) = l.accept().await {
            let (rec, set) = (rec.clone(), set.clone());
            tokio::spawn(async move {
                let (mut r, mut w) = s.into_split();
                let mut board = Board { pos: [0.0; 4], settings: set };
                let mut buf = Vec::new();
                let mut b = [0u8; 1];
                while let Ok(1) = r.read(&mut b).await {
                    match b[0] {
                        b'?' => {
                            let _ = w.write_all(board.status().as_bytes()).await;
                        }
                        b'\n' => {
                            let line = String::from_utf8_lossy(&buf).trim().to_string();
                            buf.clear();
                            if line.is_empty() {
                                continue;
                            }
                            rec.lock().unwrap().push(line.clone());
                            if line == "$H" {
                                // Busy homing: reads nothing, answers nothing.
                                tokio::time::sleep(HOMING_SILENCE).await;
                            }
                            let _ = w.write_all(board.answer(&line).as_bytes()).await;
                        }
                        b'\r' => {}
                        c if c >= 0x80 || c == 0x18 || c == b'!' || c == b'~' => {}
                        c => buf.push(c),
                    }
                }
            });
        }
    });
    FakeTtc450 { address, received, settings }
}
