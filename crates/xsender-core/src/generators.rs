//! G-code generators: surfacing, job outline, probing sequences.

use crate::config::ProbeConfig;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use xsender_gcode::{fmt_num as n, Segment};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SurfacePattern {
    Zigzag,
    Spiral,
}

/// Where the surfaced area sits relative to the start point.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Default)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceStart {
    /// The start point is the lower-left corner.
    #[default]
    LowerLeft,
    /// The start point is the centre.
    Center,
}

/// Axis of the long zigzag passes.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Default)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceAxis {
    #[default]
    X,
    Y,
}

/// Surfacing (spoilboard / stock flattening) job, starting at work X0 Y0.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SurfacingParams {
    /// Size along X (mm).
    pub width: f64,
    /// Size along Y (mm).
    pub length: f64,
    /// Total depth to remove (mm, positive).
    pub depth: f64,
    /// Depth per pass (mm, positive).
    #[serde(default = "d_stepdown")]
    pub stepdown: f64,
    /// Bit diameter (mm).
    pub bit_diameter: f64,
    /// Stepover as a fraction of the bit diameter (0.1-0.9).
    #[serde(default = "d_stepover")]
    pub stepover: f64,
    /// Feed (mm/min).
    pub feed: f64,
    /// Spindle RPM.
    pub rpm: f64,
    #[serde(default = "d_pattern")]
    pub pattern: SurfacePattern,
    /// Safe Z above the stock (mm).
    #[serde(default = "d_safe")]
    pub safe_z: f64,
    /// Turn flood coolant on.
    #[serde(default)]
    pub flood: bool,
    #[serde(default)]
    pub mist: bool,
    /// Seconds to wait for spindle spin-up.
    #[serde(default = "d_dwell")]
    pub spindle_dwell: f64,
    #[serde(default)]
    pub start: SurfaceStart,
    /// Zigzag: the axis of the long passes. Spiral: X goes clockwise first,
    /// Y goes counter-clockwise first.
    #[serde(default)]
    pub direction: SurfaceAxis,
    /// Work X/Y of the start point (default 0, 0: work zero).
    #[serde(default)]
    pub origin: [f64; 2],
}

fn d_stepdown() -> f64 { 1.0 }
fn d_stepover() -> f64 { 0.4 }
fn d_pattern() -> SurfacePattern { SurfacePattern::Zigzag }
fn d_safe() -> f64 { 5.0 }
fn d_dwell() -> f64 { 3.0 }

