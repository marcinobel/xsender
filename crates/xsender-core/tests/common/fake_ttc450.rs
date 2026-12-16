//! A stand-in for the real TwoTrees TTC450 Ultra board, built from the
//! traffic recorded on the real machine on 2026-12-11 (board firmware 1.0.41,
//! Grbl 1.1h): no banner on connect, `$I` names the machine, four axes in the
//! status report, the factory settings, and no status reports while homing.
//! The grblHAL simulator behaves differently on each of these points, which is
//! how two link bugs reached the real machine untested.
//!
//! From the second session (2026-12-15): a reset during homing answers
//! `ALARM:8`, then the board unlocks itself and reports Idle at a position
//! nobody knows; a reset at rest prints the banner; the probe input works
//! (`G38.2` touches, `[PRB:…:1]`) but the status never shows `Pn:P`; the board
//! keeps the G54 and G92 offsets that its own hand controller may have set.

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

/// What a test sets up on the board before xsender connects.
#[derive(Clone, Copy, Default)]
pub struct Setup {
    /// Machine Z of the top of a probe plate under the bit, if one is there.
    pub plate_z: Option<f64>,
    /// A G92 shift already on the board (the hand controller leaves one).
    pub g92: [f64; 4],
}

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
    g54: [f64; 4],
    g92: [f64; 4],
    relative: bool,
    alarm: bool,
    prb: ([f64; 4], bool),
    plate_z: Option<f64>,
    settings: Arc<Mutex<BTreeMap<u32, String>>>,
}

fn coords(v: [f64; 4]) -> String {
    format!("{:.3},{:.3},{:.3},{:.3}", v[0], v[1], v[2], v[3])
}

impl Board {
    fn new(setup: Setup, settings: Arc<Mutex<BTreeMap<u32, String>>>) -> Self {
        Board { pos: [0.0; 4], g54: [0.0; 4], g92: setup.g92, relative: false, alarm: false, prb: ([0.0; 4], false), plate_z: setup.plate_z, settings }
    }

    /// Never a `Pn` field, also while the probe touches: the real board does not report it.
    fn status(&self) -> String {
        let state = if self.alarm { "Alarm" } else { "Idle" };
        format!("<{state}|MPos:{}|FS:0,0>\r\n", coords(self.pos))
    }

    /// The axis words of a line, as (axis index, value).
    fn words(line: &str) -> Vec<(char, f64)> {
        line.split_whitespace().filter_map(|w| {
            let (c, v) = w.split_at(1);
            v.parse::<f64>().ok().map(|v| (c.chars().next().unwrap_or(' '), v))
        }).collect()
    }

    fn axis(c: char) -> Option<usize> {
        "XYZA".find(c)
    }

