//! The controller actor: owns the connection, streams lines with character
//! counting, tracks machine state, and runs jobs.
//!
//! Real-time bytes (feed hold, resume, reset, overrides, jog cancel) travel on
//! their own channel and are written before anything else, so a full line
//! queue can never delay a stop.

use crate::codes;
use crate::protocol::{self, rt, Firmware, Incoming};
use crate::state::*;
use crate::status_polls::{PollMark, StatusPolls};
use crate::stop::{Next, PendingStop, Seen};
use crate::transport::{self, Target, Writer};
use anyhow::{anyhow, bail, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{broadcast, mpsc, oneshot, watch};

/// What happened, for consoles, logs and agents.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// A line sent (`dir: "out"`) or received (`dir: "in"`).
    Console { dir: String, text: String },
    Alarm { code: u32, title: String, help: String },
    Error { code: u32, title: String, line: Option<usize>, text: String },
    Message { text: String },
    Probe { mpos: [f64; 3], ok: bool },
    Job { state: JobState, message: Option<String> },
    Connection { state: ConnState, message: Option<String> },
    /// An agent asked for motion and waits for a person (`state`: pending, approved, denied, expired).
    Approval { id: u64, op: String, summary: String, state: String },
}

/// How M6 tool changes in a job are handled.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum ToolChangeMode {
    /// Wait for motion to finish, pause the job, resume when asked.
    #[default]
    Pause,
    /// Drop M6 and keep going.
    Ignore,
    /// Send M6 to the controller (grblHAL tool change support, $341).
    Passthrough,
    /// Replace M6 with these G-code lines (e.g. a tool change macro).
    Code { gcode: String },
    /// Send M6 as it is, then pause like `Pause`.
    PauseAndSend,
}

/// A program ready to stream.
#[derive(Debug, Clone)]
pub struct JobSpec {
    pub name: String,
    /// Raw file lines (index 0 = line 1).
    pub lines: Arc<Vec<String>>,
    pub estimated_seconds: f64,
}

#[derive(Debug, Clone, Default)]
pub struct RunOptions {
    /// 1-based line to start from (1 = whole file).
    pub start_line: usize,
    /// G-code to send first (modal restore for start-from-line).
    pub preamble: Vec<String>,
    /// Run in controller check mode ($C): parse only, no motion.
    pub check_mode: bool,
    pub tool_change: ToolChangeMode,
    /// Seconds to dwell after each spindle start (M3/M4); none = no dwell.
    pub spindle_dwell: Option<f64>,
}

/// Reply to a line command: the lines the controller sent before `ok`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Reply {
    pub lines: Vec<String>,
}

/// The moment when some work began, or when a person was asked to allow it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    /// [`MachineState::interruptions`]: once it is higher, the work is over.
    pub interruptions: u64,
    /// Feed holds and job pauses: once it is higher, the work may not resume.
    pub holds: u64,
}
/// When the work of a request began. `None`: not part of any work.
pub type Since = Option<Mark>;

enum Cmd {
    Connect(Target, oneshot::Sender<Result<()>>),
    Disconnect(oneshot::Sender<Result<()>>),
    Line(String, Since, oneshot::Sender<Result<Reply>>),
    Load(JobSpec, oneshot::Sender<()>),
    Unload,
    Run(RunOptions, Since, oneshot::Sender<Result<()>>),
    Pause(oneshot::Sender<Result<()>>),
    Resume(Mark, oneshot::Sender<Result<()>>),
    /// Ends a hold and changes nothing else.
    Release(Mark, oneshot::Sender<Result<()>>),
    Stop(oneshot::Sender<Result<()>>),
    /// Firmware type to assume when the controller never said which it is.
    SetFirmware(Firmware, oneshot::Sender<()>),
    /// Start (Some) or stop (None) writing all traffic to a file.
    Trace(Option<std::path::PathBuf>, oneshot::Sender<Result<()>>),
}

enum Rx {
    Line(u64, String),
    Closed(u64, String),
}

#[derive(Clone)]
pub struct Controller {
    cmd: mpsc::Sender<Cmd>,
    rt: mpsc::UnboundedSender<u8>,
    state: watch::Receiver<MachineState>,
    events: broadcast::Sender<Event>,
    /// How many feed holds and job pauses there were, so a resume asked for
    /// before the last one can be told from one asked for after it.
    holds: Arc<AtomicU64>,
}

impl Controller {
    pub fn spawn() -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel(256);
        let (rt_tx, rt_rx) = mpsc::unbounded_channel();
        let (state_tx, state_rx) = watch::channel(MachineState::default());
        let (ev_tx, _) = broadcast::channel(4096);
        let holds = Arc::new(AtomicU64::new(0));
        let actor = Actor::new(state_tx, ev_tx.clone(), holds.clone());
        tokio::spawn(actor.run(cmd_rx, rt_rx));
        Controller { cmd: cmd_tx, rt: rt_tx, state: state_rx, events: ev_tx, holds }
    }

    pub fn state(&self) -> MachineState {
        self.state.borrow().clone()
    }
    pub fn watch(&self) -> watch::Receiver<MachineState> {
        self.state.clone()
    }
    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }
    pub fn emit(&self, e: Event) {
        let _ = self.events.send(e);
    }

    /// Sends a real-time byte. Never waits behind queued lines. An error when
    /// there is no link: a stop that goes nowhere must not look like one.
    pub fn realtime(&self, b: u8) -> Result<()> {
        self.require_link()?;
        if b == rt::HOLD {
            self.holds.fetch_add(1, Ordering::SeqCst);
        }
        self.rt.send(b).map_err(|_| anyhow!("controller task stopped"))
    }

    fn require_link(&self) -> Result<()> {
        if self.state.borrow().connection.state == ConnState::Disconnected {
            bail!("{NO_LINK}");
        }
        Ok(())
    }

    async fn ask<T>(&self, f: impl FnOnce(oneshot::Sender<T>) -> Cmd) -> Result<T> {
        let (tx, rx) = oneshot::channel();
        self.cmd.send(f(tx)).await.map_err(|_| anyhow!("controller task stopped"))?;
        rx.await.map_err(|_| anyhow!("controller dropped the request"))
    }

    pub async fn connect(&self, target: Target) -> Result<()> {
        self.ask(|tx| Cmd::Connect(target, tx)).await?
    }
    /// Ends the link. A machine that moves, holds, runs a job or has its spindle
    /// on is stopped first; an error means that nobody saw it stop. Takes at most
    /// about 20 s.
    pub async fn disconnect(&self) -> Result<()> {
        self.ask(Cmd::Disconnect).await?
    }
    /// Sends one line and waits for `ok` (or `error:`). It is part of no work:
    /// neither an earlier stop nor a hold refuses it. Operations use
    /// [`Self::send_line_since`].
    pub async fn send_line(&self, line: impl Into<String>, timeout: Duration) -> Result<Reply> {
        self.send_line_since(line, timeout, None).await
    }
    /// [`Self::send_line`] for a line of some longer work: refused when a stop, a
    /// reset, an alarm or a lost link came since that work began.
    pub async fn send_line_since(&self, line: impl Into<String>, timeout: Duration, since: Since) -> Result<Reply> {
        let line = line.into();
        if let Some(bad) = crate::safety::hidden_command(&line) {
            bail!("the line was not sent, because {bad} in it would act as a command of its own; remove it");
        }
        let fut = self.ask(|tx| Cmd::Line(line.clone(), since, tx));
        match tokio::time::timeout(timeout, fut).await {
            Ok(r) => r?,
            Err(_) => Err(NoAnswer(line).into()),
        }
    }
    pub async fn load(&self, job: JobSpec) -> Result<()> {
        self.ask(|tx| Cmd::Load(job, tx)).await
    }
    pub async fn unload(&self) -> Result<()> {
        self.cmd.send(Cmd::Unload).await.map_err(|_| anyhow!("controller task stopped"))
    }
    pub async fn run(&self, opts: RunOptions) -> Result<()> {
        self.run_since(opts, None).await
    }
    pub async fn run_since(&self, opts: RunOptions, since: Since) -> Result<()> {
        self.ask(|tx| Cmd::Run(opts, since, tx)).await?
    }
    /// Feed hold. The hold byte goes out first, then the job state is updated.
    pub async fn pause(&self) -> Result<()> {
        self.realtime(rt::HOLD)?;
        self.ask(Cmd::Pause).await?
    }
    /// Pauses the job without a feed hold: no new lines are sent, and the
    /// lines already in the controller finish. Used for pause automations.
    pub async fn pause_soft(&self) -> Result<()> {
        self.ask(Cmd::Pause).await?
    }
    pub async fn resume(&self) -> Result<()> {
        self.resume_since(None).await
    }
    pub async fn resume_since(&self, since: Since) -> Result<()> {
        let mark = since.unwrap_or_else(|| self.mark());
        self.ask(|tx| Cmd::Resume(mark, tx)).await?
    }
    /// Cycle start without a job: ends a hold, unless one came after `since`.
    pub async fn release(&self, since: Since) -> Result<()> {
        self.require_link()?;
        let mark = since.unwrap_or_else(|| self.mark());
        self.ask(|tx| Cmd::Release(mark, tx)).await?
    }
    /// Now, as the beginning of some work.
    pub fn mark(&self) -> Mark {
        Mark { interruptions: self.state.borrow().interruptions, holds: self.holds.load(Ordering::SeqCst) }
    }
    /// Sets the firmware type if the controller did not identify itself.
    pub async fn set_firmware_if_unknown(&self, f: Firmware) -> Result<()> {
        self.ask(|tx| Cmd::SetFirmware(f, tx)).await
    }

    /// Writes every line sent and received (with times) to `path`; `None` stops.
    pub async fn trace(&self, path: Option<std::path::PathBuf>) -> Result<()> {
        self.ask(|tx| Cmd::Trace(path, tx)).await?
    }

    /// Stops the job, or any other move: feed hold, wait for the machine to come
    /// to rest, soft reset. Returns when the stop is on, not when it is done.
    pub async fn stop(&self) -> Result<()> {
        self.require_link()?;
        // Not counted as a hold: a resume asked for just before is accepted, and
        // the stop holds again behind it.
        self.rt.send(rt::HOLD).map_err(|_| anyhow!("controller task stopped"))?;
        self.ask(Cmd::Stop).await?
    }

    /// Waits until `pred` holds for the state, or times out.
    pub async fn wait_for(&self, timeout: Duration, pred: impl Fn(&MachineState) -> bool) -> Result<MachineState> {
        let mut rx = self.state.clone();
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            {
                let s = rx.borrow_and_update();
                if pred(&s) {
                    return Ok(s.clone());
                }
            }
            match tokio::time::timeout_at(deadline, rx.changed()).await {
                Ok(Ok(())) => {}
                Ok(Err(_)) => bail!("controller stopped"),
                Err(_) => bail!("timed out"),
            }
        }
    }
}

