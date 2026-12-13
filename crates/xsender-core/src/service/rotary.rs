//! Rotary (A axis): mode switch, the A→Y rewrite for a rotary on the Y port,
//! rotary settings, the rotary Z probe and file checks.
//!
//! Two wirings:
//! - A axis: a 4-axis board with its own A driver (TwoTrees TTC450 Ultra and
//!   TTC6050, 4-axis grblHAL). A words go to the board as they are; rotary
//!   settings live in $103 (steps per degree) and $113 (degrees per minute).
//! - Y port: the rotary motor replaces the Y motor on a 3-axis board. In
//!   rotary mode xsender writes the rotary values into $101/$111 (and $20/$21),
//!   sends A moves as Y moves, and puts the saved values back afterwards.
//!   This follows gSender's rotary mode for grbl.

use super::*;
use crate::config::{RotaryConfig, RotaryPort};

/// The settings swapped in Y-port rotary mode.
const Y_PORT_KEYS: [u32; 4] = [101, 111, 20, 21];

/// Rewrites the first A word of a line as a Y word when the line has no Y
/// word (degrees stay degrees; in inch mode the value is divided by 25.4 so
/// the firmware's mm-based steps per degree still match). Comments are left
/// alone.
pub fn a_to_y(line: &str, inch: bool) -> String {
    let code_end = line.find(';').unwrap_or(line.len());
    let mut in_paren = false;
    let mut a_at = None;
    let mut has_y = false;
    for (i, c) in line[..code_end].char_indices() {
        match c {
            '(' => in_paren = true,
            ')' => in_paren = false,
            'Y' | 'y' if !in_paren => has_y = true,
            'A' | 'a' if !in_paren && a_at.is_none() => a_at = Some(i),
            _ => {}
        }
    }
    let Some(i) = a_at else { return line.to_string() };
    if has_y {
        return line.to_string();
    }
    let rest = &line[i + 1..];
    let ws = rest.len() - rest.trim_start().len();
    let num: String = rest.trim_start().chars().take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+')).collect();
    let Ok(v) = num.parse::<f64>() else { return line.to_string() };
    let v = if inch { v / 25.4 } else { v };
    let end = i + 1 + ws + num.len();
    format!("{}Y{:.3}{}", &line[..i], v, &line[end..])
}

/// Rewrites a whole program for a Y-port rotary, following G20/G21.
pub fn program_a_to_y(lines: &[String]) -> Vec<String> {
    let mut inch = false;
    lines
        .iter()
        .map(|l| {
            let u = l.to_ascii_uppercase();
            let code = u.split(';').next().unwrap_or("");
            if code.contains("G20") {
                inch = true;
            }
            if code.contains("G21") {
                inch = false;
            }
            a_to_y(l, inch)
        })
        .collect()
}

/// The board has an A axis of its own.
pub fn board_has_a(st: &MachineState) -> bool {
    st.axis_letters().contains('A')
}

/// The rotary values a board with its own A axis holds ($103 steps per
/// degree, $113 max speed), when it reports both. On such a board these are
/// the truth: the maker set them for its rotary, so xsender shows and keeps
/// them and never writes its own over them unless a person saves new ones.
pub fn board_a_values(st: &MachineState, port: RotaryPort) -> Option<(f64, f64)> {
    if port != RotaryPort::AAxis {
        return None;
    }
    match (st.setting_f64(103), st.setting_f64(113)) {
        (Some(r), Some(m)) if r > 0.0 && m > 0.0 => Some((r, m)),
        _ => None,
    }
}

/// The Y values on the board ($101, $111); the rotary's while rotary mode is on
/// and it sits on the Y port.
fn y_port_values(st: &MachineState) -> Option<(f64, f64)> {
    st.setting_f64(101).zip(st.setting_f64(111))
}

/// The wiring in use: "a_axis" or "y_port".
pub fn effective_port(cfg: &RotaryConfig, st: &MachineState) -> RotaryPort {
    match cfg.port {
        RotaryPort::Auto if board_has_a(st) => RotaryPort::AAxis,
        RotaryPort::Auto => RotaryPort::YPort,
        p => p,
    }
}