    /// A G-code line: distance mode, offsets, moves and the probe.
    fn gcode(&mut self, line: &str) -> String {
        let w = Self::words(line);
        let has = |g: &str| line.split_whitespace().any(|x| x == g);
        if has("G90") { self.relative = false; }
        if has("G91") { self.relative = true; }
        if has("G92.1") {
            self.g92 = [0.0; 4];
            return "ok\r\n".into();
        }
        if has("G10") {
            let l = w.iter().find(|(c, _)| *c == 'L').map(|x| x.1 as i32);
            for &(c, v) in &w {
                if let Some(i) = Self::axis(c) {
                    self.g54[i] = if l == Some(20) { self.pos[i] - self.g92[i] - v } else { v };
                }
            }
            return "ok\r\n".into();
        }
        if has("G92") {
            for &(c, v) in &w {
                if let Some(i) = Self::axis(c) {
                    self.g92[i] = self.pos[i] - self.g54[i] - v;
                }
            }
            return "ok\r\n".into();
        }
        let machine = has("G53");
        let mut target = self.pos;
        for &(c, v) in &w {
            if let Some(i) = Self::axis(c) {
                target[i] = if self.relative && !machine { self.pos[i] + v } else if machine { v } else { v + self.g54[i] + self.g92[i] };
            }
        }
        if has("G38.2") {
            return match self.plate_z {
                Some(top) if target[2] <= top && self.pos[2] >= top => {
                    self.pos[2] = top;
                    self.prb = (self.pos, true);
                    format!("[PRB:{}:1]\r\nok\r\n", coords(self.pos))
                }
                _ => {
                    self.pos = target;
                    self.alarm = true;
                    self.prb = (self.pos, false);
                    format!("[PRB:{}:0]\r\nALARM:5\r\nok\r\n", coords(self.pos))
                }
            };
        }
        self.pos = target;
        "ok\r\n".into()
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
                let mut out = format!("[G54:{}]\r\n", coords(self.g54));
                for k in ["G55", "G56", "G57", "G58", "G59", "G28", "G30"] {
                    out.push_str(&format!("[{k}:0.000,0.000,0.000,0.000]\r\n"));
                }
                out.push_str(&format!("[G92:{}]\r\n[TLO:0.000]\r\n[PRB:{}:{}]\r\nok\r\n", coords(self.g92), coords(self.prb.0), u8::from(self.prb.1)));
                out
            }
            "$G" => format!("[GC:G0 G54 G17 G21 {} G94 M5 M9 T0 F0 S0]\r\nok\r\n", if self.relative { "G91" } else { "G90" }),
            "$X" => {
                self.alarm = false;
                "[MSG:Caution: Unlocked]\r\nok\r\n".into()
            }
            "$H" => {
                self.alarm = false;
                self.pos = [0.0, 0.0, 0.0, self.pos[3]];
                "ok\r\n".into()
            }
            l if l.starts_with("$J=") => {
                // Relative jogs only (what xsender sends): `$J=G21 G91 X10 A90 F800`.
                for (c, v) in Self::words(&l[3..]) {
                    if let Some(i) = Self::axis(c) {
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
            l if l.starts_with('G') || l.starts_with('M') => self.gcode(l),
            _ => "ok\r\n".into(),
        }
    }

    /// A soft reset. During homing the real board stops, answers `ALARM:8`,
    /// the `$H` that was cut short and the unlock hint, then unlocks itself;
    /// the position is wherever the cycle stopped. At rest it prints the banner.
    fn reset(&mut self, homing: bool) -> String {
        self.relative = false;
        if homing {
            self.pos = [2.993, 2.992, 0.0, self.pos[3]];
            return "ALARM:8\r\nok\r\n[MSG:'$H'|'$X' to unlock]\r\n[MSG:Caution: Unlocked]\r\nGrbl 1.1h ['$' for help]\r\n".into();
        }
        "Grbl 1.1h ['$' for help]\r\n".into()
    }
}

pub async fn start() -> FakeTtc450 {
    start_with(Setup::default()).await
}

pub async fn start_with(setup: Setup) -> FakeTtc450 {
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
                let mut board = Board::new(setup, set);
                let mut buf = Vec::new();
                let mut b = [0u8; 1];
                // While homing: silent, reads only the reset; the cycle ends at this moment.
                let mut homing: Option<tokio::time::Instant> = None;
                loop {
                    let read = tokio::select! {
                        n = r.read(&mut b) => n,
                        _ = tokio::time::sleep_until(homing.unwrap_or_else(tokio::time::Instant::now)), if homing.is_some() => {
                            homing = None;
                            let _ = w.write_all(board.answer("$H").as_bytes()).await;
                            continue;
                        }
                    };
                    if !matches!(read, Ok(1)) {
                        break;
                    }
                    match b[0] {
                        0x18 => {
                            let out = board.reset(homing.take().is_some());
                            buf.clear();
                            let _ = w.write_all(out.as_bytes()).await;
                        }
                        _ if homing.is_some() => {}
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
                                homing = Some(tokio::time::Instant::now() + HOMING_SILENCE);
                                continue;
                            }
                            let _ = w.write_all(board.answer(&line).as_bytes()).await;
                        }
                        b'\r' => {}
                        c if c >= 0x80 || c == b'!' || c == b'~' => {}
                        c => buf.push(c),
                    }
                }
            });
        }
    });
    FakeTtc450 { address, received, settings }
}