/// The board answered a line with `error:N`. Any other failure means that the
/// line may be lost: a reset, a stop, a lost link or a timeout.
#[derive(Debug)]
pub struct LineRefused(String);

impl std::fmt::Display for LineRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LineRefused {}

/// A line went out and the board did not answer in time: it can still run it.
#[derive(Debug)]
pub struct NoAnswer(String);

impl std::fmt::Display for NoAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "timed out waiting for reply to `{}`", self.0)
    }
}
impl std::error::Error for NoAnswer {}

#[derive(Debug)]
enum SentKind {
    User(Option<oneshot::Sender<Result<Reply>>>, Vec<String>),
    Internal,
    /// A job line: index into the job's send list.
    Job(usize),
}

struct Sent {
    len: usize,
    text: String,
    kind: SentKind,
    polls: PollMark,
}

/// M0 or M1 (program pause) in a cleaned line.
fn is_program_pause(t: &str) -> bool {
    t.split(|c: char| !c.is_ascii_alphanumeric() && c != '.').any(|w| {
        let w = w.to_ascii_uppercase();
        w.strip_prefix('M').and_then(|n| n.parse::<f64>().ok()).is_some_and(|n| n == 0.0 || n == 1.0)
    })
}

struct ActiveJob {
    spec: JobSpec,
    /// Lines to send: (1-based source line, text).
    queue: Vec<(usize, String)>,
    next: usize,
    acked: usize,
    started: Option<Instant>,
    paused_at: Option<Instant>,
    paused_total: Duration,
    /// Waiting for the sync after an M6 before pausing.
    tc_wait: Option<(u32, usize)>,
    /// Send `$C` at the end to leave check mode.
    check_mode: bool,
    finishing_since: Option<Instant>,
}

/// A disconnect on its way: look at the machine, stop it if it needs that, wait
/// until the board answers after the reset, then close the link.
struct Closing {
    replies: Vec<oneshot::Sender<Result<()>>>,
    since: Instant,
    step: CloseStep,
    /// A reset went out without a look at the machine: nobody saw it stop.
    blind: bool,
}

enum CloseStep {
    /// This many reports can still be older than the disconnect.
    Look(u64),
    /// A report from after the disconnect came.
    Judge,
    /// The machine is being stopped.
    Stop,
    /// The reset went out at this time.
    Reset(Instant),
}

/// What a disconnect does next.
enum CloseNext {
    Wait,
    Stop,
    JudgeAgain,
    ResetNow,
    Close { seen_at_rest: bool },
}

struct Actor {
    state_tx: watch::Sender<MachineState>,
    ev: broadcast::Sender<Event>,
    st: MachineState,
    writer: Option<Writer>,
    conn_gen: u64,
    rx_tx: mpsc::UnboundedSender<Rx>,
    rx_rx: Option<mpsc::UnboundedReceiver<Rx>>,
    sent: VecDeque<Sent>,
    pending: VecDeque<(String, SentKind)>,
    buffered: usize,
    rx_limit: usize,
    job: Option<ActiveJob>,
    connect_reply: Option<(oneshot::Sender<Result<()>>, Instant)>,
    handshake: u8,
    last_status: Instant,
    /// The last status report; `last_status` is that of any line.
    last_report: Instant,
    /// The last banner of the board.
    welcomed: Option<Instant>,
    polls: StatusPolls,
    /// A stop that waits for the machine to come to rest. Nothing new is sent
    /// until then: the reset would hit it in motion.
    stop: Option<PendingStop>,
    /// A disconnect that waits until the machine is at rest.
    closing: Option<Closing>,
    /// The settings and modes of the board are not read yet: it moved or was on
    /// hold when the link was made. They are read at rest.
    board_unread: bool,
    /// When `$C` was last accepted. Leaving check mode restarts the board.
    check_mode_switched: Option<Instant>,
    holds: Arc<AtomicU64>,
    /// When the last feed hold went out, and how many reports from before it can
    /// still come. Until one from after it arrives, the state shown is too old.
    hold_sent: Option<(Instant, u64)>,
    /// When the last soft reset went out, until the banner of the board. Lines
    /// wait until then: the board could drop them, or run them unanswered.
    restarting: Option<Instant>,
    /// Work offset before a soft reset without a job, until a `$G` shows the one
    /// after it. After a job the service selects the job's offset again.
    wcs_before_reset: Option<String>,
    reset_sent: bool,
    want_hold: bool,
    dirty: bool,
    trace: Option<std::fs::File>,
    /// Task that reads from the controller. It owns the read half of the
    /// port, so it must be stopped for the port to close.
    reader: Option<tokio::task::JoinHandle<()>>,
    /// An alarm came while a homing command waited for its reply.
    homing_alarm: bool,
    /// A homing the board runs by itself (no `$H` of ours waits): whether
    /// its homed flag was on in the report before the Home state began.
    home_began_homed: Option<bool>,
    /// When a job was resumed with cycle start, until the controller reports
    /// a state other than Hold. A status report already on its way still says
    /// Hold; it must not count as an M0/M1 pause.
    resumed_at: Option<Instant>,
    units_due: UnitsDue,
}

const POLL: Duration = Duration::from_millis(200);
/// Silence after which the link counts as lost (milliseconds). Set from the
/// `status_timeout_s` setting; one daemon drives one machine.
static LOST_AFTER_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(5000);

/// Sets how long the controller may stay silent before the link counts as lost.
pub fn set_lost_after(d: Duration) {
    LOST_AFTER_MS.store(d.as_millis().clamp(2000, 120_000) as u64, std::sync::atomic::Ordering::Relaxed);
}

fn lost_after() -> Duration {
    Duration::from_millis(LOST_AFTER_MS.load(std::sync::atomic::Ordering::Relaxed))
}

/// Longest silence allowed while a homing command (`$H`, `$HX`, ...) waits for
/// its reply. Classic Grbl boards (TwoTrees TTC450 Ultra) send no status
/// reports while they home, so the normal limit would drop the link mid-cycle.
/// Matches the `home` operation's reply timeout.
const HOMING_SILENCE_MAX: Duration = Duration::from_secs(180);
/// Silence after `$H` that shows the board is homing. Ten unanswered polls: a
/// board that only moves answers each one.
const HOMING_SILENCE_MIN: Duration = Duration::from_secs(2);

/// Longest wait for the banner after a soft reset. A board that sends none gets
/// the lines after it.
const RESTART_MAX: Duration = Duration::from_secs(3);

/// After a resume, how long Hold reports count as old ones sent before the
/// cycle start landed. A real M0/M1 hold lasts longer and is caught after.
const STALE_HOLD_AFTER_RESUME: Duration = Duration::from_millis(1500);

/// `$I` answered like classic Grbl 1.1: a version, and `[OPT:]` with exactly
/// three fields (grblHAL adds more, and says `[FIRMWARE:grblHAL]`).
fn classic_grbl_info(c: &crate::state::Connection) -> bool {
    c.version.as_deref().is_some_and(|v| !v.is_empty()) && c.options.as_deref().is_some_and(|o| o.split(',').count() == 3)
}

const BY_USER: &str = "disconnected by user";
/// Why a line of older work is refused.
pub(crate) const STOPPED: &str = "this was stopped, because a stop, a reset, an alarm or a lost link came after it began";
/// Why nothing is sent in a hold: the board would carry it out after Resume.
pub(crate) const ON_HOLD: &str = "the machine is on hold and takes no commands; resume it, or stop it (a stop also turns the spindle off)";
/// A board that answers no `?` for this long after a hold (homing) will not
/// report it any more.
const HOLD_REPORT_MAX: Duration = Duration::from_secs(3);

/// Why a stop without a link is an error.
pub(crate) const NO_LINK: &str = "not connected to the machine, so nothing was sent; if it moves or its spindle turns, use its emergency button";
/// Grbl: this command needs a machine at rest.
const ERROR_NOT_IDLE: u32 = 8;
/// A disconnect hears nothing from the board for this long: it resets blindly.
const CLOSE_SILENT_MAX: Duration = Duration::from_secs(3);
/// Longest wait of a disconnect for the machine to come to rest. Longer than the
/// fallback of a stop, which ends nearly every stop before this.
const CLOSE_REST_MAX: Duration = Duration::from_secs(15);

/// Why nothing new starts while a stop waits for its reset.
pub(crate) const STOPPING: &str = "the machine is stopping; wait until it has stopped";

/// `$H` or a single-axis homing command (`$HX`, `$HY`, ...).
fn is_homing_line(t: &str) -> bool {
    let t = crate::safety::board_text(t);
    t == "$H" || (t.len() == 3 && t.starts_with("$H") && "XYZABC".contains(&t[2..]))
}

/// What the board must tell again after `$13` changed.
#[derive(Default)]
struct UnitsDue {
    report: bool,
    offsets: bool,
}

impl Actor {
    fn new(state_tx: watch::Sender<MachineState>, ev: broadcast::Sender<Event>, holds: Arc<AtomicU64>) -> Self {
        let (rx_tx, rx_rx) = mpsc::unbounded_channel();
        Actor {
            state_tx,
            ev,
            st: MachineState::default(),
            writer: None,
            conn_gen: 0,
            rx_tx,
            rx_rx: Some(rx_rx),
            sent: VecDeque::new(),
            pending: VecDeque::new(),
            buffered: 0,
            rx_limit: 127,
            job: None,
            connect_reply: None,
            handshake: 0,
            last_status: Instant::now(),
            last_report: Instant::now(),
            welcomed: None,
            polls: StatusPolls::default(),
            stop: None,
            closing: None,
            board_unread: false,
            check_mode_switched: None,
            holds,
            hold_sent: None,
            restarting: None,
            wcs_before_reset: None,
            reset_sent: false,
            want_hold: false,
            dirty: false,
            trace: None,
            reader: None,
            homing_alarm: false,
            home_began_homed: None,
            resumed_at: None,
            units_due: UnitsDue::default(),
        }
    }