/// Rotary surfacing: turns square or rough stock round.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(default)]
pub struct RotarySurfacingParams {
    /// Length to turn along X, from work X 0 (mm).
    pub length: f64,
    /// Diameter that fully clears the stock (for square stock: the diagonal) (mm).
    pub start_diameter: f64,
    /// Finished diameter (mm).
    pub final_diameter: f64,
    /// Depth taken off the radius per pass (mm).
    pub stepdown: f64,
    /// Bit diameter (mm).
    pub bit_diameter: f64,
    /// Advance per turn as a percentage of the bit diameter.
    pub stepover: f64,
    /// Cutting speed at the surface (mm/min).
    pub feed: f64,
    pub spindle_rpm: f64,
    /// Wait after spindle start (s); 0 = no wait.
    pub spindle_dwell: f64,
    /// Set the A angle back to 0 at the end without unwinding.
    pub reset_a: bool,
}

impl Default for RotarySurfacingParams {
    fn default() -> Self {
        RotarySurfacingParams {
            length: 100.0,
            start_diameter: 50.0,
            final_diameter: 40.0,
            stepdown: 2.0,
            bit_diameter: 6.35,
            stepover: 50.0,
            feed: 1500.0,
            spindle_rpm: 17000.0,
            spindle_dwell: 0.0,
            reset_a: true,
        }
    }
}

/// Makes a rotary surfacing program. Work zero: X 0 at one end of the stock,
/// Z 0 on the rotation axis (use the rotary Z probe), A 0 anywhere.
pub fn rotary_surfacing(p: &RotarySurfacingParams) -> Result<String> {
    let r0 = p.start_diameter / 2.0;
    let rf = p.final_diameter / 2.0;
    if !(p.length > 0.0 && p.length <= 5000.0) {
        bail!("length must be 0–5000 mm");
    }
    if !(rf > 0.0 && r0 > rf) {
        bail!("start diameter must be larger than the final diameter, and both above 0");
    }
    if !(p.stepdown > 0.0 && p.bit_diameter > 0.0 && p.stepover > 0.0 && p.stepover <= 100.0 && p.feed > 0.0) {
        bail!("stepdown, bit diameter, feed must be above 0; stepover 1–100%");
    }
    if (r0 - rf) / p.stepdown > 1000.0 {
        bail!("more than 1000 passes: use a larger stepdown");
    }
    let pitch = p.bit_diameter * p.stepover / 100.0;
    let turns = (p.length / pitch).max(1.0);
    let safe = r0 + 3.0;
    let f = |v: f64| fmt_num((v * 1000.0).round() / 1000.0);
    // Degrees per minute that give `feed` at the surface of radius r.
    let deg_feed = |r: f64| f(p.feed * 360.0 / (2.0 * std::f64::consts::PI * r.max(0.5)));
    let mut g = vec![
        "(xsender rotary surfacing)".to_string(),
        format!("(length {} mm, diameter {} -> {} mm, stepdown {} mm)", f(p.length), f(p.start_diameter), f(p.final_diameter), f(p.stepdown)),
        "G21 G90 G94".into(),
        format!("M3 S{}", f(p.spindle_rpm)),
    ];
    if p.spindle_dwell > 0.0 {
        g.push(format!("G4 P{}", f(p.spindle_dwell)));
    }
    g.push(format!("G0 Z{}", f(safe)));
    g.push("G0 X0 A0".into());
    let mut a = 0.0;
    let mut r = r0;
    let mut pass = 0;
    while r > rf + 1e-9 {
        let next = (r - p.stepdown).max(rf);
        let fwd = pass % 2 == 0;
        let s = if fwd { 1.0 } else { -1.0 };
        g.push(format!("(pass {} at diameter {})", pass + 1, f(next * 2.0)));
        if pass == 0 {
            g.push(format!("G1 Z{} F{}", f(r), f(p.feed * 0.2)));
        }
        // Ramp down over one turn, then one turn at depth.
        a += s * 360.0;
        g.push(format!("G1 Z{} A{} F{}", f(next), f(a), deg_feed(next)));
        a += s * 360.0;
        g.push(format!("G1 A{}", f(a)));
        // Spiral along the stock.
        a += s * 360.0 * turns;
        g.push(format!("G1 X{} A{}", if fwd { f(p.length) } else { "0".into() }, f(a)));
        a += s * 360.0;
        g.push(format!("G1 A{}", f(a)));
        r = next;
        pass += 1;
    }
    g.push(format!("G0 Z{}", f(safe)));
    g.push("G0 X0".into());
    g.push("M5".into());
    if p.reset_a {
        g.push("G10 L20 P0 A0".into());
    }
    g.push("M30".into());
    Ok(g.join("\n") + "\n")
}

