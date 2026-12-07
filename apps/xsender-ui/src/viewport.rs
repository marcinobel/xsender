//! Toolpath view: an orthographic 3D view drawn with egui shapes.

use crate::theme::T;
use egui::{pos2, vec2, Color32, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use xsender_gcode::{SegKind, Segment};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    Iso,
    Top,
    Front,
    Right,
}

impl View {
    fn angles(self) -> (f32, f32) {
        match self {
            View::Iso => (-35f32.to_radians(), 58f32.to_radians()),
            View::Top => (0.0, 0.0),
            View::Front => (0.0, 90f32.to_radians()),
            View::Right => (-90f32.to_radians(), 90f32.to_radians()),
        }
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
    /// Toolpath segments drawn in the last frame.
    pub drawn: usize,
}

impl Default for Viewport {
    fn default() -> Self {
        let (yaw, pitch) = View::Iso.angles();
        Viewport { yaw, pitch, zoom: 3.0, pan: Vec2::ZERO, follow_fit: true, fitted_for: u64::MAX, current: View::Iso, lightweight: false, drawn: 0 }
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
}

impl Viewport {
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
        background(&painter, rect);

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

        self.grid(&painter, rect, scene);

        // Toolpath: join runs of connected segments that share a colour.
        let mut shapes: Vec<Shape> = Vec::new();
        self.drawn = 0;
        if self.lightweight && !scene.segments.is_empty() {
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
                painter.line_segment([self.to_screen(rect, self.project(c[a])), self.to_screen(rect, self.project(c[b]))], Stroke::new(1.4, T.cut));
            }
        }
        let segs: &[Segment] = if self.lightweight { &[] } else { scene.segments };
        self.drawn = segs.len();
        let mut run: Vec<Pos2> = Vec::new();
        let mut run_stroke = Stroke::NONE;
        let mut last_to: Option<[f64; 3]> = None;
        for s in segs {
            let done = (s.line as usize) < scene.done_line;
            let stroke = match (s.kind, done) {
                (_, true) => Stroke::new(1.2, T.done),
                (SegKind::Rapid, false) => Stroke::new(1.0, T.rapid),
                (_, false) => Stroke::new(1.4, T.cut),
            };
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

        // Work origin triad.
        let o = self.to_screen(rect, self.project([0.0, 0.0, 0.0]));
        let len = (40.0 / self.zoom as f64).max(1.0);
        for (i, e) in [[len, 0.0, 0.0], [0.0, len, 0.0], [0.0, 0.0, len]].iter().enumerate() {
            let p = self.to_screen(rect, self.project(*e));
            painter.line_segment([o, p], Stroke::new(2.0, T.axis[i]));
            painter.text(p + (p - o).normalized() * 8.0, egui::Align2::CENTER_CENTER, ["X", "Y", "Z"][i], egui::FontId::proportional(11.0), T.axis[i]);
        }
        painter.circle_filled(o, 3.0, T.text);

        // Tool.
        if let Some(t) = scene.tool {
            let p = self.to_screen(rect, self.project(t));
            let up = self.to_screen(rect, self.project([t[0], t[1], t[2] + 30.0 / self.zoom as f64]));
            painter.line_segment([p, up], Stroke::new(3.0, T.warn.gamma_multiply(0.8)));
            painter.circle_filled(p, 5.0, T.warn);
            painter.circle_stroke(p, 9.0, Stroke::new(1.5, T.warn.gamma_multiply(0.6)));
        }
    }

    fn grid(&self, painter: &egui::Painter, rect: Rect, scene: &Scene) {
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
            let c = if x.abs() < 1e-9 { T.axis[1].gamma_multiply(0.45) } else if major { T.grid_major } else { T.grid };
            painter.line_segment([self.to_screen(rect, self.project([x, y0, 0.0])), self.to_screen(rect, self.project([x, y1, 0.0]))], Stroke::new(1.0, c));
            x += step;
        }
        let mut y = y0;
        while y <= y1 + 1e-9 {
            let major = (y / 50.0).round() * 50.0 == y;
            let c = if y.abs() < 1e-9 { T.axis[0].gamma_multiply(0.45) } else if major { T.grid_major } else { T.grid };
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

fn background(painter: &egui::Painter, rect: Rect) {
    let mut mesh = egui::Mesh::default();
    let i = mesh.vertices.len() as u32;
    let v = |p: Pos2, c: Color32| egui::epaint::Vertex { pos: p, uv: egui::epaint::WHITE_UV, color: c };
    mesh.vertices.push(v(rect.left_top(), T.view_top));
    mesh.vertices.push(v(rect.right_top(), T.view_top));
    mesh.vertices.push(v(rect.right_bottom(), T.view_bottom));
    mesh.vertices.push(v(rect.left_bottom(), T.view_bottom));
    mesh.indices.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
    painter.add(Shape::mesh(mesh));
}