pub fn surfacing(p: &SurfacingParams) -> anyhow::Result<String> {
    anyhow::ensure!(p.width > 0.0 && p.length > 0.0, "width and length must be positive");
    anyhow::ensure!(p.depth > 0.0 && p.stepdown > 0.0, "depth and stepdown must be positive");
    anyhow::ensure!(p.bit_diameter > 0.0, "bit diameter must be positive");
    anyhow::ensure!((0.05..=0.95).contains(&p.stepover), "stepover must be between 0.05 and 0.95");
    anyhow::ensure!(p.feed > 0.0, "feed must be positive");
    anyhow::ensure!(p.bit_diameter < p.width.min(p.length), "the bit is wider than the area");
    let step = p.bit_diameter * p.stepover;
    let r = p.bit_diameter / 2.0;
    // Work offset of local (0, 0).
    let (ox, oy) = match p.start {
        SurfaceStart::LowerLeft => (p.origin[0], p.origin[1]),
        SurfaceStart::Center => (p.origin[0] - p.width / 2.0, p.origin[1] - p.length / 2.0),
    };
    // Paths are made in (a, b): a is the first axis. With Y, a is Y.
    let swap = p.direction == SurfaceAxis::Y;
    let (alen, blen) = if swap { (p.length, p.width) } else { (p.width, p.length) };
    let w = |a: Option<f64>, b: Option<f64>| -> String {
        let (x, y) = if swap { (b, a) } else { (a, b) };
        let mut v = vec![];
        if let Some(x) = x {
            v.push(format!("X{}", n(x + ox)));
        }
        if let Some(y) = y {
            v.push(format!("Y{}", n(y + oy)));
        }
        v.join(" ")
    };
    let mut g = vec![
        "(xsender surfacing)".to_string(),
        format!("(size {} x {} mm, depth {} mm, bit {} mm)", n(p.width), n(p.length), n(p.depth), n(p.bit_diameter)),
        "G21 G90 G17 G94".into(),
        format!("G0 Z{}", n(p.safe_z)),
        format!("G0 {}", w(Some(0.0), Some(0.0))),
        format!("M3 S{}", n(p.rpm)),
    ];
    if p.flood { g.push("M8".into()); }
    if p.mist { g.push("M7".into()); }
    if p.spindle_dwell > 0.0 { g.push(format!("G4 P{}", n(p.spindle_dwell))); }
    let passes = (p.depth / p.stepdown).ceil() as usize;
    for pass in 1..=passes {
        let z = -(p.stepdown * pass as f64).min(p.depth);
        g.push(format!("(pass {pass} of {passes}, Z{})", n(z)));
        g.push(format!("G0 {}", w(Some(r), Some(r))));
        g.push(format!("G1 Z{} F{}", n(z), n(p.feed / 2.0)));
        match p.pattern {
            SurfacePattern::Zigzag => {
                let mut b = r;
                let mut fwd = true;
                let bmax = blen - r;
                loop {
                    let a = if fwd { alen - r } else { r };
                    g.push(format!("G1 {} F{}", w(Some(a), Some(b)), n(p.feed)));
                    fwd = !fwd;
                    if b >= bmax - 1e-9 { break; }
                    b = (b + step).min(bmax);
                    g.push(format!("G1 {}", w(None, Some(b))));
                }
            }
            SurfacePattern::Spiral => {
                let (mut a0, mut b0, mut a1, mut b1) = (r, r, alen - r, blen - r);
                while a0 <= a1 && b0 <= b1 {
                    g.push(format!("G1 {} F{}", w(Some(a1), Some(b0)), n(p.feed)));
                    g.push(format!("G1 {}", w(None, Some(b1))));
                    g.push(format!("G1 {}", w(Some(a0), None)));
                    let nb0 = b0 + step;
                    if nb0 > b1 { break; }
                    g.push(format!("G1 {}", w(None, Some(nb0))));
                    a0 += step; b0 = nb0; a1 -= step; b1 -= step;
                    if a0 > a1 { break; }
                    g.push(format!("G1 {}", w(Some(a0), None)));
                }
            }
        }
        g.push(format!("G0 Z{}", n(p.safe_z)));
    }
    g.push("M5".into());
    if p.flood || p.mist { g.push("M9".into()); }
    g.push(format!("G0 {}", w(Some(0.0), Some(0.0))));
    g.push("M30".into());
    Ok(g.join("\n") + "\n")
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum OutlineStyle {
    /// Bounding rectangle.
    Square,
    /// Convex hull of the toolpath (closer to the real shape).
    Detailed,
}

/// G-code that traces the job outline at a safe height (work coordinates).
pub fn outline(segments: &[Segment], style: OutlineStyle, safe_z: f64, feed: f64) -> Vec<String> {
    let pts: Vec<(f64, f64)> = segments.iter().skip(1).flat_map(|s| [(s.from[0], s.from[1]), (s.to[0], s.to[1])]).collect();
    let pts = if pts.is_empty() { segments.iter().map(|s| (s.to[0], s.to[1])).collect() } else { pts };
    if pts.is_empty() {
        return vec![];
    }
    let poly = match style {
        OutlineStyle::Square => {
            let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for (x, y) in &pts {
                x0 = x0.min(*x); y0 = y0.min(*y); x1 = x1.max(*x); y1 = y1.max(*y);
            }
            vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
        }
        OutlineStyle::Detailed => convex_hull(pts),
    };
    let mv = if feed > 0.0 { format!("G1 F{}", n(feed)) } else { "G0".into() };
    let mut g = vec!["G21 G90".into(), format!("G0 Z{}", n(safe_z))];
    g.push(format!("G0 X{} Y{}", n(poly[0].0), n(poly[0].1)));
    for (x, y) in poly.iter().skip(1).chain(std::iter::once(&poly[0])) {
        g.push(format!("{mv} X{} Y{}", n(*x), n(*y)));
    }
    g
}

fn convex_hull(mut p: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    p.sort_by(|a, b| a.partial_cmp(b).unwrap());
    p.dedup();
    if p.len() < 3 {
        return p;
    }
    let cross = |o: (f64, f64), a: (f64, f64), b: (f64, f64)| (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0);
    let mut lower: Vec<(f64, f64)> = vec![];
    for &q in &p {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], q) <= 0.0 {
            lower.pop();
        }
        lower.push(q);
    }
    let mut upper: Vec<(f64, f64)> = vec![];
    for &q in p.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], q) <= 0.0 {
            upper.pop();
        }
        upper.push(q);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Which probing routine to run.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ProbeKind {
    Z,
    Xyz,
    Xy,
    X,
    Y,
}