/// Hole layouts for rotary track mounting (Sienci rotary track).
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum TrackLayout {
    /// The track does not line up with the bed: one pair, move and repeat.
    SinglePair,
    /// Standard track: 6 holes.
    #[default]
    SixHoles,
    /// Track with the 400 mm extension: 10 holes.
    TenHoles400,
    /// Track with the 460 mm extension: 10 holes.
    TenHoles460,
}

impl TrackLayout {
    /// Hole centres (X, Y) in mm from the first hole.
    pub fn holes(self) -> Vec<(f64, f64)> {
        let cols: &[f64] = match self {
            TrackLayout::SinglePair => &[0.0],
            TrackLayout::SixHoles => &[0.0, 360.0, 720.0],
            TrackLayout::TenHoles400 => &[0.0, 360.0, 720.0, 810.0, 1110.0],
            TrackLayout::TenHoles460 => &[0.0, 360.0, 720.0, 800.0, 1180.0],
        };
        let mut v = vec![];
        for (i, x) in cols.iter().enumerate() {
            let rows = if i % 2 == 0 { [0.0, 80.0] } else { [80.0, 0.0] };
            for y in rows {
                v.push((*x, y));
            }
        }
        v
    }
}

/// Boring the mounting holes for a rotary track.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(default)]
pub struct TrackHolesParams {
    pub layout: TrackLayout,
    /// Bit diameter (mm); 6.35 (1/4") or 3.175 (1/8").
    pub bit_diameter: f64,
    /// Hole diameter (mm).
    pub hole_diameter: f64,
    /// Hole depth (mm).
    pub depth: f64,
    /// Depth per turn of the helix (mm).
    pub pitch: f64,
    pub feed: f64,
    pub spindle_rpm: f64,
}

impl Default for TrackHolesParams {
    fn default() -> Self {
        TrackHolesParams { layout: TrackLayout::SixHoles, bit_diameter: 6.35, hole_diameter: 12.0, depth: 15.24, pitch: 0.5, feed: 1000.0, spindle_rpm: 18000.0 }
    }
}

/// Makes the track hole program (helical boring). Work zero: X/Y on the first
/// hole centre, Z 0 on the bed surface.
pub fn track_holes(p: &TrackHolesParams) -> Result<String> {
    if !(p.bit_diameter > 0.0 && p.hole_diameter > p.bit_diameter) {
        bail!("the hole must be wider than the bit");
    }
    if !(p.depth > 0.0 && p.depth <= 100.0 && p.pitch > 0.0 && p.feed > 0.0) {
        bail!("depth must be 0–100 mm; pitch and feed above 0");
    }
    let f = |v: f64| fmt_num((v * 1000.0).round() / 1000.0);
    let rp = (p.hole_diameter - p.bit_diameter) / 2.0;
    let holes = p.layout.holes();
    let mut g = vec![
        "(xsender rotary track mounting holes)".to_string(),
        format!("({} holes, {} mm wide, {} mm deep, {} mm bit)", holes.len(), f(p.hole_diameter), f(p.depth), f(p.bit_diameter)),
        "G21 G90 G94 G17".into(),
        format!("M3 S{}", f(p.spindle_rpm)),
        "G0 Z5".into(),
    ];
    for (n, (cx, cy)) in holes.iter().enumerate() {
        g.push(format!("(hole {})", n + 1));
        g.push(format!("G0 X{} Y{}", f(cx + rp), f(*cy)));
        g.push(format!("G1 Z0 F{}", f(p.feed / 3.0)));
        let mut z = 0.0;
        while z > -p.depth + 1e-9 {
            z = (z - p.pitch).max(-p.depth);
            g.push(format!("G2 X{} Y{} Z{} I{} J0 F{}", f(cx + rp), f(*cy), f(z), f(-rp), f(p.feed)));
        }
        g.push(format!("G2 X{} Y{} I{} J0", f(cx + rp), f(*cy), f(-rp)));
        g.push(format!("G1 X{} Y{}", f(*cx), f(*cy)));
        g.push("G0 Z5".into());
    }
    g.push("M5".into());
    g.push("M30".into());
    Ok(g.join("\n") + "\n")
}

