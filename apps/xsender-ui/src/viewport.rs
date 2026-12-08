//! Toolpath view: an orthographic 3D view drawn with egui shapes.

use crate::theme::T;
use egui::{pos2, vec2, Color32, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use xsender_gcode::{SegKind, Segment};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    Iso,
    Top,
    Front,
    Left,
    Right,
}

impl View {
    pub const ALL: [View; 5] = [View::Iso, View::Top, View::Front, View::Left, View::Right];

    fn angles(self) -> (f32, f32) {
        match self {
            View::Iso => (-35f32.to_radians(), 58f32.to_radians()),
            View::Top => (0.0, 0.0),
            View::Front => (0.0, 90f32.to_radians()),
            View::Left => (90f32.to_radians(), 90f32.to_radians()),
            View::Right => (-90f32.to_radians(), 90f32.to_radians()),
        }
    }

    /// The next view, for the "cycle views" shortcut.
    pub fn next(self) -> View {
        let i = View::ALL.iter().position(|v| *v == self).unwrap_or(0);
        View::ALL[(i + 1) % View::ALL.len()]
    }
}

/// How much the view draws.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum VisMode {
    /// Every move.
    Full,
    /// Only the program's box (fast on big files and slow computers).
    Light,
    /// Nothing: the view is off.
    Off,
}

/// Colours for tools 1, 2, 3, … (tool 0 uses the normal cut colour).
const TOOL_COLOURS: [Color32; 6] = [
    Color32::from_rgb(0x4F, 0xA3, 0xFF),
    Color32::from_rgb(0xF2, 0x9D, 0x38),
    Color32::from_rgb(0x6C, 0xCB, 0x5F),
    Color32::from_rgb(0xD0, 0x6C, 0xF0),
    Color32::from_rgb(0xF0, 0x5D, 0x6C),
    Color32::from_rgb(0x3F, 0xD0, 0xC9),
];

/// Colours that change with the view's own light or dark choice.
struct Pal {
    top: Color32,
    bottom: Color32,
    grid: Color32,
    grid_major: Color32,
    cut: Color32,
    rapid: Color32,
    done: Color32,
    text: Color32,
}

fn pal(light: bool) -> Pal {
    if light {
        Pal {
            top: Color32::from_rgb(0xF4, 0xF6, 0xF9),
            bottom: Color32::from_rgb(0xDD, 0xE2, 0xE9),
            grid: Color32::from_rgb(0xCF, 0xD5, 0xDD),
            grid_major: Color32::from_rgb(0xB4, 0xBC, 0xC7),
            cut: Color32::from_rgb(0x1F, 0x5F, 0xC9),
            rapid: Color32::from_rgb(0x9A, 0xA3, 0xB0),
            done: Color32::from_rgb(0x2E, 0x9E, 0x5A),
            text: Color32::from_rgb(0x22, 0x28, 0x31),
        }
    } else {
        Pal { top: T.view_top, bottom: T.view_bottom, grid: T.grid, grid_major: T.grid_major, cut: T.cut, rapid: T.rapid, done: T.done, text: T.text }
    }
}

pub struct Viewport {
    yaw: f32,
    pitch: f32,
    zoom: f32,
    pan: Vec2,
    pub follow_fit: bool,
    fitted_for: u64,
    /// Last preset view chosen.
    pub current: View,
    /// Draw only the program's bounding box (fast on big files and slow machines).
    pub lightweight: bool,
    /// What "lightweight" means: `Light` (box only) or `Off`.
    pub light_level: VisMode,
    /// The view's own light colours.
    pub light_theme: bool,
    /// Leave out lines already cut.
    pub hide_done: bool,
    /// Colour each tool differently.
    pub tool_colours: bool,
    /// Toolpath segments drawn in the last frame.
    pub drawn: usize,
    /// Of those, segments drawn as done.
    pub drawn_done: usize,
    /// Different line colours drawn in the last frame.
    pub colours: usize,
    /// How the tool was drawn: "end_mill", "laser_dot" or "none".
    pub tool_style: &'static str,
}

