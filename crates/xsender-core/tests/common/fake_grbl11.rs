//! A classic Grbl 1.1 board with the rules that matter for stops, read from the
//! official source (gnea/grbl bfb67f0). It keeps its state, its input and a half
//! line when the link breaks (USB cable out, board still powered).
//! - Hold: answers `?`, reads no lines (protocol.c:205, 546)
//! - homing and dwell: read no lines, homing is also silent (TTC450 Ultra)
//! - 0x85 works only in Jog (serial.c:159); `!` does nothing while homing
//! - `$$` not in Run or Hold (system.c:140); `$J=` only in Idle or Jog, and with
//!   soft limits on only inside the travel (jog.c:35)
//! - 0x9E stops or restarts the spindle, only in Hold (protocol.c:455)
//! - spindle goes off only with M5 or a reset (motion_control.c:373)
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const TOUCHED: &str = "[PRB:-10.000,-10.000,-25.000:1]\r\nok\r\n";

type Change = Box<dyn FnOnce(&mut Inner) + Send>;

#[derive(Default)]
pub struct Inner {
    pub state: String,
    /// Everything received, in order, without `?`. Real-time bytes as names.
    pub rx: Vec<String>,
    /// Lines the board really carried out.
    pub ran: Vec<String>,
    pub spindle: bool,
    pub inch: bool,
    /// Reports say Run although the board rests (a report that is still old).
    pub late_run: bool,
    pub homing_on: bool,
    /// `G38.2` ends without a touch: alarm 5, and the modes stay as they are
    /// (motion_control.c:mc_probe_cycle).
    pub probe_misses: bool,
    /// Somebody presses Hold on the board itself right after the touch: the next
    /// line is on its way before any report says so, and waits in the board.
    pub hold_at_touch: bool,
    /// The answer to the first `G38.2` is still on its way when `!` comes.
    pub late_touch: bool,
    /// The next `G38.2` moves until the test calls [`Board::touch_now`].
    pub touch_waits: bool,
    pub touch_held: bool,
    /// Nothing the board says arrives any more; it still gets and does everything.
    pub mute: bool,
    /// `$C` switches check mode, and leaving it restarts the board
    /// (system.c:system_execute_line, 'C').
    pub has_check_mode: bool,
    /// The bytes `!` and `^X` get lost on the way.
    pub loses_stops: bool,
    /// The planner and the input are full of long moves: lines wait, `?` does not.
    pub reads_no_lines: bool,
    /// `$H` ends in alarm 8 and then `ok` (limits.c, report.c).
    pub homing_fails: bool,
    /// The board starts again at its first line, as an Arduino does when the port opens.
    pub restarts_at_first_line: bool,
    /// The next `$$` comes just when the board starts to move: error 8.
    pub refuses_settings_once: bool,
    /// `$G` gets the `ok` of an older line: no modes in it.
    pub hides_modes: bool,
    /// mm/min. `$G` reports it in inch mode too ($13=0), as a whole number (report.c).
    pub feed: f64,
    pub relative: bool,
    /// `G93` or `G95`; empty means G94.
    pub feed_mode: String,
    /// `G1`, `G2`, `G3` or `G81`; empty means G0.
    pub motion: String,
    /// The next line equal to one of these is refused (error 20), once each.
    pub refuses: Vec<String>,
    /// The speed in the reports when an override changes it; `$G` keeps the `S` word.
    pub overridden_rpm: Option<u32>,
    /// Machine X after somebody moved it; -10 without.
    pub x: Option<f64>,
    /// `$13=1`: reports and `$#` are in inches (report.c:printFloat_CoordValue).
    pub reports_inches: bool,
    /// The G54 offset in mm. When it is not zero, only every tenth report tells it
    /// (config.h:REPORT_WCO_REFRESH_IDLE_COUNT).
    pub g54: [f64; 3],
    reports: u32,
    /// `$#` gets the `ok` of an older line: no offsets in it.
    pub hides_offsets: bool,
    /// The next `$#` before a reset gets no answer: the reset drops it.
    pub late_offsets: bool,
    /// `$N0=G20`: the board starts in inch mode.
    pub starts_in_inches: bool,
    /// Only the first `$G` gets an answer without modes.
    pub hides_modes_once: bool,
    /// The answer to the next `$G` waits for `answer_now`, and no report comes until then.
    pub late_modes: bool,
    /// Changes the board when its next line of G-code comes, such as the first one of a job.
    pub at_next_line: Option<Change>,
    kept: Option<String>,
    /// `G38.2` ends with a touch.
    pub touches: bool,
    pub cut: bool,
    half: Vec<u8>,
    input: VecDeque<String>,
    before_hold: String,
    busy: Option<(Instant, String)>,
    jog_end: Option<Instant>,
    say: String,
}