impl Service {
    /// A moves must be sent as Y moves right now.
    pub(super) fn rotary_y_active(&self) -> bool {
        let c = self.config().rotary;
        c.enabled && effective_port(&c, &self.inner.ctl.state()) == RotaryPort::YPort
    }

    /// The lines the controller streams for the loaded file.
    pub(super) fn stream_lines(&self, lines: &Arc<Vec<String>>) -> Arc<Vec<String>> {
        if self.rotary_y_active() {
            Arc::new(program_a_to_y(lines))
        } else {
            lines.clone()
        }
    }

    /// Reloads the loaded file into the controller (after a mode change). Only
    /// while `change_program` is held.
    pub(super) async fn reload_stream(&self) -> Result<()> {
        let Some(f) = self.loaded_file() else { return Ok(()) };
        // Other lines go out now: an approval for the old ones is over.
        self.inner.file_rev.fetch_add(1, Ordering::Relaxed);
        let spec = JobSpec { name: f.name.clone(), lines: self.stream_lines(&f.lines), estimated_seconds: f.info.estimated_seconds };
        self.inner.ctl.load(spec).await
    }

    pub(super) fn rotary_status(&self) -> Value {
        let c = self.config().rotary;
        let st = self.inner.ctl.state();
        let port = effective_port(&c, &st);
        let file = self.loaded_file().map(|f| xsender_gcode::rotary_kind(&f.info));
        // A board with its own A axis: its values are the ones in use.
        let board = board_a_values(&st, port);
        // Values saved while not connected that the board does not have: show
        // them, so nothing is lost without a word.
        let in_use = board.or_else(|| if c.enabled { y_port_values(&st) } else { None });
        let pending = in_use.and_then(|b| {
            let differs = |v: &f64, on_board: f64| (v - on_board).abs() > 1e-6;
            let resolution = c.unwritten.resolution.filter(|v| differs(v, b.0));
            let max_rate = c.unwritten.max_rate.filter(|v| differs(v, b.1));
            (resolution.is_some() || max_rate.is_some()).then(|| json!({ "resolution": resolution, "max_rate": max_rate, "note": "saved in xsender while not connected; not on the board yet – save it in rotary settings again to write it" }))
        });
        json!({
            "not_on_board": pending,
            "enabled": c.enabled,
            "port": port,
            "board_has_a": board_has_a(&st),
            "a_sent_as_y": c.enabled && port == RotaryPort::YPort,
            "resolution": board.map_or(c.resolution, |b| b.0),
            "max_rate": board.map_or(c.max_rate, |b| b.1),
            "values_from": if board.is_some() { "board" } else { "xsender" },
            "firmware": {
                "steps_per_deg": st.settings.get(&if port == RotaryPort::AAxis { 103 } else { 101 }),
                "max_rate": st.settings.get(&if port == RotaryPort::AAxis { 113 } else { 111 }),
            },
            "file_kind": file.flatten(),
            "axis_height": crate::profiles::get(&self.config().machine_profile).and_then(|p| p.rotary).and_then(|r| r.axis_height),
            "position_deg": if c.enabled && port == RotaryPort::YPort { Some(st.status.wpos[1]) } else { st.status.a },
        })
    }

    fn rotary_require_idle(&self) -> Result<MachineState> {
        let st = self.require_connected()?;
        if st.job_active() {
            bail!("a job is running; stop it first");
        }
        if st.status.state != "Idle" {
            bail!("machine must be Idle (now {})", st.status.state);
        }
        Ok(st)
    }

    async fn set_setting(&self, key: u32, value: &str) -> Result<()> {
        self.send(&format!("${key}={value}")).await?;
        Ok(())
    }

    pub(super) fn machine_profiles(&self) -> Value {
        let st = self.inner.ctl.state();
        let s = crate::profiles::suggest_for(&st);
        json!({
            "current": self.config().machine_profile,
            "suggested": s.map(|s| s.0),
            "suggested_by": s.map(|s| s.1),
            "machine": st.connection.machine,
            "profiles": crate::profiles::all(),
        })
    }

