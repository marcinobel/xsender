//! A classic Grbl 1.1 board that acts on every byte some time after it was
//! sent ([`LAG`], unless the test changes it), in order. The grblHAL simulator does the same when its input is full
//! of job lines: in a raw trace, five status reports asked for before a feed
//! hold arrived after the hold was sent, and still said what the machine did
//! before it.

use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::Instant;

/// Time between a byte being sent and the board acting on it.
pub const LAG: Duration = Duration::from_secs(1);
/// Time the board needs to slow down to a stop on `!`. Longer than [`LAG`], so
/// a reset sent too early always lands while the machine still moves.
pub const SLOW_DOWN: Duration = Duration::from_millis(2500);
/// How long the board is busy with `$H`. Classic Grbl keeps "status wanted" as
/// one flag, so it then gives one answer to all the `?` of that time.
pub const HOMING: Duration = Duration::from_secs(8);

/// Time a move still needs when an `M5` waits for its end.
pub const MOVE_END: Duration = Duration::from_secs(3);

/// Moves the planner holds (`[OPT:V,15,128]`). A jog that finds it full gets no
/// `ok` and waits, with every line behind it, until there is room.
const PLANNER: usize = 15;

#[derive(Clone)]
pub struct FakeLateGrbl {
    pub address: String,
    /// The state the board was in at each soft reset it got.
    pub reset_in: Arc<Mutex<Vec<&'static str>>>,
    /// How often the board started to home.
    pub homing: Arc<Mutex<u32>>,
    /// How late the board acts on bytes sent from now on.
    pub lag: Arc<Mutex<Duration>>,
    /// How long the board slows down on the next `!` ([`SLOW_DOWN`] at first).
    pub slow_down: Arc<Mutex<Duration>>,
    /// Like grblHAL: `!` does nothing during a jog, only a jog cancel ends it.
    pub hold_ignored_in_jog: Arc<Mutex<bool>>,
    /// The board says nothing when it restarts after a reset.
    pub no_banner: Arc<Mutex<bool>>,
}

#[derive(Clone, Copy)]
enum Motion {
    Idle,
    /// A feed move that lasts longer than any test.
    Run,
    Held { rest_at: Instant },
    /// Jogs that last longer than any test.
    Jog,
    /// Slowing down after `!` or a jog cancel: Grbl then drops the jogs in its
    /// planner and goes to Idle by itself. Jogs still in the input start next.
    JogCancel { rest_at: Instant },
    Alarm,
    /// A limit alarm (1 or 2): classic Grbl answers nothing until a reset.
    Locked,
}

impl Motion {
    fn name(self) -> &'static str {
        match self {
            Motion::Idle => "Idle",
            Motion::Run => "Run",
            Motion::Held { rest_at } if Instant::now() < rest_at => "Hold:1",
            Motion::Held { .. } => "Hold:0",
            Motion::JogCancel { rest_at } if Instant::now() >= rest_at => "Idle",
            Motion::Jog | Motion::JogCancel { .. } => "Jog",
            Motion::Alarm | Motion::Locked => "Alarm",
        }
    }
}

fn status(motion: Motion) -> String {
    format!("<{}|MPos:0.000,0.000,0.000|FS:0,0>\r\n", motion.name())
}

fn answer(line: &str, wcs: &str) -> String {
    if line == "$G" {
        return format!("[GC:G0 {wcs} G17 G21 G90 G94 M5 M9 T0 F0 S0]\r\nok\r\n");
    }
    match line {
        "$I" => "[VER:1.1h.20190825:]\r\n[OPT:V,15,128]\r\nok\r\n",
        _ => "ok\r\n",
    }
    .into()
}