    fn emit(&mut self, e: Event) {
        if let (Some(f), Event::Console { dir, text }) = (self.trace.as_mut(), &e) {
            use std::io::Write;
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
            let _ = writeln!(f, "{t} {} {text}", if dir == "out" { ">" } else { "<" });
        }
        let _ = self.ev.send(e);
    }

    fn trace_status(&mut self, line: &str) {
        if let Some(f) = self.trace.as_mut() {
            use std::io::Write;
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
            let _ = writeln!(f, "{t} < {line}");
        }
    }

    fn publish(&mut self) {
        self.st.stopping = self.ending();
        if let Some(j) = &self.job {
            let el = j
                .started
                .map(|s| {
                    let now = j.paused_at.unwrap_or_else(Instant::now);
                    now.duration_since(s).saturating_sub(j.paused_total).as_secs_f64()
                })
                .unwrap_or(0.0);
            self.st.job.elapsed_seconds = el;
            self.st.job.sent = j.next;
            self.st.job.acked = j.acked;
            if j.acked > 0 {
                self.st.job.current_line = j.queue[j.acked - 1].0;
            }
            if j.spec.estimated_seconds > 0.0 && !j.queue.is_empty() {
                let frac = j.acked as f64 / j.queue.len() as f64;
                self.st.job.remaining_seconds = Some((j.spec.estimated_seconds * (1.0 - frac)).max(0.0));
            }
        }
        self.state_tx.send_replace(self.st.clone());
        self.dirty = false;
    }