    /// Chooses a machine profile: takes its rotary preset into the rotary
    /// settings and, when asked, writes its firmware values (the old values
    /// are returned so they can be put back).
    pub(super) async fn machine_profile_set(&self, id: &str, apply_settings: bool) -> Result<Value> {
        let p = crate::profiles::get(id).ok_or_else(|| anyhow!("unknown machine profile {id}; see machine_profiles"))?;
        let mut c = self.config();
        if c.rotary.enabled {
            bail!("turn rotary mode off before changing the machine profile");
        }
        let mut rotary_changed = false;
        if let Some(r) = &p.rotary {
            c.rotary.port = r.port;
            c.rotary.resolution = r.resolution;
            c.rotary.max_rate = r.max_rate;
            rotary_changed = true;
            // The board's own A values win over the preset (see `board_a_values`).
            let st = self.inner.ctl.state();
            if let Some((res, max)) = board_a_values(&st, effective_port(&c.rotary, &st)) {
                c.rotary.resolution = res;
                c.rotary.max_rate = max;
            }
            c.rotary.unwritten = Default::default();
        }
        let mut before = serde_json::Map::new();
        let mut sent = vec![];
        if apply_settings && !p.settings.is_empty() {
            let st = self.rotary_require_idle()?;
            for (k, v) in &p.settings {
                before.insert(format!("${k}"), json!(st.settings.get(k)));
                self.set_setting(*k, v).await?;
                sent.push(format!("${k}={v}"));
            }
            let _ = self.send("$$").await;
        }
        c.machine_profile = p.id.to_string();
        {
            let mut cfg = self.inner.cfg.lock().unwrap();
            *cfg = c;
            cfg.save()?;
        }
        Ok(json!({ "profile": p, "rotary_preset_applied": rotary_changed, "sent": sent, "before": before }))
    }

    /// Turns rotary mode on or off.
    pub(super) async fn rotary_mode(&self, on: bool) -> Result<Value> {
        let _program = self.change_program()?;
        let st = self.rotary_require_idle()?;
        let mut c = self.config().rotary;
        let port = effective_port(&c, &st);
        let mut sent = vec![];
        if port == RotaryPort::YPort {
            if on && !c.enabled {
                // Keep the machine's own values to put back later.
                c.saved = Y_PORT_KEYS.iter().filter_map(|k| st.settings.get(k).map(|v| (format!("${k}"), v.trim().to_string()))).collect();
                if c.saved.len() < Y_PORT_KEYS.len() {
                    bail!("could not read $101 $111 $20 $21 from the board; read the settings ($$) first");
                }
                let values = [
                    (101, fmt_num(c.resolution)),
                    (111, fmt_num(c.max_rate)),
                    (20, if c.force_soft_limits { "1".into() } else { "0".into() }),
                    (21, if c.force_hard_limits { "1".into() } else { "0".into() }),
                ];
                // Y zero at the current angle, so the A angle reads from here.
                self.send("G10 L20 P1 Y0").await?;
                sent.push("G10 L20 P1 Y0".to_string());
                for (k, v) in values {
                    self.set_setting(k, &v).await?;
                    sent.push(format!("${k}={v}"));
                }
                c.unwritten = Default::default();
            } else if on {
                // Already on: only values saved while not connected are missing.
                for (k, v) in [(101, c.unwritten.resolution.take()), (111, c.unwritten.max_rate.take())] {
                    if let Some(v) = v {
                        self.set_setting(k, &fmt_num(v)).await?;
                        sent.push(format!("${k}={}", fmt_num(v)));
                    }
                }
            } else if c.enabled {
                for (k, v) in c.saved.clone() {
                    let key: u32 = k.trim_start_matches('$').parse().unwrap_or(0);
                    self.set_setting(key, &v).await?;
                    sent.push(format!("{k}={v}"));
                }
                c.saved.clear();
            }
            let _ = self.send("$$").await;
            self.send("G4 P0.5").await?;
        } else if on {
            // A real A axis: the board's own values are right for its rotary
            // (TwoTrees ships $103=35.556, $113=4000). Writing xsender's over
            // them made every turn short and the motor too fast. Take the
            // board's values instead; only `rotary_settings` writes A values.
            // Values the person saved while not connected stay as they are
            // (`rotary_status` reports them under `not_on_board`).
            if let Some((res, max)) = board_a_values(&st, port) {
                c.resolution = c.unwritten.resolution.unwrap_or(res);
                c.max_rate = c.unwritten.max_rate.unwrap_or(max);
            }
        }
        c.enabled = on;
        {
            let mut cfg = self.inner.cfg.lock().unwrap();
            cfg.rotary = c;
            cfg.save()?;
        }
        self.reload_stream().await?;
        let mut out = self.rotary_status();
        out["sent"] = json!(sent);
        Ok(out)
    }

