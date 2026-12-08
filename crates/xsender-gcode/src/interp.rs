//! Modal interpretation of G-code: positions, arcs, tools, spindle, time.
//!
//! All output positions are in millimetres, in work coordinates (after G92).

use crate::parse::{parse_line, Block};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

pub type V3 = [f64; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Motion {
    Rapid,
    Linear,
    ArcCw,
    ArcCcw,
    Probe,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Plane {
    XY,
    ZX,
    YZ,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Units {
    Mm,
    Inch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpindleDir {
    Off,
    Cw,
    Ccw,
}

/// The modal state a controller would hold after a given line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Modal {
    pub motion: Motion,
    pub plane: Plane,
    pub units: Units,
    pub absolute: bool,
    pub arc_absolute: bool,
    pub inverse_time: bool,
    /// 1 = G54 ... 6 = G59
    pub wcs: u8,
    pub spindle: SpindleDir,
    pub mist: bool,
    pub flood: bool,
    pub tool: u32,
    /// mm/min
    pub feed: f64,
    pub speed: f64,
}

impl Default for Modal {
    fn default() -> Self {
        Modal {
            motion: Motion::Rapid,
            plane: Plane::XY,
            units: Units::Mm,
            absolute: true,
            arc_absolute: false,
            inverse_time: false,
            wcs: 1,
            spindle: SpindleDir::Off,
            mist: false,
            flood: false,
            tool: 0,
            feed: 0.0,
            speed: 0.0,
        }
    }
}

impl Modal {
    /// G-code that puts a controller into this modal state (used by start-from-line).
    pub fn to_gcode(&self) -> Vec<String> {
        let mut v = vec![];
        v.push(format!("G{}", 53 + self.wcs as u32));
        v.push(match self.units { Units::Mm => "G21".into(), Units::Inch => "G20".into() });
        v.push(match self.plane { Plane::XY => "G17".into(), Plane::ZX => "G18".into(), Plane::YZ => "G19".into() });
        v.push(if self.absolute { "G90".into() } else { "G91".into() });
        v.push(if self.inverse_time { "G93".into() } else { "G94".into() });
        if self.feed > 0.0 {
            let f = match self.units { Units::Mm => self.feed, Units::Inch => self.feed / 25.4 };
            v.push(format!("F{}", fmt_num(f)));
        }
        v
    }
}

pub fn fmt_num(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SegKind {
    Rapid,
    Feed,
    Probe,
}

/// A straight piece of toolpath (arcs are split into many).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub from: V3,
    pub to: V3,
    pub kind: SegKind,
    /// 0-based index of the source line.
    pub line: u32,
    /// Selected tool number when this move runs.
    #[serde(default)]
    pub tool: u32,
    /// Rotary A position in degrees at the start and end of the move.
    #[serde(default)]
    pub a: [f64; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Bounds {
    pub min: V3,
    pub max: V3,
}

impl Bounds {
    pub fn empty() -> Self {
        Bounds { min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3] }
    }
    pub fn zero() -> Self {
        Bounds { min: [0.0; 3], max: [0.0; 3] }
    }
    pub fn add(&mut self, p: V3) {
        for i in 0..3 {
            self.min[i] = self.min[i].min(p[i]);
            self.max[i] = self.max[i].max(p[i]);
        }
    }
    pub fn is_empty(&self) -> bool {
        self.min[0] > self.max[0]
    }
    pub fn size(&self) -> V3 {
        [self.max[0] - self.min[0], self.max[1] - self.min[1], self.max[2] - self.min[2]]
    }
    pub fn offset(&self, by: V3) -> Bounds {
        Bounds {
            min: [self.min[0] + by[0], self.min[1] + by[1], self.min[2] + by[2]],
            max: [self.max[0] + by[0], self.max[1] + by[1], self.max[2] + by[2]],
        }
    }
}

/// A line-level note found while reading a file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LineNote {
    /// 1-based line number.
    pub line: usize,
    pub text: String,
}

/// Summary of a G-code program.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FileInfo {
    /// Number of lines in the file, counted the way gSender counts them.
    pub total_lines: usize,
    /// Lines that still hold a command after comments are removed.
    pub command_lines: usize,
    /// True extent of the toolpath in work coordinates (mm), arcs included.
    pub bounds: Option<Bounds>,
    /// Extent of cutting (non-rapid) moves only.
    pub cut_bounds: Option<Bounds>,
    /// gSender-compatible box: starts at 0,0,0 and grows with move end points.
    pub gsender_bbox: Bounds,
    pub estimated_seconds: f64,
    pub cut_distance_mm: f64,
    pub rapid_distance_mm: f64,
    pub units: Option<Units>,
    pub tools: Vec<u32>,
    /// 1-based lines that hold M6.
    pub tool_changes: Vec<usize>,
    pub spindle_range: Option<(f64, f64)>,
    pub feed_range: Option<(f64, f64)>,
    pub spindle_used: bool,
    /// M0/M1 program pauses (1-based lines).
    pub pauses: Vec<usize>,
    /// G53/G28/G30 moves whose position depends on the machine, not the file.
    pub machine_moves: Vec<LineNote>,
    pub invalid_lines: Vec<LineNote>,
    pub unsupported: Vec<LineNote>,
    pub program_end: bool,
    /// The program moves the A (rotary) axis.
    #[serde(default)]
    pub a_used: bool,
    /// The program has Y words.
    #[serde(default)]
    pub y_used: bool,
    /// Cylinder diameter from a CAM comment, e.g. `(Cylinder Dia: 64.38)`.
    #[serde(default)]
    pub cylinder_diameter: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct AnalyzeOptions {
    /// Rapid rate used for time estimates (mm/min).
    pub rapid_rate: f64,
    /// Keep toolpath segments (for the visualizer).
    pub keep_segments: bool,
}

impl Default for AnalyzeOptions {
    fn default() -> Self {
        AnalyzeOptions { rapid_rate: 3000.0, keep_segments: true }
    }
}

/// Result of reading a program.
#[derive(Debug, Clone)]
pub struct Analysis {
    pub info: FileInfo,
    pub segments: Vec<Segment>,
    /// The program split into lines (index 0 = line 1).
    pub lines: Vec<String>,
}

/// The interpreter. Feed it blocks with [`Interpreter::exec`].
#[derive(Debug, Clone)]
pub struct Interpreter {
    pub modal: Modal,
    /// Current position in mm, work coordinates without the G92 shift.
    pub pos: V3,
    pub g92: V3,
    pub rapid_rate: f64,
    /// Rotary A position in degrees (A words are degrees in any unit mode).
    pub a: f64,
}

/// What a block did.
#[derive(Debug, Default)]
pub struct Effect {
    pub moved: bool,
    pub tool_change: Option<u32>,
    pub pause: bool,
    pub end: bool,
    pub machine_move: Option<String>,
    /// Where gSender's reader would put a G53 move: it ignores G53 and reads the
    /// axis words as a normal move. Used only for `gsender_bbox`.
    pub gsender_point: Option<V3>,
    pub unsupported: Option<String>,
    pub dwell: f64,
    pub seconds: f64,
}

const MM_PER_INCH: f64 = 25.4;

impl Interpreter {
    pub fn new(rapid_rate: f64) -> Self {
        Interpreter { modal: Modal::default(), pos: [0.0; 3], g92: [0.0; 3], rapid_rate, a: 0.0 }
    }

    fn to_mm(&self, v: f64) -> f64 {
        match self.modal.units { Units::Mm => v, Units::Inch => v * MM_PER_INCH }
    }

    /// Work position including the G92 shift (what the visualizer shows).
    pub fn work_pos(&self) -> V3 {
        [self.pos[0] + self.g92[0], self.pos[1] + self.g92[1], self.pos[2] + self.g92[2]]
    }

    /// Executes one block. `emit` receives straight segments (in work coords).
    pub fn exec(&mut self, b: &Block, mut emit: impl FnMut(V3, V3, SegKind)) -> Effect {
        let mut eff = Effect::default();
        if b.words.is_empty() {
            return eff;
        }
        let mut motion_word = false;
        let mut non_modal: Option<f64> = None;
        let mut g92_set = false;
        let mut t_seen = None;

        // Feed / speed / tool first (order within a block does not matter in RS274).
        for w in &b.words {
            match w.letter {
                'F' => self.modal.feed = self.to_mm(w.value),
                'S' => self.modal.speed = w.value,
                'T' => t_seen = Some(w.value as u32),
                _ => {}
            }
        }
        if let Some(t) = t_seen {
            self.modal.tool = t;
        }
        for w in &b.words {
            match w.letter {
                'G' => {
                    let g = (w.value * 10.0).round() as i32;
                    match g {
                        0 => { self.modal.motion = Motion::Rapid; motion_word = true }
                        10 => { self.modal.motion = Motion::Linear; motion_word = true }
                        20 => { self.modal.motion = Motion::ArcCw; motion_word = true }
                        30 => { self.modal.motion = Motion::ArcCcw; motion_word = true }
                        382 | 383 | 384 | 385 => { self.modal.motion = Motion::Probe; motion_word = true }
                        800 => self.modal.motion = Motion::None,
                        170 => self.modal.plane = Plane::XY,
                        180 => self.modal.plane = Plane::ZX,
                        190 => self.modal.plane = Plane::YZ,
                        200 => self.modal.units = Units::Inch,
                        210 => self.modal.units = Units::Mm,
                        900 => self.modal.absolute = true,
                        910 => self.modal.absolute = false,
                        901 => self.modal.arc_absolute = true,
                        911 => self.modal.arc_absolute = false,
                        930 => self.modal.inverse_time = true,
                        940 => self.modal.inverse_time = false,
                        540..=590 if g % 10 == 0 => self.modal.wcs = ((g - 530) / 10) as u8,
                        40 => non_modal = Some(4.0),
                        100 => non_modal = Some(10.0),
                        280 | 300 => {
                            eff.machine_move = Some(format!("G{}", g / 10));
                            non_modal = Some(w.value)
                        }
                        281 | 301 => non_modal = Some(w.value),
                        530 => {
                            eff.machine_move = Some("G53".into());
                            non_modal = Some(53.0)
                        }
                        920 => { g92_set = true; non_modal = Some(92.0) }
                        921 | 922 => self.g92 = [0.0; 3],
                        923 => {}
                        // Accepted but without effect on the toolpath.
                        400 | 430 | 431 | 491 | 610 | 640 | 980 | 990 | 330 | 760 | 811 | 820 | 830 | 730 => {}
                        591..=593 => {}
                        _ => eff.unsupported = Some(format!("G{}", fmt_num(w.value))),
                    }
                }
                'M' => match w.value as i32 {
                    0 | 1 => eff.pause = true,
                    2 | 30 => {
                        eff.end = true;
                        self.modal.spindle = SpindleDir::Off;
                        self.modal.mist = false;
                        self.modal.flood = false;
                    }
                    3 => self.modal.spindle = SpindleDir::Cw,
                    4 => self.modal.spindle = SpindleDir::Ccw,
                    5 => self.modal.spindle = SpindleDir::Off,
                    6 => eff.tool_change = Some(self.modal.tool),
                    7 => self.modal.mist = true,
                    8 => self.modal.flood = true,
                    9 => { self.modal.mist = false; self.modal.flood = false }
                    48 | 49 | 50 | 51 | 52 | 53 | 56 | 61 | 62 | 63 | 64 | 65 | 66 | 67 | 68 | 70 | 71 | 72 | 73 | 100..=199 => {}
                    _ => eff.unsupported = Some(format!("M{}", fmt_num(w.value))),
                },
                _ => {}
            }
        }

        let ax = |b: &Block, l: char| b.get(l);
        let has_axis = ['X', 'Y', 'Z', 'A'].iter().any(|l| b.get(*l).is_some());

        if let Some(nm) = non_modal {
            match nm as i32 {
                4 => {
                    let p = b.get('P').unwrap_or(0.0);
                    eff.dwell = p;
                    eff.seconds += p;
                }
                92 if g92_set => {
                    // G92: make current position read as the given values.
                    let cur = self.pos;
                    for (i, l) in ['X', 'Y', 'Z'].iter().enumerate() {
                        if let Some(v) = ax(b, *l) {
                            self.g92[i] = self.to_mm(v) - cur[i];
                        }
                    }
                }
                53 => {
                    // Machine-coordinate move: we cannot know the target in work
                    // coordinates here; the position afterwards is unknown. Keep it.
                    if has_axis {
                        let mut p = self.work_pos();
                        for (i, l) in ['X', 'Y', 'Z'].iter().enumerate() {
                            if let Some(v) = ax(b, *l) {
                                p[i] = if self.modal.absolute { self.to_mm(v) } else { p[i] + self.to_mm(v) };
                            }
                        }
                        eff.gsender_point = Some(p);
                    }
                }
                _ => {}
            }
            return eff;
        }

        if !has_axis && !motion_word {
            return eff;
        }
        if !has_axis {
            return eff;
        }
        if let Some(v) = b.get('A') {
            self.a = if self.modal.absolute { v } else { self.a + v };
        }
        let start = self.pos;
        let mut target = start;
        for (i, l) in ['X', 'Y', 'Z'].iter().enumerate() {
            if let Some(v) = ax(b, *l) {
                let mm = self.to_mm(v);
                target[i] = if self.modal.absolute { mm - self.g92[i] } else { start[i] + mm };
            }
        }
        let g = self.g92;
        let w = |p: V3| [p[0] + g[0], p[1] + g[1], p[2] + g[2]];
        match self.modal.motion {
            Motion::Rapid | Motion::Linear | Motion::Probe => {
                let kind = match self.modal.motion {
                    Motion::Rapid => SegKind::Rapid,
                    Motion::Probe => SegKind::Probe,
                    _ => SegKind::Feed,
                };
                emit(w(start), w(target), kind);
                let d = dist(start, target);
                let rate = if kind == SegKind::Rapid { self.rapid_rate } else { self.feed_rate(b) };
                if rate > 0.0 {
                    eff.seconds += d / rate * 60.0;
                }
                self.pos = target;
                eff.moved = true;
            }
            Motion::ArcCw | Motion::ArcCcw => {
                let cw = self.modal.motion == Motion::ArcCw;
                let (a0, a1, a2) = match self.modal.plane {
                    Plane::XY => (0, 1, 2),
                    Plane::ZX => (2, 0, 1),
                    Plane::YZ => (1, 2, 0),
                };
                let off_letters = ['I', 'J', 'K'];
                let center = if let Some(r) = b.get('R') {
                    arc_center_from_r(start, target, self.to_mm(r), cw, a0, a1)
                } else {
                    let mut c = start;
                    for &ai in &[a0, a1] {
                        let o = b.get(off_letters[ai]).map(|v| self.to_mm(v));
                        if self.modal.arc_absolute {
                            if let Some(o) = o { c[ai] = o - self.g92[ai]; }
                        } else {
                            c[ai] = start[ai] + o.unwrap_or(0.0);
                        }
                    }
                    Some(c)
                };
                let Some(center) = center else {
                    // Bad arc: treat as a line so the path stays continuous.
                    emit(w(start), w(target), SegKind::Feed);
                    self.pos = target;
                    eff.moved = true;
                    return eff;
                };
                let pts = arc_points(start, target, center, cw, a0, a1, a2);
                let mut prev = start;
                let mut len = 0.0;
                for p in pts {
                    emit(w(prev), w(p), SegKind::Feed);
                    len += dist(prev, p);
                    prev = p;
                }
                let rate = self.feed_rate(b);
                if rate > 0.0 {
                    eff.seconds += len / rate * 60.0;
                }
                self.pos = target;
                eff.moved = true;
            }
            Motion::None => {}
        }
        eff
    }

    fn feed_rate(&self, _b: &Block) -> f64 {
        if self.modal.inverse_time { 0.0 } else { self.modal.feed }
    }
}

fn dist(a: V3, b: V3) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn arc_center_from_r(s: V3, e: V3, r: f64, cw: bool, a0: usize, a1: usize) -> Option<V3> {
    let x = e[a0] - s[a0];
    let y = e[a1] - s[a1];
    let h2 = 4.0 * r * r - x * x - y * y;
    if h2 < -1e-6 { return None; }
    let mut h = -(h2.max(0.0)).sqrt() / (x * x + y * y).sqrt();
    if !h.is_finite() { return None; }
    if !cw { h = -h; }
    if r < 0.0 { h = -h; }
    let mut c = s;
    c[a0] = s[a0] + 0.5 * (x - y * h);
    c[a1] = s[a1] + 0.5 * (y + x * h);
    Some(c)
}

/// Points along an arc (excluding the start, including the end).
/// Includes the exact quadrant points so bounds from the points are exact.
pub fn arc_points(s: V3, e: V3, c: V3, cw: bool, a0: usize, a1: usize, a2: usize) -> Vec<V3> {
    let r = ((s[a0] - c[a0]).powi(2) + (s[a1] - c[a1]).powi(2)).sqrt();
    let ang_s = (s[a1] - c[a1]).atan2(s[a0] - c[a0]);
    let ang_e = (e[a1] - c[a1]).atan2(e[a0] - c[a0]);
    let mut sweep = ang_e - ang_s;
    if cw {
        if sweep >= -1e-9 { sweep -= 2.0 * PI; }
    } else if sweep <= 1e-9 {
        sweep += 2.0 * PI;
    }
    let max_step = PI / 90.0; // 2 degrees
    let n = ((sweep.abs() / max_step).ceil() as usize).clamp(1, 20000);
    let mut angles: Vec<f64> = (1..n).map(|i| ang_s + sweep * i as f64 / n as f64).collect();
    // Exact quadrant extremes.
    for k in -8..=8 {
        let a = k as f64 * PI / 2.0;
        let t = (a - ang_s) / sweep;
        if t > 1e-9 && t < 1.0 - 1e-9 {
            angles.push(a);
        }
    }
    angles.sort_by(|x, y| {
        let tx = (x - ang_s) / sweep;
        let ty = (y - ang_s) / sweep;
        tx.partial_cmp(&ty).unwrap()
    });
    let mut out = Vec::with_capacity(angles.len() + 1);
    for a in angles {
        let t = (a - ang_s) / sweep;
        let mut p = s;
        p[a0] = c[a0] + r * a.cos();
        p[a1] = c[a1] + r * a.sin();
        p[a2] = s[a2] + (e[a2] - s[a2]) * t;
        out.push(p);
    }
    out.push(e);
    out
}

/// Reads a whole program.
pub fn analyze(text: &str, opts: &AnalyzeOptions) -> Analysis {
    let lines: Vec<String> = split_lines(text);
    let mut it = Interpreter::new(opts.rapid_rate);
    let mut info = FileInfo {
        total_lines: lines.len(),
        command_lines: 0,
        bounds: None,
        cut_bounds: None,
        gsender_bbox: Bounds::zero(),
        estimated_seconds: 0.0,
        cut_distance_mm: 0.0,
        rapid_distance_mm: 0.0,
        units: None,
        tools: vec![],
        tool_changes: vec![],
        spindle_range: None,
        feed_range: None,
        spindle_used: false,
        pauses: vec![],
        machine_moves: vec![],
        invalid_lines: vec![],
        unsupported: vec![],
        program_end: false,
        a_used: false,
        y_used: false,
        cylinder_diameter: None,
    };
    let mut bounds = Bounds::empty();
    let mut cut = Bounds::empty();
    let mut segments = Vec::new();
    // The first move starts from wherever the machine is, not from the file:
    // its start point is not part of the program's extent.
    let mut first_seg = true;
    for (idx, raw) in lines.iter().enumerate() {
        if info.cylinder_diameter.is_none() {
            info.cylinder_diameter = cylinder_diameter(raw);
        }
        let b = parse_line(raw);
        if let Some(bad) = &b.invalid {
            if !raw.trim_start().starts_with('$') {
                info.invalid_lines.push(LineNote { line: idx + 1, text: bad.clone() });
            }
        }
        if b.words.is_empty() {
            continue;
        }
        info.command_lines += 1;
        if info.units.is_none() {
            if b.has_code('G', 20.0) { info.units = Some(Units::Inch); }
            if b.has_code('G', 21.0) { info.units = Some(Units::Mm); }
        }
        if let Some(s) = b.get('S') {
            info.spindle_range = Some(match info.spindle_range { None => (s, s), Some((a, c)) => (a.min(s), c.max(s)) });
        }
        let seg_tool = b.get('T').map(|t| t as u32).unwrap_or(it.modal.tool);
        info.a_used |= b.get('A').is_some();
        info.y_used |= b.get('Y').is_some();
        let a_before = it.a;
        let first_new = segments.len();
        let eff = it.exec(&b, |from, to, kind| {
            let l = dist(from, to);
            match kind {
                SegKind::Rapid => info.rapid_distance_mm += l,
                _ => info.cut_distance_mm += l,
            }
            if !first_seg { bounds.add(from); }
            bounds.add(to);
            if kind != SegKind::Rapid {
                if !first_seg { cut.add(from); }
                cut.add(to);
            }
            first_seg = false;
            if opts.keep_segments {
                segments.push(Segment { from, to, kind, line: idx as u32, tool: seg_tool, a: [0.0; 2] });
            }
        });
        // Spread the A move over the block's segments.
        if opts.keep_segments {
            let n = (segments.len() - first_new).max(1) as f64;
            let da = it.a - a_before;
            for (k, sg) in segments[first_new..].iter_mut().enumerate() {
                sg.a = [a_before + da * k as f64 / n, a_before + da * (k + 1) as f64 / n];
            }
        }
        if b.get('F').is_some() && !it.modal.inverse_time {
            let f = it.modal.feed;
            info.feed_range = Some(match info.feed_range { None => (f, f), Some((a, c)) => (a.min(f), c.max(f)) });
        }
        if eff.moved {
            info.gsender_bbox.add(it.work_pos());
        } else if let Some(p) = eff.gsender_point {
            info.gsender_bbox.add(p);
        }
        if matches!(it.modal.spindle, SpindleDir::Cw | SpindleDir::Ccw) {
            info.spindle_used = true;
        }
        if let Some(t) = eff.tool_change {
            info.tool_changes.push(idx + 1);
            if !info.tools.contains(&t) { info.tools.push(t); }
        } else if b.get('T').is_some() && !info.tools.contains(&it.modal.tool) {
            info.tools.push(it.modal.tool);
        }
        if eff.pause { info.pauses.push(idx + 1); }
        if eff.end { info.program_end = true; }
        if let Some(m) = eff.machine_move { info.machine_moves.push(LineNote { line: idx + 1, text: m }); }
        if let Some(u) = eff.unsupported { info.unsupported.push(LineNote { line: idx + 1, text: u }); }
        info.estimated_seconds += eff.seconds;
    }
    info.bounds = (!bounds.is_empty()).then_some(bounds);
    info.cut_bounds = (!cut.is_empty()).then_some(cut);
    Analysis { info, segments, lines }
}

/// Reads a cylinder diameter from a CAM comment such as `(Cylinder Dia: 64.38)`.
pub fn cylinder_diameter(line: &str) -> Option<f64> {
    let l = line.to_ascii_lowercase();
    let i = l.find("cylinder")?;
    let rest = &l[i + 8..];
    let rest = rest.trim_start().strip_prefix("dia").or_else(|| rest.trim_start().strip_prefix("diameter"))?;
    let rest = rest.trim_start_matches(|c: char| c.is_ascii_alphabetic()).trim_start().strip_prefix(':')?.trim_start();
    let num: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-' || *c == '+').collect();
    num.parse().ok().filter(|d: &f64| *d > 0.0)
}

/// Rotary kind of a program: `"rotary"` (A moves only), `"four_axis"` (A and
/// Y together) or `None`.
pub fn rotary_kind(info: &FileInfo) -> Option<&'static str> {
    match (info.a_used, info.y_used) {
        (true, true) => Some("four_axis"),
        (true, false) => Some("rotary"),
        _ => None,
    }
}

/// Splits text into lines the way gSender does (`\n`, with `\r` removed).
pub fn split_lines(text: &str) -> Vec<String> {
    text.split('\n').map(|l| l.trim_end_matches('\r').to_string()).collect()
}

/// Modal state and work position right before 1-based `line`.
pub fn state_before_line(lines: &[String], line: usize) -> (Modal, V3) {
    let mut it = Interpreter::new(3000.0);
    for raw in lines.iter().take(line.saturating_sub(1)) {
        let b = parse_line(raw);
        it.exec(&b, |_, _, _| {});
    }
    (it.modal.clone(), it.work_pos())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(src: &str) -> Analysis {
        analyze(src, &AnalyzeOptions::default())
    }

    #[test]
    fn linear_bounds_and_time() {
        let a = run("G21 G90\nG0 X10 Y0\nG1 X20 F600\nG1 Y10\n");
        let b = a.info.bounds.unwrap();
        assert_eq!(b.min, [10.0, 0.0, 0.0]);
        assert_eq!(b.max, [20.0, 10.0, 0.0]);
        // 20mm at 600 mm/min = 2 s, plus 10mm rapid at 3000 = 0.2 s
        assert!((a.info.estimated_seconds - 2.2).abs() < 1e-6);
        assert_eq!(a.info.total_lines, 5);
        assert_eq!(a.info.command_lines, 4);
    }

    #[test]
    fn inches_convert() {
        let a = run("G20\nG1 X1 F10\n");
        assert_eq!(a.info.bounds.unwrap().max[0], 25.4);
        assert_eq!(a.info.units, Some(Units::Inch));
    }

    #[test]
    fn full_circle_bounds_include_quadrants() {
        // Full CW circle of radius 10 centred at (10,0), starting at (0,0).
        let a = run("G0 X0 Y0\nG2 X0 Y0 I10 J0 F100\n");
        let b = a.info.bounds.unwrap();
        assert!((b.min[0] - 0.0).abs() < 1e-9 && (b.max[0] - 20.0).abs() < 1e-9);
        assert!((b.min[1] + 10.0).abs() < 1e-9 && (b.max[1] - 10.0).abs() < 1e-9);
        // gSender's box only sees end points.
        assert_eq!(a.info.gsender_bbox.max[0], 0.0);
    }

    #[test]
    fn r_format_arc() {
        let a = run("G0 X0 Y0\nG2 X10 Y0 R5 F100\n");
        let b = a.info.bounds.unwrap();
        // CW half circle from (0,0) to (10,0) bulges to +Y.
        assert!((b.max[1] - 5.0).abs() < 1e-6, "{b:?}");
    }

    #[test]
    fn relative_and_g92() {
        let a = run("G91\nG1 X5 F100\nG1 X5\nG90\nG92 X0\nG1 X1\n");
        let b = a.info.bounds.unwrap();
        assert_eq!(b.max[0], 10.0);
        // after G92 X0 at machine-work 10, X1 is work 1 (shown as 1)
        assert_eq!(a.segments.last().unwrap().to[0], 1.0);
    }

    #[test]
    fn tools_and_pauses() {
        let a = run("T1 M6\nM3 S12000\nG1 X1 F100\nM0\nT2\nM6\nM30\n");
        assert_eq!(a.info.tools, vec![1, 2]);
        assert_eq!(a.info.tool_changes, vec![1, 6]);
        assert_eq!(a.info.pauses, vec![4]);
        assert!(a.info.spindle_used);
        assert!(a.info.program_end);
        assert_eq!(a.info.spindle_range, Some((12000.0, 12000.0)));
    }

    #[test]
    fn state_before_line_works() {
        let lines = split_lines("G20\nG91\nG1 X1 F10\nM3 S1000\nG1 X1\n");
        let (m, p) = state_before_line(&lines, 5);
        assert_eq!(m.units, Units::Inch);
        assert!(!m.absolute);
        assert_eq!(m.spindle, SpindleDir::Cw);
        assert!((p[0] - 25.4).abs() < 1e-9);
    }
}

#[cfg(test)]
mod rotary_tests {
    use super::*;

    #[test]
    fn a_moves_kinds_and_cylinder_diameter() {
        let o = AnalyzeOptions { rapid_rate: 3000.0, keep_segments: true };
        let a = analyze("(Cylinder Dia: 64.38)\nG90 G1 X10 F500\nG1 A90\nG91 G1 A-30 X5\n", &o);
        assert_eq!(rotary_kind(&a.info), Some("rotary"));
        assert_eq!(a.info.cylinder_diameter, Some(64.38));
        let last = a.segments.last().unwrap();
        assert_eq!(last.a, [90.0, 60.0]);
        assert_eq!(a.segments[a.segments.len() - 2].a, [0.0, 90.0], "a pure A move is a segment too");
        let b = analyze("G1 X1 Y1 A5 F100\n", &o);
        assert_eq!(rotary_kind(&b.info), Some("four_axis"));
        assert_eq!(rotary_kind(&analyze("G1 X1 Y1 F100\n", &o).info), None);
        assert_eq!(cylinder_diameter("; cylinder diameter: 30"), Some(30.0));
        assert_eq!(cylinder_diameter("(no size here)"), None);
    }
}