    async fn run(mut self, mut cmd_rx: mpsc::Receiver<Cmd>, mut rt_rx: mpsc::UnboundedReceiver<u8>) {
        let mut rx_rx = self.rx_rx.take().unwrap();
        let mut tick = tokio::time::interval(POLL);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                biased;
                Some(b) = rt_rx.recv() => {
                    if b == rt::RESUME && self.ending() {
                        // It could start the machine just before the reset.
                        self.emit(Event::Console { dir: "info".into(), text: "cycle start ignored: the machine is stopping".into() });
                    } else {
                        self.write_rt(b).await;
                    }
                }
                Some(rx) = rx_rx.recv() => {
                    match rx {
                        Rx::Line(g, l) if g == self.conn_gen => self.on_line(l).await,
                        Rx::Closed(g, why) if g == self.conn_gen => self.on_closed(why),
                        _ => {}
                    }
                }
                c = cmd_rx.recv() => {
                    match c {
                        Some(c) => self.on_cmd(c).await,
                        None => break,
                    }
                }
                _ = tick.tick() => self.on_tick().await,
            }
            if self.want_hold {
                self.want_hold = false;
                self.write_rt(rt::HOLD).await;
            }
            self.advance_close().await;
            self.pump().await;
            if self.dirty {
                self.publish();
            }
        }
    }

    async fn write_raw(&mut self, bytes: &[u8]) -> bool {
        let Some(w) = self.writer.as_mut() else { return false };
        let ok = match tokio::time::timeout(Duration::from_secs(2), async {
            w.write_all(bytes).await?;
            w.flush().await
        })
        .await
        {
            Ok(Ok(())) => true,
            Ok(Err(e)) => {
                self.on_closed(format!("write failed: {e}"));
                false
            }
            Err(_) => {
                self.on_closed("write timed out".into());
                false
            }
        };
        ok
    }

    async fn write_rt(&mut self, b: u8) {
        if self.writer.is_none() {
            return;
        }
        if matches!(b, rt::STATUS | rt::STATUS_FULL) {
            self.polls.ask();
        }
        if b != rt::STATUS {
            self.emit(Event::Console { dir: "out".into(), text: rt_name(b).into() });
        }
        match b {
            // These must also end what has not reached the board yet.
            rt::JOG_CANCEL => self.drop_pending("jog cancel", |line| line.starts_with("$J=")),
            rt::HOLD if self.restarting.is_some() => self.drop_pending("feed hold", |_| true),
            _ => {}
        }
        match b {
            rt::HOLD => self.hold_sent = Some((Instant::now(), self.polls.open())),
            rt::RESUME | rt::RESET => self.hold_sent = None,
            _ => {}
        }
        self.write_raw(&[b]).await;
        if b == rt::RESET {
            let wcs = if self.st.job_active() { None } else { self.st.active_wcs() };
            self.after_reset("soft reset");
            if self.writer.is_some() {
                self.restarting = Some(Instant::now());
                self.wcs_before_reset = wcs;
            }
        }
    }

    /// Fails the lines that still wait in xsender and match `which`.
    fn drop_pending(&mut self, why: &str, which: impl Fn(&str) -> bool) {
        let (dropped, kept) = std::mem::take(&mut self.pending).into_iter().partition(|(line, _)| which(line));
        self.pending = kept;
        let dropped: VecDeque<(String, SentKind)> = dropped;
        for (_, kind) in dropped {
            if let SentKind::User(Some(tx), _) = kind {
                let _ = tx.send(Err(anyhow!("not sent: {why}")));
            }
        }
    }

    /// A stop or a disconnect is on: nothing new may start.
    fn ending(&self) -> bool {
        self.stop.is_some() || self.closing.is_some()
    }

    /// Whatever pauses the job, an older resume must not end it.
    fn pause_job(&mut self) {
        self.holds.fetch_add(1, Ordering::SeqCst);
        self.st.job.state = JobState::Paused;
    }

    /// Ends the work in hand: later lines of it are refused.
    fn interrupt(&mut self) {
        self.st.interruptions += 1;
        self.dirty = true;
    }

    /// Why work that began at `since` must not go on, if so.
    fn over(&self, since: Since) -> Option<anyhow::Error> {
        since.filter(|m| m.interruptions != self.st.interruptions).map(|_| anyhow!("{STOPPED}"))
    }

    /// Why a resume or a release asked for at `mark` must not go out, if so.
    fn no_resume(&self, mark: Mark) -> Option<anyhow::Error> {
        self.over(Some(mark)).or_else(|| (mark.holds != self.holds.load(Ordering::SeqCst)).then(|| anyhow!("not resumed, because a hold came after it")))
    }

    /// The board is on hold, or will be once it reads the hold already sent.
    fn on_hold(&self) -> bool {
        self.hold_sent.is_some_and(|(at, _)| at.elapsed() < HOLD_REPORT_MAX) || self.st.on_hold()
    }

    fn after_reset(&mut self, why: &str) {
        self.interrupt();
        // The controller drops its buffer on reset: fail everything in flight.
        self.homing_alarm = false;
        self.resumed_at = None;
        // A stop still waiting has its reset now.
        self.stop = None;
        self.restarting = None;
        self.wcs_before_reset = None;
        for s in self.sent.drain(..) {
            if let SentKind::User(Some(tx), _) = s.kind {
                let _ = tx.send(Err(anyhow!("controller reset ({why}) before reply")));
            }
        }
        for (_, k) in self.pending.drain(..) {
            if let SentKind::User(Some(tx), _) = k {
                let _ = tx.send(Err(anyhow!("controller reset ({why})")));
            }
        }
        self.buffered = 0;
        self.dirty = true;
        // While a disconnect waits, the job ends with the link: only then it is
        // known whether somebody saw the machine stop.
        if self.closing.is_none() || self.writer.is_none() {
            // Without a link nobody saw the stop end.
            let stopped = self.st.job.state == JobState::Stopping && self.writer.is_some();
            self.end_job(if stopped { JobState::Stopped } else { JobState::Failed }, format!("job ended by {why}"));
        }
    }

    /// Ends the job in hand, if there is one.
    fn end_job(&mut self, end: JobState, why: String) {
        if !matches!(self.st.job.state, JobState::Running | JobState::Paused | JobState::Stopping) {
            return;
        }
        let Some(j) = &mut self.job else { return };
        j.paused_at.get_or_insert_with(Instant::now);
        self.st.job.state = end;
        self.st.job.message = Some(why);
        self.st.job.pause_reason = None;
        self.emit(Event::Job { state: end, message: self.st.job.message.clone() });
        self.dirty = true;
    }

    fn on_closed(&mut self, why: String) {
        if self.writer.is_none() {
            return;
        }
        self.writer = None;
        // Stop the reader too, or it keeps the port open and a reconnect
        // fails with "Device or resource busy".
        if let Some(h) = self.reader.take() {
            h.abort();
        }
        self.conn_gen += 1;
        let was = self.st.connection.state;
        self.after_reset("connection lost");
        self.st.connection.state = ConnState::Disconnected;
        self.st.connection.last_error = Some(why.clone());
        self.st.status.state = "Disconnected".into();
        if let Some((tx, _)) = self.connect_reply.take() {
            let _ = tx.send(Err(anyhow!("connection closed: {why}")));
        }
        for tx in self.closing.take().into_iter().flat_map(|c| c.replies) {
            let _ = tx.send(Err(anyhow!("the link broke before the machine was seen at rest ({why}); it can still move or its spindle can turn, so use its emergency button")));
        }
        if was != ConnState::Disconnected {
            self.emit(Event::Connection { state: ConnState::Disconnected, message: Some(why) });
        }
        self.dirty = true;
    }

    async fn on_cmd(&mut self, c: Cmd) {
        match c {
            Cmd::Connect(target, reply) => {
                if self.writer.is_some() {
                    let _ = reply.send(Err(anyhow!("already connected; disconnect first")));
                    return;
                }
                self.st = MachineState { job: std::mem::take(&mut self.st.job), interruptions: self.st.interruptions + 1, full_homings: self.st.full_homings, position_alarms: self.st.position_alarms, ..Default::default() };
                self.units_due = UnitsDue::default();
                self.home_began_homed = None;
                self.st.connection.state = ConnState::Connecting;
                self.st.connection.target = Some(target.clone());
                self.dirty = true;
                match transport::open(&target).await {
                    Ok((r, w)) => {
                        self.conn_gen += 1;
                        let g = self.conn_gen;
                        let tx = self.rx_tx.clone();
                        self.reader = Some(tokio::spawn(async move {
                            let mut br = BufReader::new(r);
                            let mut buf = Vec::new();
                            loop {
                                buf.clear();
                                match br.read_until(b'\n', &mut buf).await {
                                    Ok(0) => {
                                        let _ = tx.send(Rx::Closed(g, "connection closed by controller".into()));
                                        break;
                                    }
                                    Ok(_) => {
                                        let s = String::from_utf8_lossy(&buf).trim().to_string();
                                        if !s.is_empty() && tx.send(Rx::Line(g, s)).is_err() {
                                            break;
                                        }
                                    }
                                    Err(e) if e.kind() == std::io::ErrorKind::TimedOut => continue,
                                    Err(e) => {
                                        let _ = tx.send(Rx::Closed(g, format!("read failed: {e}")));
                                        break;
                                    }
                                }
                            }
                        }));
                        self.writer = Some(w);
                        self.handshake = 0;
                        self.board_unread = false;
                        self.reset_sent = false;
                        self.last_status = Instant::now();
                        self.polls = StatusPolls::default();
                        self.connect_reply = Some((reply, Instant::now()));
                        self.emit(Event::Connection { state: ConnState::Connecting, message: Some(target.to_string()) });
                        self.write_raw(b"\n").await;
                        self.write_rt(rt::STATUS).await;
                    }
                    Err(e) => {
                        self.st.connection.state = ConnState::Disconnected;
                        self.st.connection.last_error = Some(format!("{e:#}"));
                        let _ = reply.send(Err(e));
                    }
                }
            }
            Cmd::SetFirmware(f, reply) => {
                if self.st.connection.firmware.is_none() {
                    if classic_grbl_info(&self.st.connection) {
                        // `$I` answered like classic Grbl: a version and the
                        // three-field `[OPT:codes,blocks,rx]`, no grblHAL tag.
                        self.st.connection.firmware = Some(Firmware::Grbl);
                        self.st.connection.firmware_assumed = false;
                    } else {
                        self.st.connection.firmware = Some(f);
                        self.st.connection.firmware_assumed = true;
                    }
                    self.publish();
                }
                let _ = reply.send(());
            }
            Cmd::Trace(path, reply) => {
                let r = match path {
                    Some(p) => {
                        if let Some(d) = p.parent() {
                            let _ = std::fs::create_dir_all(d);
                        }
                        std::fs::OpenOptions::new().create(true).append(true).open(&p).map(|f| self.trace = Some(f)).map_err(|e| anyhow!("open {}: {e}", p.display()))
                    }
                    None => {
                        self.trace = None;
                        Ok(())
                    }
                };
                let _ = reply.send(r);
            }
            Cmd::Disconnect(reply) => {
                if self.writer.is_none() {
                    let _ = reply.send(Ok(()));
                } else if self.st.status.seq == 0 {
                    // Nothing was ever heard from it: maybe not even a machine.
                    self.on_closed(BY_USER.into());
                    let _ = reply.send(Ok(()));
                } else if let Some(closing) = &mut self.closing {
                    closing.replies.push(reply);
                } else {
                    self.closing = Some(Closing { replies: vec![reply], since: Instant::now(), step: CloseStep::Look(self.polls.open()), blind: false });
                    self.dirty = true;
                    self.write_rt(rt::STATUS).await;
                }
            }
            Cmd::Line(line, since, reply) => {
                if self.writer.is_none() || self.st.connection.state != ConnState::Connected {
                    let _ = reply.send(Err(anyhow!("not connected")));
                    return;
                }
                if self.ending() {
                    let _ = reply.send(Err(anyhow!("{STOPPING}")));
                    return;
                }
                if self.st.job.state == JobState::Running {
                    let _ = reply.send(Err(anyhow!("a job is running; pause or stop it first")));
                    return;
                }
                let line = line.trim().to_string();
                if crate::safety::asks_for_inches(&line) {
                    let _ = reply.send(Err(anyhow!("xsender works in millimetres only, so `{line}` was not sent")));
                    return;
                }
                let old = self.over(since).filter(|_| !crate::safety::is_question_or_setting(&line));
                let held = since.is_some() && self.on_hold();
                if let Some(no) = old.or_else(|| held.then(|| anyhow!("{ON_HOLD}"))) {
                    let _ = reply.send(Err(no));
                    return;
                }
                if line.len() + 1 > self.rx_limit {
                    let _ = reply.send(Err(anyhow!("line longer than controller buffer")));
                    return;
                }
                self.pending.push_back((line, SentKind::User(Some(reply), vec![])));
            }
            Cmd::Load(spec, reply) => {
                let _ = reply.send(());
                if self.st.job_active() {
                    return;
                }
                self.st.job = JobStatus {
                    state: JobState::Loaded,
                    name: Some(spec.name.clone()),
                    total_lines: spec.lines.len(),
                    estimated_seconds: spec.estimated_seconds,
                    ..Default::default()
                };
                self.job = Some(ActiveJob {
                    spec,
                    queue: vec![],
                    next: 0,
                    acked: 0,
                    started: None,
                    paused_at: None,
                    paused_total: Duration::ZERO,
                    tc_wait: None,
                    check_mode: false,
                    finishing_since: None,
                });
                self.dirty = true;
            }
            Cmd::Unload => {
                if !self.st.job_active() {
                    self.job = None;
                    self.st.job = JobStatus::default();
                    self.dirty = true;
                }
            }
            Cmd::Run(opts, since, reply) => {
                let r = match self.over(since) {
                    Some(no) => Err(no),
                    None => self.start_job(opts),
                };
                let _ = reply.send(r);
            }
            Cmd::Pause(reply) => {
                let r = if self.st.job.state == JobState::Running {
                    self.pause_job();
                    self.st.job.pause_reason = Some(PauseReason::User);
                    if let Some(j) = &mut self.job {
                        j.paused_at = Some(Instant::now());
                    }
                    self.emit(Event::Job { state: JobState::Paused, message: Some("paused by user".into()) });
                    self.dirty = true;
                    Ok(())
                } else {
                    // Hold was still sent: it is a safe no-op when nothing moves.
                    Ok(())
                };
                let _ = reply.send(r);
            }
            Cmd::Release(mark, reply) => {
                let r = if self.ending() {
                    Err(anyhow!("{STOPPING}"))
                } else if let Some(no) = self.no_resume(mark) {
                    Err(no)
                } else {
                    self.write_rt(rt::RESUME).await;
                    Ok(())
                };
                let _ = reply.send(r);
            }
            Cmd::Resume(mark, reply) => {
                let r = match self.no_resume(mark) {
                    Some(no) => Err(no),
                    None => self.resume_job().await,
                };
                let _ = reply.send(r);
            }
            Cmd::Stop(reply) => {
                let linked = self.writer.is_some();
                self.request_stop().await;
                // The reply says that the stop is on: the state must show it.
                self.publish();
                let _ = reply.send(if linked { Ok(()) } else { Err(anyhow!("{NO_LINK}")) });
            }
        }
    }

    fn start_job(&mut self, opts: RunOptions) -> Result<()> {
        if self.st.connection.state != ConnState::Connected {
            bail!("not connected");
        }
        if self.ending() {
            bail!("{STOPPING}");
        }
        if self.restarting.is_some() {
            bail!("the machine is restarting; try again");
        }
        if self.st.job_active() {
            bail!("a job is already running");
        }
        if self.st.status.state != "Idle" {
            bail!("machine must be Idle to start a job (now {})", self.st.status.state);
        }
        if self.on_hold() {
            bail!("{ON_HOLD}");
        }
        if !self.sent.is_empty() || !self.pending.is_empty() {
            bail!("commands still in progress; try again");
        }
        let Some(job) = self.job.as_mut() else { bail!("no file loaded") };
        let start = opts.start_line.max(1);
        crate::safety::check_program_text(&job.spec.lines, start)?;
        let mut queue: Vec<(usize, String)> = vec![];
        if opts.check_mode {
            queue.push((0, "$C".into()));
        }
        for p in &opts.preamble {
            queue.push((start, p.clone()));
        }
        for (i, raw) in job.spec.lines.iter().enumerate().skip(start - 1) {
            let line_no = i + 1;
            let clean = xsender_gcode::clean_line(raw);
            if clean.is_empty() {
                continue;
            }
            let b = xsender_gcode::parse_line(&clean);
            if b.has_code('M', 6.0) {
                match &opts.tool_change {
                    ToolChangeMode::Passthrough => queue.push((line_no, clean)),
                    ToolChangeMode::Ignore => {
                        let rest = strip_m6(&clean);
                        if !rest.is_empty() {
                            queue.push((line_no, rest));
                        }
                    }
                    ToolChangeMode::Pause | ToolChangeMode::PauseAndSend => {
                        let rest = if opts.tool_change == ToolChangeMode::PauseAndSend { clean.clone() } else { strip_m6(&clean) };
                        if !rest.is_empty() {
                            queue.push((line_no, rest));
                        }
                        // Marker: the actor turns this into a sync + pause.
                        queue.push((line_no, format!("\u{1}TC{}", b.get('T').map(|t| t as u32).unwrap_or(0))));
                    }
                    ToolChangeMode::Code { gcode } => {
                        let rest = strip_m6(&clean);
                        if !rest.is_empty() {
                            queue.push((line_no, rest));
                        }
                        for l in gcode.lines() {
                            let c = xsender_gcode::clean_line(l);
                            if let Some(bad) = crate::safety::hidden_command(&c) {
                                bail!("the job did not start, because {bad} in the tool change code would act as a command of its own; remove it");
                            }
                            if !c.is_empty() {
                                queue.push((line_no, c));
                            }
                        }
                    }
                }
                continue;
            }
            if clean.len() + 1 > self.rx_limit {
                bail!("line {line_no} is longer than the controller buffer ({} bytes)", self.rx_limit);
            }
            let starts_spindle = b.has_code('M', 3.0) || b.has_code('M', 4.0);
            queue.push((line_no, clean));
            // Let the spindle reach speed (not in laser mode: M3/M4 there is beam power).
            if let (true, Some(d)) = (starts_spindle && !opts.check_mode, opts.spindle_dwell) {
                queue.push((line_no, format!("G4 P{}", xsender_gcode::fmt_num(d))));
            }
        }
        if opts.check_mode {
            queue.push((0, "$C".into()));
        }
        job.queue = queue;
        job.next = 0;
        job.acked = 0;
        job.started = Some(Instant::now());
        job.paused_at = None;
        job.paused_total = Duration::ZERO;
        job.tc_wait = None;
        job.check_mode = opts.check_mode;
        job.finishing_since = None;
        self.st.job.state = JobState::Running;
        self.st.job.start_line = start;
        self.st.job.check_mode = opts.check_mode;
        self.st.job.sent = 0;
        self.st.job.acked = 0;
        self.st.job.errors.clear();
        self.st.job.pause_reason = None;
        self.st.job.message = None;
        self.st.job.remaining_seconds = None;
        self.emit(Event::Job { state: JobState::Running, message: Some(format!("started at line {start}")) });
        self.dirty = true;
        Ok(())
    }

    /// The board is homing for certain: `$H` is the oldest line without an
    /// answer, and the board says so or has gone silent. A `$H` that waits
    /// behind moves does not count: a board that moves keeps reporting.
    fn homing_now(&self) -> bool {
        self.sent.front().is_some_and(|s| is_homing_line(&s.text))
            && (self.st.status.state == "Home" || self.last_status.elapsed() > HOMING_SILENCE_MIN)
    }

    /// Starts a stop; the first feed hold is already out. A second stop changes
    /// nothing: the first one still waits for the machine to come to rest.
    async fn request_stop(&mut self) {
        if self.writer.is_none() || self.stop.is_some() {
            return;
        }
        let running = self.st.job.state == JobState::Running;
        let job = running || self.st.job.state == JobState::Paused;
        // First the state, then the bytes: a write that fails closes the link,
        // and that must end this stop too.
        // Before the link ends, only a reset is sure to turn the spindle off.
        self.stop = Some(PendingStop::new(self.polls.open(), job || self.closing.is_some(), &self.st.status.state));
        self.interrupt();
        if job {
            self.st.job.state = JobState::Stopping;
        }
        self.dirty = true;
        // Once more: a cycle start can have come in behind the first hold.
        self.write_rt(rt::HOLD).await;
        if !running {
            // grblHAL ignores a feed hold while it jogs.
            self.write_rt(rt::JOG_CANCEL).await;
        }
    }

    /// Takes the next step of a waiting stop.
    async fn advance_stop(&mut self) {
        let Some(stop) = &self.stop else { return };
        let seen = Seen {
            state: &self.st.status.state,
            substate: self.st.status.substate,
            homing: self.homing_now(),
            lines_waiting: !self.sent.is_empty() || !self.pending.is_empty(),
            locked: self.st.alarm.as_ref().is_some_and(|a| matches!(a.code, 1 | 2)),
        };
        match stop.next(&seen, Instant::now()) {
            Next::Wait => {}
            Next::Hold => self.write_rt(rt::HOLD).await,
            Next::CancelJog => self.write_rt(rt::JOG_CANCEL).await,
            Next::Reset => {
                let job = self.st.job.state == JobState::Stopping;
                // Ends the stop, and the job with it.
                self.write_rt(rt::RESET).await;
                if job {
                    self.st.job.message = Some("stopped by user".into());
                }
                self.dirty = true;
            }
            Next::Done => {
                self.stop = None;
                self.dirty = true;
            }
        }
    }

    /// The machine has work that only a stop ends, whatever the last report says.
    fn has_work(&self) -> bool {
        let mut waiting = self.sent.iter().map(|s| &s.text).chain(self.pending.iter().map(|(line, _)| line));
        self.st.job_active() || waiting.any(|line| !crate::safety::is_question_or_setting(line))
    }

    /// The last report shows no move, no hold and no spindle.
    fn rests(&self) -> bool {
        let st = &self.st.status;
        let spindle = st.spindle_rpm > 0.0 || st.accessories.spindle_cw || st.accessories.spindle_ccw;
        matches!(st.state.as_str(), "Idle" | "Alarm" | "Check" | "Sleep") && !spindle
    }

    fn next_of_close(&self, closing: &Closing) -> CloseNext {
        let silent = self.last_status.max(closing.since).elapsed() > CLOSE_SILENT_MAX;
        let too_long = closing.since.elapsed() > CLOSE_REST_MAX;
        match closing.step {
            CloseStep::Look(_) | CloseStep::Judge | CloseStep::Stop if too_long => CloseNext::ResetNow,
            CloseStep::Look(_) | CloseStep::Judge if self.stop.is_some() || self.has_work() => CloseNext::Stop,
            CloseStep::Look(_) if silent => CloseNext::ResetNow,
            CloseStep::Look(_) => CloseNext::Wait,
            CloseStep::Judge if self.rests() => CloseNext::Close { seen_at_rest: true },
            CloseStep::Judge => CloseNext::Stop,
            // It ended without a reset of ours: in an alarm the spindle can be on.
            CloseStep::Stop if self.stop.is_none() => CloseNext::JudgeAgain,
            CloseStep::Stop if silent => CloseNext::ResetNow,
            CloseStep::Stop => CloseNext::Wait,
            CloseStep::Reset(_) if self.restarting.is_some() => CloseNext::Wait,
            // Its banner, or a report from after the reset. Any other line proves nothing.
            CloseStep::Reset(at) => CloseNext::Close { seen_at_rest: self.welcomed.is_some_and(|t| t > at) || (self.last_report > at && self.rests()) },
        }
    }

    /// Takes the next step of a disconnect.
    async fn advance_close(&mut self) {
        let Some(mut closing) = self.closing.take() else { return };
        if let Some(at) = self.restarting {
            closing.step = CloseStep::Reset(at);
        }
        let next = self.next_of_close(&closing);
        match next {
            CloseNext::Close { seen_at_rest } => {
                // Else the end of the link ends it as failed. A blind reset can
                // come in a move, and then the position is not known either.
                if seen_at_rest && !closing.blind {
                    self.end_job(JobState::Stopped, "stopped by user".into());
                }
                self.on_closed(BY_USER.into());
                for tx in closing.replies {
                    let _ = tx.send(if seen_at_rest { Ok(()) } else { Err(anyhow!("the machine did not answer, so nobody knows whether it stopped; if it moves or its spindle turns, use its emergency button")) });
                }
                return;
            }
            CloseNext::Stop => closing.step = CloseStep::Stop,
            CloseNext::JudgeAgain => closing.step = CloseStep::Judge,
            CloseNext::ResetNow => closing.blind = true,
            CloseNext::Wait => {}
        }
        // Back in its place first: a write that fails ends it with an error.
        self.closing = Some(closing);
        match next {
            CloseNext::Stop => self.request_stop().await,
            CloseNext::ResetNow => self.write_rt(rt::RESET).await,
            CloseNext::Wait | CloseNext::JudgeAgain | CloseNext::Close { .. } => {}
        }
    }

    async fn resume_job(&mut self) -> Result<()> {
        if self.ending() {
            bail!("{STOPPING}");
        }
        if self.st.job.state != JobState::Paused {
            // Plain cycle start for a held machine (e.g. after M0 outside a job).
            if self.st.status.state.starts_with("Hold") || self.st.status.state == "Door" {
                self.write_rt(rt::RESUME).await;
                return Ok(());
            }
            bail!("job is not paused");
        }
        let reason = self.st.job.pause_reason.clone();
        match reason {
            Some(PauseReason::ToolChange { .. }) => {
                if !self.sent.is_empty() || !self.pending.is_empty() {
                    bail!("wait for manual commands to finish before resuming");
                }
                if self.st.status.state != "Idle" {
                    bail!("machine must be Idle to resume after a tool change (now {})", self.st.status.state);
                }
            }
            _ => {
                self.write_rt(rt::RESUME).await;
                self.resumed_at = Some(Instant::now());
            }
        }
        if let Some(j) = &mut self.job {
            if let Some(p) = j.paused_at.take() {
                j.paused_total += p.elapsed();
            }
        }
        self.st.job.state = JobState::Running;
        self.st.job.pause_reason = None;
        self.emit(Event::Job { state: JobState::Running, message: Some("resumed".into()) });
        self.dirty = true;
        Ok(())
    }

    /// How long the controller may stay silent before the link counts as lost.
    fn silence_allowed(&self) -> Duration {
        if self.sent.iter().any(|s| is_homing_line(&s.text)) {
            HOMING_SILENCE_MAX.max(lost_after())
        } else {
            lost_after()
        }
    }

    async fn on_tick(&mut self) {
        if self.writer.is_none() {
            return;
        }
        self.write_rt(rt::STATUS).await;
        let silent = self.last_status.elapsed();
        if let Some((_, since)) = &self.connect_reply {
            let since = since.elapsed();
            if since > Duration::from_millis(2500) && !self.reset_sent && self.handshake == 0 {
                // No answer: maybe the controller is mid-boot or stuck. Soft reset once.
                self.reset_sent = true;
                self.write_raw(&[rt::RESET]).await;
            }
            if since > Duration::from_secs(10) && self.st.status.seq > 0 && silent < lost_after() {
                // It reports but answers no line: its planner is full of long
                // moves. A link is the only way to stop it from here.
                self.finish_handshake();
            } else if since > Duration::from_secs(10) {
                if let Some((tx, _)) = self.connect_reply.take() {
                    let _ = tx.send(Err(anyhow!("no reply from controller (is it Grbl/grblHAL, right baud rate?)")));
                }
                self.on_closed("handshake timed out".into());
            }
        } else if self.closing.is_none() && silent > self.silence_allowed() {
            // A disconnect has its own, shorter limits, and still tries a reset.
            self.on_closed(format!("no status report for {:.1}s", silent.as_secs_f64()));
            return;
        }
        if self.restarting.is_some_and(|t| t.elapsed() > RESTART_MAX) {
            self.restarted();
        }
        self.advance_stop().await;
        // Job bookkeeping that depends on time.
        let idle = self.st.status.state == "Idle";
        let mut finished = false;
        if let Some(j) = &mut self.job
            && self.st.job.state == JobState::Running
            && j.next >= j.queue.len()
            && self.sent.is_empty()
            && !j.queue.is_empty()
        {
            let since = *j.finishing_since.get_or_insert_with(Instant::now);
            if (idle || (j.check_mode && self.st.status.state == "Check")) && since.elapsed() > POLL {
                finished = true;
            }
        }
        if finished {
            self.st.job.state = JobState::Completed;
            self.st.job.remaining_seconds = Some(0.0);
            if let Some(j) = &mut self.job {
                j.paused_at = Some(Instant::now());
            }
            self.emit(Event::Job { state: JobState::Completed, message: None });
            self.dirty = true;
        }
        if self.st.job.state == JobState::Running {
            self.dirty = true; // keep elapsed time fresh
        }
    }

    /// Moves lines from the queues into the controller buffer while they fit.
    async fn pump(&mut self) {
        if self.writer.is_none() || self.ending() || self.restarting.is_some() {
            return;
        }
        loop {
            // Manual commands first (they only exist when no job is streaming).
            if let Some((text, _)) = self.pending.front() {
                let len = text.len() + 1;
                if self.buffered + len > self.rx_limit && !self.sent.is_empty() {
                    return;
                }
                let (text, kind) = self.pending.pop_front().unwrap();
                self.send_now(text, kind).await;
                continue;
            }
            if self.st.connection.state != ConnState::Connected || self.st.job.state != JobState::Running {
                return;
            }
            let Some(j) = self.job.as_mut() else { return };
            if j.tc_wait.is_some() || j.next >= j.queue.len() {
                return;
            }
            let (line_no, text) = j.queue[j.next].clone();
            if let Some(tool) = text.strip_prefix("\u{1}TC") {
                // Tool change: sync with a zero dwell, then pause when it is acknowledged.
                let tool: u32 = tool.parse().unwrap_or(0);
                if self.buffered + 6 > self.rx_limit {
                    return;
                }
                j.tc_wait = Some((tool, line_no));
                let idx = j.next;
                j.next += 1;
                self.send_now("G4 P0".into(), SentKind::Job(idx)).await;
                return;
            }
            let len = text.len() + 1;
            if self.buffered + len > self.rx_limit {
                return;
            }
            let idx = j.next;
            j.next += 1;
            self.send_now(text, SentKind::Job(idx)).await;
        }
    }

    async fn send_now(&mut self, text: String, kind: SentKind) {
        let len = text.len() + 1;
        self.buffered += len;
        self.emit(Event::Console { dir: "out".into(), text: text.clone() });
        let mut bytes = text.clone().into_bytes();
        bytes.push(b'\n');
        self.sent.push_back(Sent { len, text, kind, polls: self.polls.mark() });
        self.write_raw(&bytes).await;
        self.dirty = true;
    }

    /// The board is back from a soft reset: lines may go out again, behind the
    /// question for the work offset.
    fn restarted(&mut self) {
        self.restarting = None;
        // The reset dropped the questions that waited, if any did.
        self.board_unread |= self.st.settings.is_empty();
        if self.wcs_before_reset.is_some() {
            self.pending.push_front(("$G".into(), SentKind::Internal));
        }
        // The question for the zero point in the new units can be among them.
        if self.units_due.offsets {
            self.queue_internal("$#");
        }
    }

    fn queue_internal(&mut self, line: &str) {
        self.pending.push_back((line.to_string(), SentKind::Internal));
    }

    async fn on_line(&mut self, line: String) {
        // Any reply proves the link is alive (a busy controller may answer `?` late).
        self.last_status = Instant::now();
        let msg = protocol::parse_line(&line);
        if !matches!(msg, Incoming::Status(_)) {
            self.emit(Event::Console { dir: "in".into(), text: line.clone() });
        } else {
            self.trace_status(&line);
        }
        match msg {
            Incoming::Ok => self.on_ack(None),
            Incoming::Error(code) => self.on_ack(Some(code)),
            Incoming::Alarm(code) => {
                let h = codes::alarm(code);
                self.interrupt();
                self.st.alarm = Some(AlarmInfo { code, title: h.title.into(), help: h.help.into() });
                if matches!(code, 1 | 3 | 6 | 7 | 8 | 9 | 10) {
                    self.st.status.homed = false;
                }
                if codes::loses_position(code) {
                    self.st.position_alarms = PositionAlarms { count: self.st.position_alarms.count + 1, last: Some(code) };
                }
                if self.sent.iter().any(|s| is_homing_line(&s.text)) {
                    self.homing_alarm = true;
                }
                self.emit(Event::Alarm { code, title: h.title.into(), help: h.help.into() });
                if self.st.job_active() {
                    self.st.job.state = JobState::Failed;
                    self.st.job.message = Some(format!("ALARM:{code} {}", h.title));
                    self.st.job.pause_reason = None;
                    self.emit(Event::Job { state: JobState::Failed, message: self.st.job.message.clone() });
                }
                self.dirty = true;
            }
            Incoming::Status(s) => self.on_status(s).await,
            Incoming::Welcome { firmware, version } => {
                self.welcomed = Some(Instant::now());
                self.st.connection.firmware = Some(firmware);
                self.st.connection.version = Some(version);
                self.st.connection.firmware_assumed = false;
                let left_check_mode = self.check_mode_switched.take().is_some_and(|t| t.elapsed() < RESTART_MAX);
                if self.restarting.is_none() && left_check_mode && self.sent.is_empty() {
                    self.interrupt();
                } else if self.restarting.is_none() {
                    // Not the answer to a reset of ours: it restarted by itself. Its
                    // buffer is empty, and after a power dip its position is gone.
                    self.after_reset("controller restart");
                    self.st.status.homed = false;
                    // It is back in G54 and its default modes.
                    self.st.modal = None;
                    self.board_unread = true;
                    // While connecting, the next report starts the questions again.
                    self.handshake = 0;
                }
                self.restarted();
                self.dirty = true;
            }
            Incoming::Setting(n, v) => {
                let known = self.st.settings.contains_key(&n);
                let before = crate::safety::reports_inches(&self.st);
                self.st.settings.insert(n, v);
                if known && before != crate::safety::reports_inches(&self.st) {
                    self.units_changed();
                }
                self.collect(&line);
                self.dirty = true;
            }
            Incoming::Bracket { key, value } => {
                match key.as_str() {
                    "PRB" => {
                        if let Some((p, ok)) = protocol::parse_probe(&value) {
                            self.st.probe = Some(ProbeResult { mpos: p, ok });
                            self.st.offsets.insert("PRB".into(), p);
                            self.emit(Event::Probe { mpos: p, ok });
                        }
                    }
                    "GC" => {
                        self.st.modal = Some(value.clone());
                        // Told, not selected again: the offset from before the
                        // reset can be older than the last G54-G59 line.
                        if let (Some(old), Some(new)) = (self.wcs_before_reset.take(), self.st.active_wcs())
                            && old != new
                        {
                            self.emit(Event::Message { text: format!("The reset changed the work offset from {old} to {new}. Check it before the next move.") });
                        }
                        self.recompute_wco();
                    }
                    "MSG" => {
                        // TwoTrees boards name the machine in `$I`:
                        // `[MSG:mechine:LKS_TTC-450Ultra]` (their spelling).
                        if let Some((k, name)) = value.split_once(':') {
                            if matches!(k.trim().to_ascii_lowercase().as_str(), "machine" | "mechine") && !name.trim().is_empty() {
                                self.st.connection.machine = Some(name.trim().to_string());
                            }
                        }
                        if !value.is_empty() {
                            self.emit(Event::Message { text: value.clone() });
                        }
                    }
                    "VER" => {
                        self.st.connection.version = Some(value.split(':').next().unwrap_or("").to_string());
                    }
                    "OPT" => {
                        self.st.connection.options = Some(value.clone());
                        let parts: Vec<&str> = value.split(',').collect();
                        if let Some(b) = parts.get(1).and_then(|v| v.parse().ok()) {
                            self.st.connection.planner_blocks = Some(b);
                        }
                        if let Some(rx) = parts.get(2).and_then(|v| v.parse::<usize>().ok()) {
                            self.st.connection.rx_buffer = Some(rx);
                            self.rx_limit = rx.saturating_sub(1).clamp(64, 1023);
                        }
                        // Read late, after a guess was made for the link.
                        if self.st.connection.firmware_assumed && classic_grbl_info(&self.st.connection) {
                            self.st.connection.firmware = Some(Firmware::Grbl);
                            self.st.connection.firmware_assumed = false;
                        }
                    }
                    "AXS" => {
                        self.st.connection.axes = value.split(':').nth(1).map(|s| s.to_string());
                    }
                    "FIRMWARE" if value == "grblHAL" => {
                        self.st.connection.firmware = Some(Firmware::GrblHal);
                        self.st.connection.firmware_assumed = false;
                    }
                    k if k.eq_ignore_ascii_case("FW_Version") => {
                        self.st.connection.vendor_firmware = Some(value.split(',').next().unwrap_or("").trim().to_string());
                    }
                    k if k.starts_with('G') || k == "TLO" || k == "HOME" => {
                        let coords = if k == "TLO" { protocol::parse_tlo(&value) } else { protocol::parse_coords(&value) };
                        if let Some(p) = coords {
                            self.st.offsets.insert(k.to_string(), p);
                            self.recompute_wco();
                        }
                    }
                    _ => {}
                }
                self.collect(&line);
                self.dirty = true;
            }
            Incoming::Other(_) => self.collect(&line),
        }
    }

    /// Adds a reply line to the manual command waiting at the head of the queue.
    fn collect(&mut self, line: &str) {
        if let Some(Sent { kind: SentKind::User(_, lines), .. }) = self.sent.front_mut() {
            lines.push(line.to_string());
        }
    }

    fn on_ack(&mut self, err: Option<u32>) {
        let Some(s) = self.sent.pop_front() else { return };
        self.polls.line_acked(s.polls);
        if err.is_none() && crate::safety::board_text(&s.text) == "$#" && !self.st.offsets.is_empty() {
            self.units_due.offsets = false;
            self.units_settled();
        }
        if is_homing_line(&s.text) {
            // Classic Grbl reports no homed flag: a full `$H` that ends in
            // `ok` with no alarm on the way is the proof. (grblHAL's `H:`
            // field in its status reports still has the last word.)
            if err.is_none() && !self.homing_alarm && s.text.trim().eq_ignore_ascii_case("$H") {
                self.st.status.homed = true;
                self.st.full_homings += 1;
                // grblHAL often answers `ok` before the report that ends its
                // Home state: that report must not count this homing again.
                self.home_began_homed = None;
            }
            self.homing_alarm = false;
        }
        if err.is_none() && crate::safety::board_text(&s.text) == "$C" {
            self.check_mode_switched = Some(Instant::now());
        }
        self.buffered = self.buffered.saturating_sub(s.len);
        self.dirty = true;
        match s.kind {
            SentKind::User(tx, lines) => {
                if let Some(tx) = tx {
                    let r = match err {
                        None => Ok(Reply { lines }),
                        Some(c) => {
                            let h = codes::error(c);
                            Err(LineRefused(format!("error:{c} {} – {} (command `{}`)", h.title, h.help, s.text)).into())
                        }
                    };
                    let _ = tx.send(r);
                }
                if let Some(c) = err {
                    let h = codes::error(c);
                    self.emit(Event::Error { code: c, title: h.title.into(), line: None, text: s.text });
                }
            }
            SentKind::Internal => {
                // It moved again before it read the question.
                self.board_unread |= err == Some(ERROR_NOT_IDLE);
                if self.handshake > 0 && self.sent.iter().all(|x| !matches!(x.kind, SentKind::Internal)) && self.pending.iter().all(|x| !matches!(x.1, SentKind::Internal)) {
                    self.finish_handshake();
                }
            }
            SentKind::Job(idx) => {
                let mut tc_pause = None;
                let mut err_pause = None;
                if let Some(j) = &mut self.job {
                    j.acked = j.acked.max(idx + 1);
                    let line_no = j.queue.get(idx).map(|q| q.0).unwrap_or(0);
                    if let Some(c) = err {
                        let h = codes::error(c);
                        let msg = format!("line {line_no}: error:{c} {} (`{}`)", h.title, s.text);
                        self.st.job.errors.push(msg);
                        err_pause = Some((c, line_no, s.text.clone(), h.title));
                    }
                    if let Some((tool, tl)) = j.tc_wait {
                        if j.acked >= j.next {
                            j.tc_wait = None;
                            tc_pause = Some((tool, tl));
                        }
                    }
                }
                if let Some((c, line_no, text, title)) = err_pause {
                    self.emit(Event::Error { code: c, title: title.into(), line: Some(line_no), text: text.clone() });
                    if self.st.job.state == JobState::Running && !self.st.job.check_mode {
                        // Hold the machine and let the user decide.
                        let _ = self.ev.send(Event::Job { state: JobState::Paused, message: Some(format!("error on line {line_no}")) });
                        self.pause_job();
                        self.st.job.pause_reason = Some(PauseReason::Error { code: c, line: line_no, text });
                        if let Some(j) = &mut self.job {
                            j.paused_at = Some(Instant::now());
                        }
                        self.pending_hold();
                    }
                }
                if let Some((tool, line)) = tc_pause {
                    if self.st.job.state == JobState::Running {
                        self.pause_job();
                        self.st.job.pause_reason = Some(PauseReason::ToolChange { tool, line });
                        if let Some(j) = &mut self.job {
                            j.paused_at = Some(Instant::now());
                        }
                        self.emit(Event::Job { state: JobState::Paused, message: Some(format!("tool change: insert tool {tool} (line {line})")) });
                    }
                }
            }
        }
    }

    /// Work offset from `$#` data: active G54-G59 + G92 + tool length offset.
    /// Status reports carry WCO only now and then; this keeps it fresh after zeroing.
    fn recompute_wco(&mut self) {
        let wcs = self
            .st
            .modal
            .as_deref()
            .and_then(|m| m.split_whitespace().find(|w| w.starts_with("G5") && w.len() == 3 && w != &"G53").map(|w| w.to_string()))
            .unwrap_or_else(|| "G54".into());
        let Some(base) = self.st.offsets.get(&wcs).copied() else { return };
        let g92 = self.st.offsets.get("G92").copied().unwrap_or([0.0; 3]);
        let tlo = self.st.offsets.get("TLO").copied().unwrap_or([0.0; 3]);
        let wco = [base[0] + g92[0] + tlo[0], base[1] + g92[1] + tlo[1], base[2] + g92[2] + tlo[2]];
        let st = &mut self.st.status;
        st.wco = wco;
        st.wpos = [st.mpos[0] - wco[0], st.mpos[1] - wco[1], st.mpos[2] - wco[2]];
    }

    /// `$13` is another one now. Answers come in order, so every report from here
    /// on has the new units; the offsets must be asked for again.
    fn units_changed(&mut self) {
        self.units_due = UnitsDue { report: true, offsets: true };
        self.st.units_changed = true;
        self.st.offsets.clear();
        self.queue_internal("$#");
    }

    fn units_settled(&mut self) {
        self.st.units_changed = self.units_due.report || self.units_due.offsets;
    }

    fn pending_hold(&mut self) {
        self.want_hold = true;
    }

    /// Asks the board what it is, and for its settings, offsets and modes.
    fn read_board(&mut self) {
        self.board_unread = false;
        for q in ["$I", "$$", "$#", "$G"] {
            self.queue_internal(q);
        }
    }

    fn finish_handshake(&mut self) {
        self.handshake = 0;
        self.board_unread |= self.st.settings.is_empty();
        self.st.connection.state = ConnState::Connected;
        self.st.connection.last_error = None;
        if let Some((tx, _)) = self.connect_reply.take() {
            let _ = tx.send(Ok(()));
        }
        self.emit(Event::Connection { state: ConnState::Connected, message: self.st.connection.target.as_ref().map(|t| t.to_string()) });
        self.dirty = true;
    }

    /// Counts a full homing the board ran by itself: the Home state, then
    /// Idle with the homed flag that was off when it began. A homing of
    /// ours is counted at its `ok` (`on_ack`), and a single-axis one on a
    /// board that was homed already proves nothing, so neither counts here.
    fn count_board_homing(&mut self, was_state: &str, was_homed: bool) {
        let now = self.st.status.state.as_str();
        if now == "Home" {
            if was_state != "Home" {
                self.home_began_homed = Some(was_homed);
            }
            return;
        }
        let Some(began_homed) = self.home_began_homed.take() else { return };
        let ours = self.sent.iter().any(|s| is_homing_line(&s.text));
        if now == "Idle" && self.st.status.homed && !began_homed && !ours {
            self.st.full_homings += 1;
        }
    }

    async fn on_status(&mut self, s: protocol::StatusReport) {
        self.last_status = Instant::now();
        self.last_report = self.last_status;
        self.polls.answered();
        if let Some(stop) = &mut self.stop {
            stop.on_report(&s.state, Instant::now());
        }
        if let Some(Closing { step, .. }) = &mut self.closing {
            match step {
                CloseStep::Look(0) => *step = CloseStep::Judge,
                CloseStep::Look(older) => *older -= 1,
                _ => {}
            }
        }
        self.hold_sent = match self.hold_sent {
            Some((at, older)) if older > 0 => Some((at, older - 1)),
            _ => None,
        };
        let st = &mut self.st.status;
        let (was_state, was_homed) = (std::mem::take(&mut st.state), st.homed);
        st.seq += 1;
        st.state = s.state.clone();
        st.substate = s.substate;
        if s.state != "Hold" {
            self.resumed_at = None;
        }
        let st = &mut self.st.status;
        if let Some(w) = s.wco {
            st.wco = w;
        }
        if let Some(m) = s.mpos {
            st.mpos = m;
            st.wpos = [m[0] - st.wco[0], m[1] - st.wco[1], m[2] - st.wco[2]];
        } else if let Some(w) = s.wpos {
            st.wpos = w;
            st.mpos = [w[0] + st.wco[0], w[1] + st.wco[1], w[2] + st.wco[2]];
        }
        if s.mpos.is_some() || s.wpos.is_some() {
            self.units_due.report = false;
            self.units_settled();
        }
        let st = &mut self.st.status;
        st.a = s.a_axis;
        if let Some(f) = s.feed {
            st.feed = f;
        }
        if let Some(sp) = s.spindle {
            st.spindle_rpm = sp;
        }
        if let Some((f, r, sp)) = s.overrides {
            st.overrides = Overrides { feed: f, rapid: r, spindle: sp };
            let a = s.accessories.clone().unwrap_or_default();
            st.accessories = Accessories {
                spindle_cw: a.contains('S'),
                spindle_ccw: a.contains('C'),
                flood: a.contains('F'),
                mist: a.contains('M'),
            };
        } else if let Some(a) = s.accessories {
            st.accessories = Accessories {
                spindle_cw: a.contains('S'),
                spindle_ccw: a.contains('C'),
                flood: a.contains('F'),
                mist: a.contains('M'),
            };
        }
        st.buffer = s.buffer;
        st.pins = s.pins.unwrap_or_default();
        if let Some(h) = s.homed {
            st.homed = h;
        }
        if s.tool.is_some() {
            st.tool = s.tool;
        }
        self.count_board_homing(&was_state, was_homed);
        let st = &self.st.status;
        if st.state != "Alarm" {
            self.st.alarm = None;
        } else if self.st.alarm.is_none() {
            // Alarm state seen without an ALARM line (e.g. connected while locked).
            self.interrupt();
            self.st.alarm = Some(AlarmInfo { code: 0, title: "Alarm lock".into(), help: "The machine is locked. Home it, or unlock with $X if you know the position is right.".into() });
        }
        // M0 / M1 inside a job: the controller holds by itself.
        let stale_hold = self.resumed_at.is_some_and(|t| t.elapsed() < STALE_HOLD_AFTER_RESUME);
        if self.st.job.state == JobState::Running && self.st.status.state == "Hold" && !self.st.job.check_mode && !stale_hold {
            // Report the M0/M1 line itself: the first program pause the
            // controller has accepted (acked or in flight) after the last ack.
            let mut line = self.st.job.current_line;
            if let Some(j) = &self.job {
                let from = j.acked.saturating_sub(1);
                if let Some((n, _)) = j.queue[from..j.next.min(j.queue.len())].iter().find(|(_, t)| is_program_pause(t)) {
                    line = *n;
                }
            }
            self.pause_job();
            self.st.job.pause_reason = Some(PauseReason::ProgramPause { line });
            if let Some(j) = &mut self.job {
                j.paused_at = Some(Instant::now());
            }
            self.emit(Event::Job { state: JobState::Paused, message: Some("paused by controller (M0/M1 or hold)".into()) });
        }
        if self.connect_reply.is_some() && self.st.on_hold() {
            // It reads no lines now, but it can be stopped or resumed.
            self.finish_handshake();
        } else if self.connect_reply.is_some() && self.handshake == 0 {
            self.handshake = 1;
            self.read_board();
        } else if self.board_unread && self.connect_reply.is_none() && matches!(self.st.status.state.as_str(), "Idle" | "Alarm") {
            self.read_board();
        }
        self.dirty = true;
    }
}