async fn serve(link: TcpStream, board: FakeLateGrbl) {
    let FakeLateGrbl { reset_in, homing, lag, slow_down, hold_ignored_in_jog, no_banner, .. } = board;
    let (mut r, mut w) = link.into_split();
    let (tx, mut late) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Ok(b) = r.read_u8().await {
            let due = Instant::now() + *lag.lock().unwrap();
            if tx.send((due, b)).is_err() {
                break;
            }
        }
    });
    let mut motion = Motion::Idle;
    let mut buf = Vec::new();
    let mut busy_until = Instant::now();
    let mut status_wanted = false;
    // Bytes that came in while the board was homing.
    let mut waiting = std::collections::VecDeque::new();
    let mut planned = 0;
    let mut stalled_jogs = 0;
    let mut wcs = "G54".to_string();
    loop {
        let next = match waiting.pop_front() {
            Some(n) => Some(n),
            None => late.recv().await,
        };
        let Some((due, b)) = next else { break };
        tokio::time::sleep_until(due).await;
        if matches!(motion, Motion::Locked) && b != 0x18 {
            continue;
        }
        if b == b'?' && due < busy_until {
            status_wanted = true;
            continue;
        }
        if std::mem::take(&mut status_wanted) && w.write_all(status(motion).as_bytes()).await.is_err() {
            break;
        }
        if matches!(motion, Motion::JogCancel { .. }) && motion.name() == "Idle" {
            // The jogs that waited for the planner get their turn at once.
            planned = stalled_jogs.min(PLANNER);
            stalled_jogs -= planned;
            motion = if planned > 0 { Motion::Jog } else { Motion::Idle };
            if w.write_all("ok\r\n".repeat(planned).as_bytes()).await.is_err() {
                break;
            }
        }
        let reply = match b {
            b'?' => status(motion),
            b'!' => {
                motion = match motion {
                    Motion::Run => Motion::Held { rest_at: Instant::now() + *slow_down.lock().unwrap() },
                    // Nothing moves: the hold is complete at once.
                    Motion::Idle => Motion::Held { rest_at: Instant::now() },
                    Motion::Jog if !*hold_ignored_in_jog.lock().unwrap() => Motion::JogCancel { rest_at: Instant::now() + *slow_down.lock().unwrap() },
                    other => other,
                };
                String::new()
            }
            0x85 => {
                // Jog cancel: does nothing in any other state.
                if matches!(motion, Motion::Jog) {
                    motion = Motion::JogCancel { rest_at: Instant::now() + *slow_down.lock().unwrap() };
                }
                String::new()
            }
            b'~' => {
                if motion.name() == "Hold:0" {
                    motion = Motion::Run;
                }
                String::new()
            }
            0x18 => {
                let was = motion.name();
                reset_in.lock().unwrap().push(was);
                planned = 0;
                stalled_jogs = 0;
                buf.clear();
                wcs = "G54".into();
                if *no_banner.lock().unwrap() && was == "Idle" {
                    String::new()
                } else if was == "Alarm" {
                    // A reset does not clear the alarm lock.
                    motion = Motion::Alarm;
                    "Grbl 1.1h ['$' for help]\r\n".into()
                } else if matches!(was, "Run" | "Hold:1" | "Jog") {
                    motion = Motion::Alarm;
                    "ALARM:3\r\nGrbl 1.1h ['$' for help]\r\n".into()
                } else {
                    motion = Motion::Idle;
                    "Grbl 1.1h ['$' for help]\r\n".into()
                }
            }
            b'\n' => {
                let line = String::from_utf8_lossy(&buf).trim().to_string();
                buf.clear();
                if line.is_empty() {
                    continue;
                }
                if line.starts_with("$J=") {
                    match motion {
                        Motion::Idle | Motion::Jog if planned < PLANNER => {
                            motion = Motion::Jog;
                            planned += 1;
                        }
                        Motion::Jog | Motion::JogCancel { .. } => {
                            stalled_jogs += 1;
                            continue;
                        }
                        // Grbl jogs only from Idle or Jog.
                        _ => {
                            if w.write_all(b"error:8\r\n").await.is_err() {
                                break;
                            }
                            continue;
                        }
                    }
                }
                if ["G54", "G55", "G56", "G57", "G58", "G59"].contains(&line.as_str()) {
                    wcs = line.clone();
                }
                if line == "G1 X999 F600" {
                    // Past the soft limit.
                    motion = Motion::Locked;
                    if w.write_all(b"ALARM:2\r\n[MSG:Reset to continue]\r\n").await.is_err() {
                        break;
                    }
                    continue;
                }
                if line.starts_with("G1") && matches!(motion, Motion::Idle) {
                    motion = Motion::Run;
                }
                if line == "M5" && matches!(motion, Motion::Run) {
                    // Grbl finishes the moves before M5 and still answers `?`.
                    let end = Instant::now() + MOVE_END;
                    let mut held = false;
                    while let Ok(Some((due, b))) = tokio::time::timeout_at(end, late.recv()).await {
                        if b == b'?' && due < end {
                            tokio::time::sleep_until(due).await;
                            if w.write_all(status(motion).as_bytes()).await.is_err() {
                                return;
                            }
                        } else if b == b'!' && due < end {
                            // The held move never ends, so M5 gets no answer.
                            tokio::time::sleep_until(due).await;
                            held = true;
                            break;
                        } else {
                            waiting.push_back((due, b));
                        }
                    }
                    if held {
                        motion = Motion::Held { rest_at: Instant::now() + *slow_down.lock().unwrap() };
                        continue;
                    }
                    motion = Motion::Idle;
                }
                if line == "$H" && !matches!(motion, Motion::Idle | Motion::Alarm) {
                    // Classic Grbl homes only from Idle or Alarm.
                    if w.write_all(b"error:8\r\n").await.is_err() {
                        break;
                    }
                    continue;
                }
                if line == "$H" {
                    // Classic Grbl reads only the reset while it homes
                    // (`limits_go_home`): it ends the cycle with ALARM:6.
                    *homing.lock().unwrap() += 1;
                    let end = Instant::now() + HOMING;
                    let mut cut = false;
                    while let Ok(Some((due, b))) = tokio::time::timeout_at(end, late.recv()).await {
                        if b == 0x18 && due < end {
                            tokio::time::sleep_until(due).await;
                            cut = true;
                            break;
                        }
                        waiting.push_back((due, b));
                    }
                    if cut {
                        waiting.clear();
                        reset_in.lock().unwrap().push("Home");
                        motion = Motion::Alarm;
                        if w.write_all(b"ALARM:6\r\nGrbl 1.1h ['$' for help]\r\n").await.is_err() {
                            break;
                        }
                        continue;
                    }
                    tokio::time::sleep_until(end).await;
                    motion = Motion::Idle;
                    busy_until = Instant::now();
                }
                answer(&line, &wcs)
            }
            c => {
                buf.push(c);
                continue;
            }
        };
        if w.write_all(reply.as_bytes()).await.is_err() {
            break;
        }
    }
}

pub async fn start() -> FakeLateGrbl {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = l.local_addr().unwrap().to_string();
    let board = FakeLateGrbl {
        address,
        reset_in: Default::default(),
        homing: Default::default(),
        lag: Arc::new(Mutex::new(LAG)),
        slow_down: Arc::new(Mutex::new(SLOW_DOWN)),
        hold_ignored_in_jog: Default::default(),
        no_banner: Default::default(),
    };
    let served = board.clone();
    tokio::spawn(async move {
        while let Ok((s, _)) = l.accept().await {
            tokio::spawn(serve(s, served.clone()));
        }
    });
    board
}