/// Corner of the stock the plate sits on.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Corner {
    #[default]
    FrontLeft,
    FrontRight,
    BackLeft,
    BackRight,
}

impl Corner {
    /// Direction to probe toward the stock edge along X and Y (+1 or -1).
    pub fn dirs(self) -> (f64, f64) {
        match self {
            Corner::FrontLeft => (1.0, 1.0),
            Corner::FrontRight => (-1.0, 1.0),
            Corner::BackLeft => (1.0, -1.0),
            Corner::BackRight => (-1.0, -1.0),
        }
    }
}

/// The G54..G59 offset that makes machine position `machine` read `work`,
/// when the board also adds `shift` (its G92 offset plus tool length offset).
pub fn wcs_offset(machine: f64, work: f64, shift: f64) -> f64 {
    machine - work - shift
}

/// One step of a probing routine.
#[derive(Debug, Clone, PartialEq)]
pub enum ProbeStep {
    /// Send this line and wait for ok.
    Send(String),
    /// Wait for the machine to be idle.
    Sync,
    /// Probe: send this G38.2 line, require a successful touch, remember it as `axis`.
    Touch { line: String, axis: usize, slow: bool },
    /// Set the work offset on `axis` so the last slow touch reads `value` (work coords).
    SetFromTouch { axis: usize, value: f64 },
}

/// Builds a probing routine. The bit must start above the plate (Z) or above
/// the plate near the chosen corner (XYZ/XY/X/Y).
pub fn probe_steps(kind: ProbeKind, corner: Corner, c: &ProbeConfig) -> Vec<ProbeStep> {
    use crate::config::PlateKind;
    use ProbeStep::*;
    // G94: with G93 the feed would be a time, and the touch far too fast.
    let mut s = vec![Send("G91 G21".into()), Send("G94".into())];
    // A 3D probe touches the stock itself: its tip is the "bit" and there is
    // no plate to subtract.
    let (r, z_top, wall) = match c.plate {
        PlateKind::Probe3d => (c.tip_diameter / 2.0, -c.z_offset, 0.0),
        _ => (c.bit_diameter / 2.0, c.z_thickness, c.xy_thickness),
    };
    let travel = |axes: &str| if c.travel_feed > 0.0 { format!("G1 {axes} F{}", n(c.travel_feed)) } else { format!("G0 {axes}") };
    let (dx, dy) = corner.dirs();
    let touch2 = |axis: usize, dir: f64, s: &mut Vec<ProbeStep>| {
        let l = ['X', 'Y', 'Z'][axis];
        s.push(Touch { line: format!("G38.2 {l}{} F{}", n(dir * c.distance), n(c.fast_feed)), axis, slow: false });
        s.push(Send(format!("G0 {l}{}", n(-dir * c.retract))));
        s.push(Touch { line: format!("G38.2 {l}{} F{}", n(dir * (c.retract + 1.0)), n(c.slow_feed)), axis, slow: true });
    };
    let do_z = matches!(kind, ProbeKind::Z | ProbeKind::Xyz);
    // Height above the touch point the bit sits at, to compute the final lift.
    let mut above = 0.0;
    if do_z {
        touch2(2, -1.0, &mut s);
        s.push(SetFromTouch { axis: 2, value: z_top });
        s.push(Send(format!("G0 Z{}", n(c.retract))));
        above = c.retract;
    }
    if kind != ProbeKind::Z {
        // For XY probing the bit drops beside the plate. When Z was just probed it
        // is `retract` above the plate top; drop below the top by `xy_depth`.
        let drop = if do_z { c.retract + c.xy_depth } else { c.xy_depth };
        let edge = |axis: usize, dir: f64, s: &mut Vec<ProbeStep>| {
            let l = ['X', 'Y', 'Z'][axis];
            // Move away from the plate (opposite to probe dir), drop, probe toward it.
            s.push(Send(travel(&format!("{l}{}", n(-dir * c.xy_clearance)))));
            s.push(Send(travel(&format!("Z{}", n(-drop)))));
            touch2(axis, dir, s);
            // Contact: bit edge touches the plate wall, which is `wall` outside
            // the stock edge. Bit centre at the stock edge reads -dir*(r + wall).
            s.push(SetFromTouch { axis, value: -dir * (r + wall) });
            s.push(Send(format!("G0 {l}{}", n(-dir * c.retract))));
            s.push(Send(travel(&format!("Z{}", n(drop)))));
        };
        if matches!(kind, ProbeKind::Xyz | ProbeKind::Xy | ProbeKind::X) {
            edge(0, dx, &mut s);
            if matches!(kind, ProbeKind::Xyz | ProbeKind::Xy) {
                // Return over the plate before probing Y.
                s.push(Send(travel(&format!("X{}", n(dx * (c.xy_clearance + c.retract))))));
            }
        }
        if matches!(kind, ProbeKind::Xyz | ProbeKind::Xy | ProbeKind::Y) {
            edge(1, dy, &mut s);
        }
    }
    if c.final_retract > above {
        s.push(Send(format!("G0 Z{}", n(c.final_retract - above))));
    }
    s.push(Send("G90".into()));
    s
}