    /// Saves the rotary resolution and speed and writes them to the firmware
    /// where they are live (A axis always; Y port while rotary mode is on).
    pub(super) async fn rotary_settings(&self, resolution: Option<f64>, max_rate: Option<f64>) -> Result<Value> {
        if resolution.is_some_and(|r| !(r > 0.0 && r < 100_000.0)) {
            bail!("resolution must be between 0 and 100000 steps per degree");
        }
        if max_rate.is_some_and(|r| !(r > 0.0 && r < 1_000_000.0)) {
            bail!("max_rate must be above 0 degrees per minute");
        }
        let st = self.inner.ctl.state();
        let mut c = self.config().rotary;
        if let Some(r) = resolution {
            c.resolution = r;
        }
        if let Some(r) = max_rate {
            c.max_rate = r;
        }
        let port = effective_port(&c, &st);
        let live = st.connection.state == ConnState::Connected && (port == RotaryPort::AAxis || c.enabled);
        let mut sent = vec![];
        if live {
            self.rotary_require_idle()?;
            let (kr, km) = if port == RotaryPort::AAxis { (103, 113) } else { (101, 111) };
            for (k, v, given) in [(kr, c.resolution, resolution.is_some()), (km, c.max_rate, max_rate.is_some())] {
                if given {
                    self.set_setting(k, &fmt_num(v)).await?;
                    sent.push(format!("${k}={}", fmt_num(v)));
                }
            }
            let _ = self.send("$$").await;
        }
        let offline = st.connection.state != ConnState::Connected;
        for (given, waits) in [(resolution, &mut c.unwritten.resolution), (max_rate, &mut c.unwritten.max_rate)] {
            if given.is_some() {
                *waits = given.filter(|_| offline);
            }
        }
        {
            let mut cfg = self.inner.cfg.lock().unwrap();
            cfg.rotary = c.clone();
            cfg.save()?;
        }
        let mut out = self.rotary_status();
        out["sent"] = json!(sent);
        out["config"] = json!(c);
        Ok(out)
    }

    /// Finds the rotary centre in Y: touches the stock (or chuck) from the
    /// back and the front, sets work Y 0 halfway, then probes Z there and sets
    /// it to `offset` above the axis. Start above the middle of the stock.
    pub(super) async fn rotary_find_center(&self, offset: Option<f64>, reach: Option<f64>, below: Option<f64>) -> Result<Value> {
        let st = self.rotary_require_idle()?;
        self.require_spindle_off(&st, "probe")?;
        if self.rotary_y_active() {
            bail!("turn rotary mode off first: the Y axis must move the gantry for this");
        }
        let c = self.config().rotary;
        let off = offset.unwrap_or(c.probe_z_offset);
        let reach = reach.unwrap_or(32.0);
        let below = below.unwrap_or(3.0);
        if !(0.0..=500.0).contains(&off) || !(5.0..=200.0).contains(&reach) || !(0.5..=50.0).contains(&below) {
            bail!("offset 0–500 mm, reach 5–200 mm, below 0.5–50 mm");
        }
        let start_y = st.status.mpos[1];
        let res: Result<(f64, f64, f64)> = async {
            self.send("G91").await?;
            self.send("G21").await?;
            self.tc_probe("G38.2 Z-30 F150".into()).await?;
            self.send("G0 Z2").await?;
            // Back side: come in from +Y.
            self.send(&format!("G0 Y{}", fmt_num(reach))).await?;
            self.send(&format!("G0 Z{}", fmt_num(-(2.0 + below)))).await?;
            self.tc_probe(format!("G38.2 Y{} F150", fmt_num(-reach))).await?;
            self.send("G0 Y1").await?;
            let rear = self.tc_probe("G38.2 Y-2 F50".into()).await?[1];
            self.send("G0 Y1").await?;
            self.send(&format!("G0 Z{}", fmt_num(2.0 + below))).await?;
            // Front side: come in from -Y.
            self.send(&format!("G53 G0 Y{}", fmt_num(start_y - reach))).await?;
            self.send(&format!("G0 Z{}", fmt_num(-(2.0 + below)))).await?;
            self.tc_probe(format!("G38.2 Y{} F150", fmt_num(reach))).await?;
            self.send("G0 Y-1").await?;
            let front = self.tc_probe("G38.2 Y2 F50".into()).await?[1];
            self.send("G0 Y-1").await?;
            self.send(&format!("G0 Z{}", fmt_num(2.0 + below))).await?;
            let centre = (rear + front) / 2.0;
            self.send(&format!("G53 G0 Y{}", fmt_num(centre))).await?;
            self.send("G10 L20 P0 Y0").await?;
            // Z on top of the stock at the centre.
            self.tc_probe("G38.2 Z-7 F150".into()).await?;
            self.send("G0 Z1").await?;
            let z = self.tc_probe("G38.2 Z-2 F50".into()).await?[2];
            self.send(&format!("G10 L20 P0 Z{}", fmt_num(off))).await?;
            self.send("G0 Z2").await?;
            self.send("G90").await?;
            Ok((rear, front, z))
        }
        .await;
        let (rear, front, z) = match res {
            Ok(v) => v,
            Err(e) => {
                self.end_relative_mode().await;
                return Err(e);
            }
        };
        self.sync().await?;
        {
            let mut zz = self.inner.zeros.lock().unwrap();
            zz.zeroed_since_home[1] = true;
            zz.zeroed_since_home[2] = true;
        }
        let _ = self.send("$#").await;
        Ok(json!({ "rear_y": rear, "front_y": front, "centre_y": (rear + front) / 2.0, "width": rear - front, "top_z": z, "z_set_to": off }))
    }