#[derive(Clone)]
pub struct Board {
    pub address: String,
    pub i: Arc<Mutex<Inner>>,
}

fn word(l: &str, c: char) -> Option<f64> {
    l.split_whitespace().find_map(|w| w.strip_prefix(c).and_then(|v| v.parse().ok()))
}

impl Inner {
    /// Three lengths as this board writes them now.
    fn lengths(&self, mm: [f64; 3]) -> String {
        let (unit, digits) = if self.reports_inches { (25.4, 4) } else { (1.0, 3) };
        mm.map(|v| format!("{:.digits$}", v / unit)).join(",")
    }

    fn line(&mut self, l: String) -> String {
        let moving = self.state == "Run";
        if l.starts_with("$J=") {
            if !matches!(self.state.as_str(), "Idle" | "Jog") {
                return "error:8\r\n".into();
            }
            let mm = ['X', 'Y', 'Z', 'A'].iter().filter_map(|c| word(&l, *c)).fold(0.0, |a: f64, b| a.max(b.abs()));
            // The board stands at X -10 with 300 mm of travel.
            if self.homing_on && (mm > 290.0 || word(&l, 'X').is_some_and(|x| x > 10.0)) {
                return "error:15\r\n".into();
            }
            let secs = mm / word(&l, 'F').unwrap_or(1000.0) * 60.0;
            self.state = "Jog".into();
            self.jog_end = Some(Instant::now() + Duration::from_secs_f64(secs));
            self.ran.push(l);
            return "ok\r\n".into();
        }
        match l.as_str() {
            "$$" if moving || std::mem::take(&mut self.refuses_settings_once) => return "error:8\r\n".into(),
            "$$" => {
                let h = self.homing_on as u8;
                return format!("$13={}\r\n$20={h}\r\n$22={h}\r\n$32=1\r\n$100=250.000\r\n$110=3000.000\r\n$111=3000.000\r\n$112=1500.000\r\n$130=300.000\r\n$131=300.000\r\n$132=100.000\r\nok\r\n", self.reports_inches as u8);
            }
            "$I" if !moving => return "[VER:1.1h.20190825:]\r\n[OPT:V,15,128]\r\nok\r\n".into(),
            "$#" if self.hides_offsets => return "ok\r\n".into(),
            "$#" if std::mem::take(&mut self.late_offsets) => return String::new(),
            "$#" if !moving => return format!("[G54:{}]\r\n[G92:0.000,0.000,0.000]\r\n[TLO:0.000]\r\n[PRB:0.000,0.000,0.000:0]\r\nok\r\n", self.lengths(self.g54)),
            "$I" | "$#" => return "error:8\r\n".into(),
            "$G" if self.hides_modes || std::mem::take(&mut self.hides_modes_once) => return "ok\r\n".into(),
            "$G" => {
                let units = if self.inch { "G20" } else { "G21" };
                let feed_mode = if self.feed_mode.is_empty() { "G94" } else { &self.feed_mode };
                let spindle = if self.spindle { "M3" } else { "M5" };
                let distance = if self.relative { "G91" } else { "G90" };
                let motion = if self.motion.is_empty() { "G0" } else { &self.motion };
                let a = format!("[GC:{motion} G54 G17 {units} {distance} {feed_mode} {spindle} M9 T0 F{:.0} S8000]\r\nok\r\n", self.feed);
                if std::mem::take(&mut self.late_modes) {
                    self.kept = Some(a);
                    return String::new();
                }
                return a;
            }
            "$X" => {
                if self.state == "Alarm" {
                    self.state = "Idle".into();
                }
                return "[MSG:Caution: Unlocked]\r\nok\r\n".into();
            }
            "$H" if self.homing_fails => {
                self.state = "Alarm".into();
                return "ALARM:8\r\nok\r\n".into();
            }
            "$H" => {
                self.ran.push(l);
                self.state = "Home".into();
                self.busy = Some((Instant::now() + Duration::from_secs(6), "Idle".into()));
                return String::new();
            }
            _ => {}
        }
        if self.state == "Alarm" {
            return "error:9\r\n".into();
        }
        if self.has_check_mode && l == "$C" {
            if self.state == "Check" {
                self.state = "Idle".into();
                return "[MSG:Disabled]\r\nok\r\n\r\nGrbl 1.1h ['$' for help]\r\n".into();
            }
            self.state = "Check".into();
            return "[MSG:Enabled]\r\nok\r\n".into();
        }
        if self.state == "Check" {
            return "ok\r\n".into();
        }
        if let Some(k) = self.refuses.iter().position(|r| *r == l) {
            self.refuses.remove(k);
            return "error:20\r\n".into();
        }
        self.ran.push(l.clone());
        if let Some(change) = self.at_next_line.take() {
            change(self);
        }
        if self.probe_misses && l.starts_with("G38.2") {
            self.state = "Alarm".into();
            return "ALARM:5\r\n[PRB:-10.000,-10.000,-50.000:0]\r\nok\r\n".into();
        }
        if self.late_touch && l.starts_with("G38.2") {
            return String::new();
        }
        if l.starts_with("G38.2") && std::mem::take(&mut self.touch_waits) {
            self.touch_held = true;
            self.state = "Run".into();
            return String::new();
        }
        if self.touches && l.starts_with("G38.2") {
            return TOUCHED.into();
        }
        if self.hold_at_touch && l.starts_with("G38.2") {
            self.before_hold = self.state.clone();
            self.state = "Hold".into();
            return TOUCHED.into();
        }
        let has = |w: &str| l.split_whitespace().any(|x| x == w);
        if has("M3") || has("M4") { self.spindle = true; }
        if has("M5") { self.spindle = false; }
        if let Some(on) = l.strip_prefix("$13=") { self.reports_inches = on == "1"; }
        if has("G20") { self.inch = true; }
        if has("G21") { self.inch = false; }
        if has("G90") { self.relative = false; }
        if has("G91") { self.relative = true; }
        for m in ["G0", "G1", "G2", "G3", "G81"] {
            if has(m) { self.motion = m.into(); }
        }
        for m in ["G93", "G94", "G95"] {
            if has(m) { self.feed_mode = m.into(); }
        }
        if let Some(f) = word(&l, 'F') { self.feed = if self.inch { f * 25.4 } else { f }; }
        if has("G4") {
            let p = word(&l, 'P').unwrap_or(0.0);
            if p > 0.0 {
                self.busy = Some((Instant::now() + Duration::from_secs_f64(p), self.state.clone()));
                return String::new();
            }
        }
        // A cutting move lasts longer than any test; rapids end at once.
        if has("G1") && ['X', 'Y', 'Z'].iter().any(|c| word(&l, *c).is_some()) {
            self.state = "Run".into();
        }
        "ok\r\n".into()
    }