/// Plain text of a routine, one line per step, for previews and dry runs.
pub fn probe_plan_lines(steps: &[ProbeStep]) -> Vec<String> {
    steps
        .iter()
        .map(|st| match st {
            ProbeStep::Send(l) => l.clone(),
            ProbeStep::Sync => "(wait for idle)".into(),
            ProbeStep::Touch { line, .. } => line.clone(),
            ProbeStep::SetFromTouch { axis, value } => format!("(set {} zero so the touch reads {})", ['X', 'Y', 'Z'][*axis], n(*value)),
        })
        .collect()
}

/// Tool path of a routine relative to its start point, assuming each touch
/// happens at the end of its search move (for preview drawing).
pub fn probe_plan_path(steps: &[ProbeStep]) -> Vec<[f64; 3]> {
    let mut p = [0.0f64; 3];
    let mut out = vec![p];
    for st in steps {
        let line = match st {
            ProbeStep::Send(l) => l,
            ProbeStep::Touch { line, .. } => line,
            _ => continue,
        };
        let mut moved = false;
        for w in line.split_whitespace() {
            let (c, v) = w.split_at(1);
            let i = match c {
                "X" => 0,
                "Y" => 1,
                "Z" => 2,
                _ => continue,
            };
            if let Ok(v) = v.parse::<f64>() {
                // Touches stop early; the preview shortens search moves.
                let v = if matches!(st, ProbeStep::Touch { slow: false, .. }) { v * 0.5 } else { v };
                p[i] += v;
                moved = true;
            }
        }
        if moved {
            out.push(p);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surfacing_stays_inside_and_reaches_depth() {
        let p = SurfacingParams {
            width: 100.0, length: 50.0, depth: 2.0, stepdown: 1.0, bit_diameter: 20.0, stepover: 0.5,
            feed: 2000.0, rpm: 18000.0, pattern: SurfacePattern::Zigzag, safe_z: 5.0, flood: false, mist: false, spindle_dwell: 1.0,
            start: SurfaceStart::LowerLeft, direction: SurfaceAxis::X, origin: [0.0, 0.0],
        };
        for pat in [SurfacePattern::Zigzag, SurfacePattern::Spiral] {
            let g = surfacing(&SurfacingParams { pattern: pat, ..p.clone() }).unwrap();
            let a = xsender_gcode::analyze(&g, &Default::default());
            let b = a.info.cut_bounds.unwrap();
            assert!(b.min[0] >= 10.0 - 1e-9 && b.max[0] <= 90.0 + 1e-9, "{b:?}");
            assert!(b.min[1] >= 10.0 - 1e-9 && b.max[1] <= 40.0 + 1e-9, "{b:?}");
            assert!((b.min[2] + 2.0).abs() < 1e-9);
            assert!(a.info.spindle_used && a.info.program_end);
            assert!(a.info.invalid_lines.is_empty() && a.info.unsupported.is_empty());
        }
    }

    #[test]
    fn surfacing_start_direction_and_origin() {
        let p = SurfacingParams {
            width: 100.0, length: 50.0, depth: 1.0, stepdown: 1.0, bit_diameter: 20.0, stepover: 0.5,
            feed: 2000.0, rpm: 18000.0, pattern: SurfacePattern::Zigzag, safe_z: 5.0, flood: true, mist: true, spindle_dwell: 2.0,
            start: SurfaceStart::Center, direction: SurfaceAxis::X, origin: [0.0, 0.0],
        };
        let bounds = |p: &SurfacingParams| xsender_gcode::analyze(&surfacing(p).unwrap(), &Default::default()).info.cut_bounds.unwrap();
        let b = bounds(&p);
        assert!((b.min[0] + 40.0).abs() < 1e-9 && (b.max[0] - 40.0).abs() < 1e-9 && (b.min[1] + 15.0).abs() < 1e-9, "{b:?}");
        // Coolant and spindle wait.
        let g = surfacing(&p).unwrap();
        assert!(g.contains("M8\nM7\nG4 P2"), "{g}");
        // Passes along Y: the first cut moves in Y only.
        let y = SurfacingParams { direction: SurfaceAxis::Y, start: SurfaceStart::LowerLeft, ..p.clone() };
        let g = surfacing(&y).unwrap();
        assert!(g.contains("G1 X10 Y40 F2000"), "{g}");
        assert_eq!(bounds(&y).max[0], 90.0);
        // Start at another point (for example the current position).
        let o = SurfacingParams { origin: [30.0, -20.0], start: SurfaceStart::LowerLeft, ..p.clone() };
        let b = bounds(&o);
        assert!((b.min[0] - 40.0).abs() < 1e-9 && (b.min[1] + 10.0).abs() < 1e-9, "{b:?}");
        // Spiral turns the other way with Y.
        let s1 = surfacing(&SurfacingParams { pattern: SurfacePattern::Spiral, start: SurfaceStart::LowerLeft, ..p.clone() }).unwrap();
        let s2 = surfacing(&SurfacingParams { pattern: SurfacePattern::Spiral, start: SurfaceStart::LowerLeft, direction: SurfaceAxis::Y, ..p.clone() }).unwrap();
        assert!(s1.contains("G1 X90 Y10 F2000") && s2.contains("G1 X10 Y40 F2000"));
        // A bit wider than the area is refused.
        assert!(surfacing(&SurfacingParams { bit_diameter: 60.0, ..p }).is_err());
    }

    #[test]
    fn outline_square_and_hull() {
        let a = xsender_gcode::analyze("G0 X0 Y0\nG1 X10 Y0 F100\nG1 X5 Y8\nG1 X0 Y0\n", &Default::default());
        let sq = outline(&a.segments, OutlineStyle::Square, 5.0, 0.0);
        assert!(sq.contains(&"G0 X10 Y8".to_string()), "{sq:?}");
        let hull = outline(&a.segments, OutlineStyle::Detailed, 5.0, 500.0);
        assert!(hull.iter().any(|l| l == "G1 F500 X5 Y8"), "{hull:?}");
    }

    #[test]
    fn plate_kinds_change_the_routine() {
        use crate::config::PlateKind;
        let base = ProbeConfig { travel_feed: 800.0, ..ProbeConfig::default() };
        // 3D probe: tip radius, no wall, Z offset.
        let p3 = ProbeConfig { plate: PlateKind::Probe3d, tip_diameter: 2.0, z_offset: 0.5, ..base.clone() };
        let s = probe_steps(ProbeKind::Xyz, Corner::FrontLeft, &p3);
        assert!(s.iter().any(|x| matches!(x, ProbeStep::SetFromTouch { axis: 2, value } if *value == -0.5)));
        assert!(s.iter().any(|x| matches!(x, ProbeStep::SetFromTouch { axis: 0, value } if *value == -1.0)));
        // Travel moves use the travel feed; final lift reaches final_retract.
        let lines = probe_plan_lines(&probe_steps(ProbeKind::Xyz, Corner::BackRight, &base));
        assert!(lines.iter().any(|l| l == "G1 X15 F800"), "{lines:?}");
        assert!(lines.iter().any(|l| l == "G0 Z3"), "final lift 5 - retract 2: {lines:?}");
        let path = probe_plan_path(&probe_steps(ProbeKind::Xyz, Corner::FrontLeft, &base));
        assert!(path.len() > 10);
    }

    #[test]
    fn probe_z_steps() {
        let s = probe_steps(ProbeKind::Z, Corner::FrontLeft, &ProbeConfig::default());
        assert!(s.iter().any(|x| matches!(x, ProbeStep::SetFromTouch { axis: 2, value } if *value == 15.0)));
    }
}