    /// Probes Z on the rotary: the touched surface becomes `offset` above the
    /// rotation axis, so work Z 0 is the axis centre (gSender's routine).
    pub(super) async fn rotary_probe_z(&self, offset: Option<f64>) -> Result<Value> {
        let st = self.rotary_require_idle()?;
        self.require_spindle_off(&st, "probe")?;
        let c = self.config().rotary;
        if !c.enabled && effective_port(&c, &st) == RotaryPort::YPort {
            bail!("turn rotary mode on first (the rotary is on the Y port)");
        }
        let off = offset.unwrap_or(c.probe_z_offset);
        // Negative: the touched surface is below the axis (for example the
        // bed under a chuck rotary whose axis height is known).
        if !(-500.0..=500.0).contains(&off) {
            bail!("offset must be -500–500 mm");
        }
        let lines = [
            "G91".to_string(),
            "G21".into(),
            "G38.2 Z-30 F150".into(),
            "G0 Z1".into(),
            "G38.2 Z-2 F50".into(),
            "G4 P0.15".into(),
            format!("G10 L20 P0 Z{}", fmt_num(off)),
            "G0 Z2".into(),
            "G90".into(),
        ];
        for l in &lines {
            let r = if l.starts_with("G38") { self.tc_probe(l.clone()).await.map(drop) } else { self.send(l).await.map(drop) };
            if let Err(e) = r {
                self.end_relative_mode().await;
                return Err(e);
            }
        }
        self.sync().await?;
        self.inner.zeros.lock().unwrap().zeroed_since_home[2] = true;
        let _ = self.send("$#").await;
        Ok(json!({ "z_set_to": off, "gcode": lines }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_words_become_y_words() {
        assert_eq!(a_to_y("G1 X10 A90 F500", false), "G1 X10 Y90.000 F500");
        assert_eq!(a_to_y("G0 A-45.5", false), "G0 Y-45.500");
        assert_eq!(a_to_y("G1 A 12", false), "G1 Y12.000");
        assert_eq!(a_to_y("G1 A25.4", true), "G1 Y1.000");
        assert_eq!(a_to_y("G1 Y5 A10", false), "G1 Y5 A10", "a Y word wins: four-axis lines are left alone");
        assert_eq!(a_to_y("(A comment) G1 X1", false), "(A comment) G1 X1");
        assert_eq!(a_to_y("G1 X1 ; turn A90", false), "G1 X1 ; turn A90");
        assert_eq!(a_to_y("$J=G21G91A10F1000", false), "$J=G21G91Y10.000F1000");
        let p = program_a_to_y(&["G20".into(), "G1 A25.4".into(), "G21".into(), "G1 A25.4".into()]);
        assert_eq!(p, ["G20", "G1 Y1.000", "G21", "G1 Y25.400"]);
    }
}