    /// Carries out what can be carried out now.
    fn step(&mut self) -> String {
        let mut out = std::mem::take(&mut self.say);
        if self.state == "Jog" && self.jog_end.is_some_and(|t| Instant::now() > t) {
            self.state = "Idle".into();
        }
        loop {
            if let Some((t, after)) = &self.busy {
                if Instant::now() < *t || self.state == "Hold" {
                    break;
                }
                self.state = after.clone();
                self.busy = None;
                out.push_str("ok\r\n");
            }
            if matches!(self.state.as_str(), "Hold" | "Door") {
                break;
            }
            if self.reads_no_lines {
                break;
            }
            let Some(l) = self.input.pop_front() else { break };
            if std::mem::take(&mut self.restarts_at_first_line) {
                self.input.clear();
                out.push_str("\r\nGrbl 1.1h ['$' for help]\r\n");
                break;
            }
            out.push_str(&self.line(l));
        }
        out
    }

    fn byte(&mut self, b: u8) -> String {
        if self.loses_stops && matches!(b, b'!' | 0x18) {
            return String::new();
        }
        match b {
            b'?' if self.state == "Home" || self.kept.is_some() => {}
            b'?' => {
                let s = if self.late_run && self.state == "Idle" { "Run" } else if self.state == "Hold" { "Hold:0" } else if self.state == "Door" { "Door:0" } else { &self.state };
                let wco = if self.g54 == [0.0; 3] || self.reports.is_multiple_of(10) { format!("|WCO:{}", self.lengths(self.g54)) } else { String::new() };
                let at = self.lengths([self.x.unwrap_or(-10.0), -10.0, -20.0]);
                let speed = if self.spindle { self.overridden_rpm.unwrap_or(8000) } else { 0 };
                let report = format!("<{s}|MPos:{at}|FS:0,{speed}{wco}>\r\n");
                self.reports += 1;
                return report;
            }
            b'!' => {
                self.rx.push("!".into());
                if std::mem::take(&mut self.late_touch) {
                    self.say.push_str(TOUCHED);
                }
                match self.state.as_str() {
                    "Run" | "Idle" => {
                        self.before_hold = self.state.clone();
                        self.state = "Hold".into();
                    }
                    "Jog" => self.state = "Idle".into(),
                    _ => {}
                }
            }
            b'~' => {
                self.rx.push("~".into());
                if self.state == "Hold" {
                    self.state = self.before_hold.clone();
                }
            }
            0x85 => {
                self.rx.push("jog cancel".into());
                if self.state == "Jog" {
                    self.state = "Idle".into();
                }
            }
            0x18 => {
                self.rx.push("^X".into());
                // ALARM:3 only in motion; a board in alarm stays so without a word
                // (motion_control.c:364, main.c: prior_state).
                let hot = matches!(self.state.as_str(), "Run" | "Jog" | "Home");
                self.state = if hot || self.state == "Alarm" { "Alarm" } else { "Idle" }.into();
                self.late_run = false;
                self.spindle = false;
                self.inch = self.starts_in_inches;
                // A question that waits for its answer is gone with the reset.
                self.late_offsets = false;
                self.input.clear();
                self.half.clear();
                self.busy = None;
                return format!("{}\r\nGrbl 1.1h ['$' for help]\r\n", if hot { "ALARM:3" } else { "" });
            }
            b'\n' => {
                let l = String::from_utf8_lossy(&std::mem::take(&mut self.half)).trim().to_string();
                if !l.is_empty() {
                    self.rx.push(l.clone());
                    self.input.push_back(l);
                }
            }
            0x9E => {
                self.rx.push("spindle stop".into());
                if self.state == "Hold" {
                    self.spindle = !self.spindle;
                }
            }
            0x84 => self.rx.push("safety door".into()),
            b'\r' => {}
            c if c > 0x7F => {}
            c => self.half.push(c),
        }
        String::new()
    }
}