fn strip_m6(line: &str) -> String {
    let b = xsender_gcode::parse_line(line);
    b.words
        .iter()
        .filter(|w| !w.is('M', 6.0))
        .map(|w| format!("{}{}", w.letter, xsender_gcode::fmt_num(w.value)))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn rt_name(b: u8) -> &'static str {
    match b {
        rt::STATUS => "?",
        rt::HOLD => "! (feed hold)",
        rt::RESUME => "~ (cycle start)",
        rt::RESET => "^X (soft reset)",
        rt::SAFETY_DOOR => "safety door",
        rt::JOG_CANCEL => "jog cancel",
        rt::FEED_100 => "feed override 100%",
        rt::FEED_PLUS_10 => "feed override +10%",
        rt::FEED_MINUS_10 => "feed override -10%",
        rt::FEED_PLUS_1 => "feed override +1%",
        rt::FEED_MINUS_1 => "feed override -1%",
        rt::RAPID_100 => "rapid override 100%",
        rt::RAPID_50 => "rapid override 50%",
        rt::RAPID_25 => "rapid override 25%",
        rt::SPINDLE_100 => "spindle override 100%",
        rt::SPINDLE_PLUS_10 => "spindle override +10%",
        rt::SPINDLE_MINUS_10 => "spindle override -10%",
        rt::SPINDLE_PLUS_1 => "spindle override +1%",
        rt::SPINDLE_MINUS_1 => "spindle override -1%",
        rt::SPINDLE_STOP => "spindle stop toggle",
        rt::FLOOD_TOGGLE => "flood coolant toggle",
        rt::MIST_TOGGLE => "mist coolant toggle",
        _ => "real-time byte",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The link breaks while the stop writes its bytes. A stop that stayed
    /// would block the handshake of the next connection and reset the board.
    #[tokio::test]
    async fn a_stop_does_not_outlive_a_link_that_breaks_under_it() {
        let (state_tx, _state) = watch::channel(MachineState::default());
        let (ev, _events) = broadcast::channel(16);
        let mut actor = Actor::new(state_tx, ev, Default::default());
        let (near, far) = tokio::io::duplex(1);
        drop(far);
        actor.writer = Some(Box::pin(near));
        actor.st.connection.state = ConnState::Connected;
        actor.request_stop().await;
        assert!(actor.writer.is_none(), "the write failed and closed the link");
        assert!(actor.stop.is_none(), "no stop waits without a link");
    }

    /// A linked actor with no writer: what it sends goes nowhere, what the
    /// board says comes in through `on_line`.
    fn linked() -> Actor {
        let (state_tx, _state) = watch::channel(MachineState::default());
        let (ev, _events) = broadcast::channel(64);
        let mut actor = Actor::new(state_tx, ev, Default::default());
        actor.st.connection.state = ConnState::Connected;
        actor
    }

    /// `line` went out to the board and waits for its answer.
    fn in_flight(actor: &mut Actor, line: &str) {
        let polls = actor.polls.mark();
        actor.sent.push_back(Sent { len: line.len() + 1, text: line.into(), kind: SentKind::User(None, Vec::new()), polls });
    }

    async fn board_says(actor: &mut Actor, lines: &[&str]) {
        for l in lines {
            actor.on_line((*l).to_string()).await;
        }
    }

    /// Classic Grbl (the TTC450): silent while it homes, no `H:` field;
    /// the `ok` to `$H` is the only proof.
    #[tokio::test]
    async fn a_full_homing_counts_when_its_ok_comes_on_a_silent_board() {
        let mut a = linked();
        board_says(&mut a, &["<Idle|MPos:0.000,0.000,0.000|FS:0,0>"]).await;
        in_flight(&mut a, "$H");
        assert_eq!(a.st.full_homings, 0, "not before the answer");
        board_says(&mut a, &["ok", "<Idle|MPos:-1.000,-1.000,-1.000|FS:0,0>"]).await;
        assert_eq!(a.st.full_homings, 1);
        in_flight(&mut a, "$h");
        board_says(&mut a, &["ok"]).await;
        assert_eq!(a.st.full_homings, 2, "each homing counts");
    }

    #[tokio::test]
    async fn a_single_axis_homing_does_not_count() {
        let mut a = linked();
        for line in ["$HX", "$HY", "$HZ"] {
            in_flight(&mut a, line);
            board_says(&mut a, &["<Home|MPos:0.000,0.000,0.000|FS:0,0|H:0>", "<Idle|MPos:0.000,0.000,0.000|FS:0,0|H:0>", "ok"]).await;
        }
        assert_eq!(a.st.full_homings, 0);
    }

    #[tokio::test]
    async fn a_homing_that_ends_in_an_alarm_does_not_count() {
        let mut a = linked();
        in_flight(&mut a, "$H");
        board_says(&mut a, &["ALARM:9", "ok"]).await;
        assert_eq!(a.st.full_homings, 0, "after an alarm");
        in_flight(&mut a, "$H");
        board_says(&mut a, &["error:5"]).await;
        assert_eq!(a.st.full_homings, 0, "after an error");
    }

    /// grblHAL: a full `$H` shows the Home state and the homed flag; it
    /// counts once, at its `ok`.
    #[tokio::test]
    async fn a_full_homing_on_grblhal_counts_once() {
        let mut a = linked();
        board_says(&mut a, &["<Idle|MPos:0.000,0.000,0.000|FS:0,0|H:0>"]).await;
        in_flight(&mut a, "$H");
        board_says(&mut a, &["<Home|MPos:0.000,0.000,0.000|FS:0,0|H:0>", "<Idle|MPos:0.000,0.000,0.000|FS:0,0|H:1>", "ok"]).await;
        assert_eq!(a.st.full_homings, 1);
    }

    /// grblHAL in its usual order: the `ok` to `$H` comes before the report
    /// that shows Idle with the homed flag. The one homing counts once.
    #[tokio::test]
    async fn a_full_homing_on_grblhal_counts_once_when_its_ok_comes_first() {
        let mut a = linked();
        board_says(&mut a, &["<Idle|MPos:0.000,0.000,0.000|FS:0,0|H:0>"]).await;
        in_flight(&mut a, "$H");
        board_says(&mut a, &["<Home|MPos:0.000,0.000,0.000|FS:0,0|H:0>", "ok", "<Idle|MPos:0.000,0.000,0.000|FS:0,0|H:1>"]).await;
        assert_eq!(a.st.full_homings, 1);
    }

    /// Every alarm that may lose the position counts, with its code, also
    /// when the board unlocks itself right after: the TTC450 after a stop
    /// during homing answers `ALARM:8` and reports Idle, never Alarm.
    #[tokio::test]
    async fn alarms_that_may_lose_the_position_are_counted() {
        let mut a = linked();
        board_says(&mut a, &["ALARM:8", "ok", "[MSG:'$H'|'$X' to unlock]", "[MSG:Caution: Unlocked]", "<Idle|MPos:2.993,2.992,0.000,0.000|FS:0,0>"]).await;
        assert_eq!(a.st.position_alarms, PositionAlarms { count: 1, last: Some(8) });
        board_says(&mut a, &["ALARM:5", "<Alarm|MPos:0.000,0.000,0.000|FS:0,0>"]).await;
        assert_eq!(a.st.position_alarms, PositionAlarms { count: 1, last: Some(8) }, "a missed probe keeps the position");
        board_says(&mut a, &["<Idle|MPos:0.000,0.000,0.000|FS:0,0>", "<Alarm|MPos:0.000,0.000,0.000|FS:0,0>"]).await;
        assert_eq!(a.st.position_alarms, PositionAlarms { count: 1, last: Some(8) }, "the Alarm state without a line names no code");
        for (n, code) in [1, 2, 3, 6, 7, 9, 10, 11].into_iter().enumerate() {
            board_says(&mut a, &[&format!("ALARM:{code}")]).await;
            assert_eq!(a.st.position_alarms, PositionAlarms { count: 2 + n as u64, last: Some(code) });
        }
    }

    /// Like the count of full homings, the count of alarms survives a new link.
    #[tokio::test]
    async fn the_alarm_count_survives_a_new_link() {
        let mut a = linked();
        board_says(&mut a, &["ALARM:2"]).await;
        let (reply, _rx) = tokio::sync::oneshot::channel();
        a.on_cmd(Cmd::Connect(Target::Serial { port: "/nonexistent/xsender-test-port".into(), baud: 115200 }, reply)).await;
        assert_eq!(a.st.position_alarms, PositionAlarms { count: 1, last: Some(2) });
    }

    /// A homing the board started itself (a button on the machine): the
    /// Home state, then Idle with the homed flag that was off before.
    #[tokio::test]
    async fn a_homing_the_board_ran_by_itself_counts_when_its_flag_comes_on() {
        let mut a = linked();
        board_says(&mut a, &["<Idle|MPos:0.000,0.000,0.000|FS:0,0|H:0>", "<Home|MPos:0.000,0.000,0.000|FS:0,0|H:0>", "<Home|MPos:0.000,0.000,0.000|FS:0,0|H:0>"]).await;
        assert_eq!(a.st.full_homings, 0, "not while it homes");
        board_says(&mut a, &["<Idle|MPos:0.000,0.000,0.000|FS:0,0|H:1>"]).await;
        assert_eq!(a.st.full_homings, 1);
        // One axis again on a homed board: the flag drops and comes back,
        // but it was on before the homing began.
        board_says(&mut a, &["<Home|MPos:0.000,0.000,0.000|FS:0,0|H:0>", "<Idle|MPos:0.000,0.000,0.000|FS:0,0|H:1>"]).await;
        assert_eq!(a.st.full_homings, 1, "a homing that began homed proves nothing");
        // A homing that ends in an alarm.
        board_says(&mut a, &["<Idle|MPos:0.000,0.000,0.000|FS:0,0|H:0>", "<Home|MPos:0.000,0.000,0.000|FS:0,0|H:0>", "<Alarm|MPos:0.000,0.000,0.000|FS:0,0|H:0>", "<Idle|MPos:0.000,0.000,0.000|FS:0,0|H:1>"]).await;
        assert_eq!(a.st.full_homings, 1, "Home, then Alarm: no homing ended well");
    }

    /// The count only grows: a new link keeps it, so a front end never
    /// reads a lower number as news.
    #[tokio::test]
    async fn the_count_survives_a_new_link() {
        let mut a = linked();
        in_flight(&mut a, "$H");
        board_says(&mut a, &["ok"]).await;
        // A port that is not there: the new link fails at once, after the
        // state was set up for it.
        let (reply, _rx) = tokio::sync::oneshot::channel();
        a.on_cmd(Cmd::Connect(Target::Serial { port: "/nonexistent/xsender-test-port".into(), baud: 115200 }, reply)).await;
        assert_eq!(a.st.full_homings, 1);
    }
}