impl Default for Viewport {
    fn default() -> Self {
        let (yaw, pitch) = View::Iso.angles();
        Viewport {
            yaw,
            pitch,
            zoom: 3.0,
            pan: Vec2::ZERO,
            follow_fit: true,
            fitted_for: u64::MAX,
            current: View::Iso,
            lightweight: false,
            light_level: VisMode::Light,
            light_theme: false,
            hide_done: false,
            tool_colours: true,
            drawn: 0,
            drawn_done: 0,
            colours: 0,
            tool_style: "none",
        }
    }
}

/// What the view shows this frame.
pub struct Scene<'a> {
    pub segments: &'a [Segment],
    pub revision: u64,
    /// Lines up to this one are drawn as done.
    pub done_line: usize,
    /// Tool position in work coordinates.
    pub tool: Option<[f64; 3]>,
    /// Machine travel in work coordinates (min, max), when known.
    pub travel: Option<([f64; 3], [f64; 3])>,
    /// Laser mode: the tool is a dot.
    pub laser: bool,
    /// Program name for the corner label.
    pub name: Option<&'a str>,
    /// The program is still being read.
    pub loading: bool,
}

impl Viewport {
    pub fn mode(&self) -> VisMode {
        if self.lightweight { self.light_level } else { VisMode::Full }
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// (yaw, pitch, pan) for tests.
    pub fn camera(&self) -> (f32, f32, Vec2) {
        (self.yaw, self.pitch, self.pan)
    }

    /// Zoom in (f > 1) or out (f < 1) around the middle.
    pub fn zoom_by(&mut self, f: f32) {
        self.zoom = (self.zoom * f).clamp(0.02, 500.0);
        self.pan *= f;
        self.follow_fit = false;
    }

    pub fn cycle(&mut self) {
        self.set_view(self.current.next());
    }

    /// Screen direction (x right, y up) of a 3D point in the current view.
    pub fn projected(&self, p: [f64; 3]) -> Vec2 {
        self.project(p)
    }

    pub fn set_view(&mut self, v: View) {
        let (y, p) = v.angles();
        self.current = v;
        self.yaw = y;
        self.pitch = p;
        self.follow_fit = true;
        self.fitted_for = u64::MAX;
    }

    fn project(&self, p: [f64; 3]) -> Vec2 {
        let (x, y, z) = (p[0] as f32, p[1] as f32, p[2] as f32);
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let x1 = x * cy - y * sy;
        let y1 = x * sy + y * cy;
        vec2(x1, y1 * cp + z * sp)
    }

    fn to_screen(&self, rect: Rect, v: Vec2) -> Pos2 {
        let c = rect.center() + self.pan;
        pos2(c.x + v.x * self.zoom, c.y - v.y * self.zoom)
    }

    fn fit(&mut self, rect: Rect, pts: impl Iterator<Item = [f64; 3]>) {
        let mut lo = vec2(f32::MAX, f32::MAX);
        let mut hi = vec2(f32::MIN, f32::MIN);
        let mut any = false;
        for p in pts {
            let v = self.project(p);
            lo = lo.min(v);
            hi = hi.max(v);
            any = true;
        }
        if !any {
            return;
        }
        let size = (hi - lo).max(vec2(10.0, 10.0));
        // Keep clear of the floating cards on both sides.
        let usable = vec2((rect.width() - 720.0).max(rect.width() * 0.35), rect.height() * 0.5);
        self.zoom = (usable.x / size.x).min(usable.y / size.y).clamp(0.05, 200.0);
        let mid = (lo + hi) * 0.5;
        self.pan = vec2(-mid.x * self.zoom, mid.y * self.zoom) + vec2(-20.0, -rect.height() * 0.11);
    }

    pub fn show(&mut self, ui: &mut egui::Ui, rect: Rect, scene: &Scene) {
        let resp = ui.interact(rect, ui.scope_id().with("viewport"), Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        let pal = pal(self.light_theme);
        background(&painter, rect, &pal);
        let mode = self.mode();
        if mode == VisMode::Off {
            self.drawn = 0;
            self.drawn_done = 0;
            self.colours = 0;
            self.tool_style = "none";
            note(ui, rect.center() - vec2(0.0, rect.height() * 0.1), "View is off (lightweight mode)", pal.text.gamma_multiply(0.6), 14.0);
            return;
        }

        if resp.dragged_by(egui::PointerButton::Primary) && !ui.input(|i| i.modifiers.shift) {
            let d = resp.drag_delta();
            self.yaw += d.x * 0.008;
            self.pitch = (self.pitch - d.y * 0.008).clamp(0.0, std::f32::consts::FRAC_PI_2);
            self.follow_fit = false;
        }
        if resp.dragged_by(egui::PointerButton::Secondary)
            || resp.dragged_by(egui::PointerButton::Middle)
            || (resp.dragged_by(egui::PointerButton::Primary) && ui.input(|i| i.modifiers.shift))
        {
            self.pan += resp.drag_delta();
            self.follow_fit = false;
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                let f = (scroll * 0.004).exp();
                if let Some(m) = ui.input(|i| i.pointer.hover_pos()) {
                    let c = rect.center() + self.pan;
                    self.pan += (m - c) * (1.0 - f);
                }
                self.zoom = (self.zoom * f).clamp(0.02, 500.0);
                self.follow_fit = false;
            }
        }
        if resp.double_clicked() {
            self.follow_fit = true;
            self.fitted_for = u64::MAX;
        }

        let pts = || scene.segments.iter().flat_map(|s| [s.from, s.to]);
        if self.follow_fit && self.fitted_for != scene.revision {
            if scene.segments.is_empty() {
                let r = 100.0;
                self.fit(rect, [[0.0, 0.0, 0.0], [r, r, 0.0], [0.0, r, 0.0], [r, 0.0, 0.0]].into_iter());
            } else {
                self.fit(rect, pts());
            }
            self.fitted_for = scene.revision;
        }

        self.grid(&painter, rect, scene, &pal);

        // Toolpath: join runs of connected segments that share a colour.
        let mut shapes: Vec<Shape> = Vec::new();
        self.drawn = 0;
        if mode == VisMode::Light && !scene.segments.is_empty() {
            let mut lo = [f64::MAX; 3];
            let mut hi = [f64::MIN; 3];
            for p in pts() {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            let c = [[lo[0], lo[1], lo[2]], [hi[0], lo[1], lo[2]], [hi[0], hi[1], lo[2]], [lo[0], hi[1], lo[2]], [lo[0], lo[1], hi[2]], [hi[0], lo[1], hi[2]], [hi[0], hi[1], hi[2]], [lo[0], hi[1], hi[2]]];
            for (a, b) in [(0, 1), (1, 2), (2, 3), (3, 0), (4, 5), (5, 6), (6, 7), (7, 4), (0, 4), (1, 5), (2, 6), (3, 7)] {
                painter.line_segment([self.to_screen(rect, self.project(c[a])), self.to_screen(rect, self.project(c[b]))], Stroke::new(1.4, pal.cut));
            }
        }
        let segs: &[Segment] = if mode == VisMode::Light { &[] } else { scene.segments };
        self.drawn = 0;
        self.drawn_done = 0;
        let mut used: Vec<Color32> = vec![];
        let mut run: Vec<Pos2> = Vec::new();
        let mut run_stroke = Stroke::NONE;
        let mut last_to: Option<[f64; 3]> = None;
        for s in segs {
            let done = (s.line as usize) < scene.done_line;
            if done && self.hide_done {
                continue;
            }
            self.drawn += 1;
            if done {
                self.drawn_done += 1;
            }
            let cut = if self.tool_colours && s.tool > 0 { TOOL_COLOURS[(s.tool as usize - 1) % TOOL_COLOURS.len()] } else { pal.cut };
            let stroke = match (s.kind, done) {
                (_, true) => Stroke::new(1.2, pal.done),
                (SegKind::Rapid, false) => Stroke::new(1.0, pal.rapid),
                (_, false) => Stroke::new(1.4, cut),
            };
            if !used.contains(&stroke.color) {
                used.push(stroke.color);
            }
            let a = self.to_screen(rect, self.project(s.from));
            let b = self.to_screen(rect, self.project(s.to));
            if stroke != run_stroke || last_to != Some(s.from) {
                if run.len() > 1 {
                    shapes.push(Shape::line(std::mem::take(&mut run), run_stroke));
                }
                run.clear();
                run.push(a);
                run_stroke = stroke;
            }
            run.push(b);
            last_to = Some(s.to);
        }
        if run.len() > 1 {
            shapes.push(Shape::line(run, run_stroke));
        }
        painter.extend(shapes);
        self.colours = used.len();

        // Work origin triad.
        let o = self.to_screen(rect, self.project([0.0, 0.0, 0.0]));
        let len = (40.0 / self.zoom as f64).max(1.0);
        for (i, e) in [[len, 0.0, 0.0], [0.0, len, 0.0], [0.0, 0.0, len]].iter().enumerate() {
            let p = self.to_screen(rect, self.project(*e));
            painter.line_segment([o, p], Stroke::new(2.0, T.axis[i]));
            painter.text(p + (p - o).normalized() * 8.0, egui::Align2::CENTER_CENTER, ["X", "Y", "Z"][i], egui::FontId::proportional(11.0), T.axis[i]);
        }
        painter.circle_filled(o, 3.0, pal.text);

        // Tool: an end mill, or a red dot in laser mode.
        self.tool_style = "none";
        if let Some(t) = scene.tool {
            let p = self.to_screen(rect, self.project(t));
            if scene.laser {
                let red = Color32::from_rgb(0xFF, 0x30, 0x30);
                painter.circle_filled(p, 9.0, red.gamma_multiply(0.25));
                painter.circle_filled(p, 3.5, red);
                self.tool_style = "laser_dot";
            } else {
                let up = self.to_screen(rect, self.project([t[0], t[1], t[2] + 30.0 / self.zoom as f64]));
                painter.line_segment([p, up], Stroke::new(3.0, T.warn.gamma_multiply(0.8)));
                painter.circle_filled(p, 5.0, T.warn);
                painter.circle_stroke(p, 9.0, Stroke::new(1.5, T.warn.gamma_multiply(0.6)));
                self.tool_style = "end_mill";
            }
        }

        // Corner labels: file name, and a note while the program is read.
        let corner = rect.left_bottom() + vec2(340.0, -44.0);
        if let Some(n) = scene.name {
            note(ui, corner + vec2(120.0, -8.0), n, pal.text.gamma_multiply(0.7), 12.0);
        }
        if scene.loading {
            note(ui, rect.center() - vec2(0.0, rect.height() * 0.1), "Reading the program…", pal.text.gamma_multiply(0.7), 14.0);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    fn grid(&self, painter: &egui::Painter, rect: Rect, scene: &Scene, pal: &Pal) {
        // Grid over the machine travel when known, else around the program.
        let (lo, hi) = match scene.travel {
            Some((lo, hi)) => (lo, hi),
            None => {
                let mut lo = [0.0f64; 3];
                let mut hi = [100.0f64; 3];
                for s in scene.segments {
                    for p in [s.from, s.to] {
                        for k in 0..3 {
                            lo[k] = lo[k].min(p[k]);
                            hi[k] = hi[k].max(p[k]);
                        }
                    }
                }
                (lo, hi)
            }
        };
        let step = 10.0;
        let x0 = (lo[0] / step).floor() * step;
        let x1 = (hi[0] / step).ceil() * step;
        let y0 = (lo[1] / step).floor() * step;
        let y1 = (hi[1] / step).ceil() * step;
        if ((x1 - x0) / step) > 400.0 || ((y1 - y0) / step) > 400.0 {
            return;
        }
        let mut x = x0;
        while x <= x1 + 1e-9 {
            let major = (x / 50.0).round() * 50.0 == x;
            let c = if x.abs() < 1e-9 { T.axis[1].gamma_multiply(0.45) } else if major { pal.grid_major } else { pal.grid };
            painter.line_segment([self.to_screen(rect, self.project([x, y0, 0.0])), self.to_screen(rect, self.project([x, y1, 0.0]))], Stroke::new(1.0, c));
            x += step;
        }
        let mut y = y0;
        while y <= y1 + 1e-9 {
            let major = (y / 50.0).round() * 50.0 == y;
            let c = if y.abs() < 1e-9 { T.axis[0].gamma_multiply(0.45) } else if major { pal.grid_major } else { pal.grid };
            painter.line_segment([self.to_screen(rect, self.project([x0, y, 0.0])), self.to_screen(rect, self.project([x1, y, 0.0]))], Stroke::new(1.0, c));
            y += step;
        }
        // Travel box outline.
        if let Some((lo, hi)) = scene.travel {
            let c = [
                [lo[0], lo[1], lo[2]], [hi[0], lo[1], lo[2]], [hi[0], hi[1], lo[2]], [lo[0], hi[1], lo[2]],
                [lo[0], lo[1], hi[2]], [hi[0], lo[1], hi[2]], [hi[0], hi[1], hi[2]], [lo[0], hi[1], hi[2]],
            ];
            let edges = [(0, 1), (1, 2), (2, 3), (3, 0), (4, 5), (5, 6), (6, 7), (7, 4), (0, 4), (1, 5), (2, 6), (3, 7)];
            for (a, b) in edges {
                painter.line_segment([self.to_screen(rect, self.project(c[a])), self.to_screen(rect, self.project(c[b]))], Stroke::new(1.0, T.accent.gamma_multiply(0.35)));
            }
        }
    }
}

/// A text label centred on `at` (a real widget, so screen readers see it).
fn note(ui: &mut egui::Ui, at: Pos2, text: &str, color: Color32, size: f32) {
    let r = Rect::from_center_size(at, vec2(260.0, 20.0));
    ui.put(r, egui::Label::new(egui::RichText::new(text).size(size).color(color)).selectable(false));
}

fn background(painter: &egui::Painter, rect: Rect, pal: &Pal) {
    let mut mesh = egui::Mesh::default();
    let i = mesh.vertices.len() as u32;
    let v = |p: Pos2, c: Color32| egui::epaint::Vertex { pos: p, uv: egui::epaint::WHITE_UV, color: c };
    mesh.vertices.push(v(rect.left_top(), pal.top));
    mesh.vertices.push(v(rect.right_top(), pal.top));
    mesh.vertices.push(v(rect.right_bottom(), pal.bottom));
    mesh.vertices.push(v(rect.left_bottom(), pal.bottom));
    mesh.indices.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
    painter.add(Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_views_look_along_the_right_axes() {
        let mut v = Viewport::default();
        let close = |a: Vec2, b: Vec2| (a - b).length() < 1e-4;
        v.set_view(View::Top);
        assert!(close(v.projected([1.0, 0.0, 0.0]), vec2(1.0, 0.0)) && close(v.projected([0.0, 1.0, 0.0]), vec2(0.0, 1.0)));
        v.set_view(View::Front);
        assert!(close(v.projected([1.0, 0.0, 0.0]), vec2(1.0, 0.0)) && close(v.projected([0.0, 0.0, 1.0]), vec2(0.0, 1.0)));
        // From the right, +Y points right; from the left, +Y points left.
        v.set_view(View::Right);
        assert!(close(v.projected([0.0, 1.0, 0.0]), vec2(1.0, 0.0)), "{:?}", v.projected([0.0, 1.0, 0.0]));
        v.set_view(View::Left);
        assert!(close(v.projected([0.0, 1.0, 0.0]), vec2(-1.0, 0.0)), "{:?}", v.projected([0.0, 1.0, 0.0]));
        // Cycling visits every view and comes back.
        let mut seen = vec![v.current];
        for _ in 0..5 {
            v.cycle();
            seen.push(v.current);
        }
        assert_eq!(seen, vec![View::Left, View::Right, View::Iso, View::Top, View::Front, View::Left]);
        let z = v.zoom();
        v.zoom_by(2.0);
        assert!((v.zoom() - 2.0 * z).abs() < 1e-5);
    }
}

/// Rotary files: wraps each move around the X axis by its A angle (degrees),
/// relative to the live A position `current_a`, so the drawing turns with the
/// stock. `z_shift` lifts files zeroed on the stock surface onto the axis
/// (half the cylinder diameter). Moves are split every 5°.
pub fn rotary_segments(segs: &[Segment], current_a: f64, z_shift: f64) -> Vec<Segment> {
    let rot = |p: [f64; 3], a: f64| {
        let t = (-(a - current_a)).to_radians();
        let z = p[2] + z_shift;
        [p[0], p[1] * t.cos() - z * t.sin(), p[1] * t.sin() + z * t.cos()]
    };
    let mut out = Vec::with_capacity(segs.len());
    for s in segs {
        let da = s.a[1] - s.a[0];
        let n = ((da.abs() / 5.0).ceil() as usize).max(1);
        for k in 0..n {
            let f0 = k as f64 / n as f64;
            let f1 = (k + 1) as f64 / n as f64;
            let lerp = |f: f64| [s.from[0] + (s.to[0] - s.from[0]) * f, s.from[1] + (s.to[1] - s.from[1]) * f, s.from[2] + (s.to[2] - s.from[2]) * f];
            let mut piece = s.clone();
            piece.from = rot(lerp(f0), s.a[0] + da * f0);
            piece.to = rot(lerp(f1), s.a[0] + da * f1);
            out.push(piece);
        }
    }
    out
}

#[cfg(test)]
mod rotary_tests {
    use super::*;
    use xsender_gcode::SegKind;

    fn seg(from: [f64; 3], to: [f64; 3], a: [f64; 2]) -> Segment {
        Segment { from, to, kind: SegKind::Feed, line: 0, tool: 0, a }
    }

    #[test]
    fn rotary_moves_wrap_around_x() {
        // A point 10 above the axis, turned 90°, ends level with the axis.
        let out = rotary_segments(&[seg([0.0, 0.0, 10.0], [0.0, 0.0, 10.0], [0.0, 90.0])], 0.0, 0.0);
        assert_eq!(out.len(), 18, "split every 5°");
        let end = out.last().unwrap().to;
        assert!((end[1] - 10.0).abs() < 1e-9 && end[2].abs() < 1e-9, "{end:?}");
        // The live A turns the whole drawing back.
        let out = rotary_segments(&[seg([0.0, 0.0, 10.0], [0.0, 0.0, 10.0], [90.0, 90.0])], 90.0, 0.0);
        assert!((out[0].to[2] - 10.0).abs() < 1e-9);
        // Surface-zeroed file: Z 0 sits one radius above the axis.
        let out = rotary_segments(&[seg([5.0, 0.0, 0.0], [5.0, 0.0, 0.0], [0.0, 0.0])], 0.0, 32.0);
        assert_eq!(out[0].to, [5.0, 0.0, 32.0]);
    }
}