impl Board {
    pub async fn start() -> Board {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = l.local_addr().unwrap().to_string();
        let i = Arc::new(Mutex::new(Inner { state: "Idle".into(), homing_on: true, ..Default::default() }));
        let b = Board { address, i: i.clone() };
        // The board goes on by itself, with or without a link.
        tokio::spawn(async move {
            let out = Arc::new(Mutex::new(String::new()));
            tokio::spawn({
                let (i, out) = (i.clone(), out.clone());
                async move {
                    loop {
                        let s = i.lock().unwrap().step();
                        out.lock().unwrap().push_str(&s);
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                }
            });
            while let Ok((s, _)) = l.accept().await {
                out.lock().unwrap().clear();
                i.lock().unwrap().cut = false;
                let (mut r, mut w) = s.into_split();
                loop {
                    if i.lock().unwrap().cut {
                        break;
                    }
                    let mut said = std::mem::take(&mut *out.lock().unwrap());
                    if i.lock().unwrap().mute {
                        said.clear();
                    }
                    if !said.is_empty() && w.write_all(said.as_bytes()).await.is_err() {
                        break;
                    }
                    let mut buf = [0u8; 256];
                    match tokio::time::timeout(Duration::from_millis(5), r.read(&mut buf)).await {
                        Err(_) => {}
                        Ok(Ok(n)) if n > 0 => {
                            for b in &buf[..n] {
                                // Answers stay in order: lines first, then this byte.
                                let a = i.lock().unwrap().byte(*b);
                                out.lock().unwrap().push_str(&a);
                            }
                        }
                        _ => break,
                    }
                }
            }
        });
        b
    }
    pub fn state(&self) -> String { self.i.lock().unwrap().state.clone() }
    pub fn rx(&self) -> Vec<String> { self.i.lock().unwrap().rx.clone() }
    pub fn ran(&self) -> Vec<String> { self.i.lock().unwrap().ran.clone() }
    pub fn clear(&self) { let mut i = self.i.lock().unwrap(); i.rx.clear(); i.ran.clear(); }
    /// Pulls the cable: the link ends, the board goes on.
    pub fn cut(&self) { self.i.lock().unwrap().cut = true; }
    pub fn set(&self, state: &str) { self.i.lock().unwrap().state = state.into(); }
    /// The board says something by itself.
    pub fn say(&self, t: &str) { self.i.lock().unwrap().say.push_str(t); }
    /// Power dip on the board: position 0, all modes gone, locked when homing is on.
    pub fn restart(&self) {
        let mut i = self.i.lock().unwrap();
        i.state = if i.homing_on { "Alarm" } else { "Idle" }.into();
        i.spindle = false;
        i.inch = false;
        i.input.clear();
        i.half.clear();
        i.busy = None;
        i.say.push_str("\r\nGrbl 1.1h ['$' for help]\r\n");
    }
    /// The answer that waited arrives. It left the board before anything that came since.
    pub fn answer_now(&self) {
        let mut i = self.i.lock().unwrap();
        let a = i.kept.take().expect("an answer waits");
        i.say.push_str(&a);
    }
    pub fn answer_waits(&self) -> bool { self.i.lock().unwrap().kept.is_some() }
    /// The `G38.2` held by `touch_waits` touches now.
    pub fn touch_now(&self) {
        let mut i = self.i.lock().unwrap();
        assert!(std::mem::take(&mut i.touch_held), "a touch waits");
        i.state = "Idle".into();
        i.say.push_str(TOUCHED);
    }
    pub async fn until(&self, what: &str, f: impl Fn(&Inner) -> bool) {
        for _ in 0..1500 {
            if f(&self.i.lock().unwrap()) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("never: {what}; state {} rx {:?}", self.state(), self.rx());
    }
}
