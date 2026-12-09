//! Painter-drawn icons: a 16 px grid, 1.5 px strokes with round ends, drawn
//! in the colour of the surrounding text so they follow the theme. No icon
//! font, no image assets.

use egui::{vec2, Color32, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui};

/// Grid the icons are drawn on.
pub const GRID: f32 = 16.0;
/// Stroke width on the 16 px grid.
pub const STROKE: f32 = 1.5;

/// One of eight jog directions, clockwise from up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dir {
    N,
    NE,
    E,
    SE,
    S,
    SW,
    W,
    NW,
}

impl Dir {
    pub const ALL: [Dir; 8] = [Dir::N, Dir::NE, Dir::E, Dir::SE, Dir::S, Dir::SW, Dir::W, Dir::NW];

    /// Unit vector on screen (y grows down).
    fn vec(self) -> egui::Vec2 {
        let d = std::f32::consts::FRAC_1_SQRT_2;
        match self {
            Dir::N => vec2(0.0, -1.0),
            Dir::NE => vec2(d, -d),
            Dir::E => vec2(1.0, 0.0),
            Dir::SE => vec2(d, d),
            Dir::S => vec2(0.0, 1.0),
            Dir::SW => vec2(-d, d),
            Dir::W => vec2(-1.0, 0.0),
            Dir::NW => vec2(-d, -d),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    CaretDown,
    CaretRight,
    Close,
    More,
    Sidebar,
    ZoomIn,
    ZoomOut,
    Fit,
    Home,
    /// Set zero.
    Crosshair,
    /// Go to.
    Target,
    Stop,
    Pause,
    Play,
    Bell,
    Shield,
    Pencil,
    Undo,
    Warning,
    Check,
    Info,
    Plug,
    Bookmark,
    Arrow(Dir),
    SpindleCw,
    SpindleCcw,
    Rotary,
}

impl Icon {
    /// Every icon, for tests and a gallery.
    pub fn all() -> Vec<Icon> {
        let mut v = vec![
            Icon::CaretDown,
            Icon::CaretRight,
            Icon::Close,
            Icon::More,
            Icon::Sidebar,
            Icon::ZoomIn,
            Icon::ZoomOut,
            Icon::Fit,
            Icon::Home,
            Icon::Crosshair,
            Icon::Target,
            Icon::Stop,
            Icon::Pause,
            Icon::Play,
            Icon::Bell,
            Icon::Shield,
            Icon::Pencil,
            Icon::Undo,
            Icon::Warning,
            Icon::Check,
            Icon::Info,
            Icon::Plug,
            Icon::Bookmark,
            Icon::SpindleCw,
            Icon::SpindleCcw,
            Icon::Rotary,
        ];
        v.extend(Dir::ALL.map(Icon::Arrow));
        v
    }
}

/// Draws on the 16 px grid inside a rect of any size.
struct Pen<'a> {
    p: &'a Painter,
    origin: Pos2,
    scale: f32,
    stroke: Stroke,
}

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x, y) * self.scale
    }
    fn dot(&self, x: f32, y: f32, r: f32) {
        self.p.circle_filled(self.at(x, y), r * self.scale, self.stroke.color);
    }
    /// An open polyline with round ends.
    fn line(&self, pts: &[(f32, f32)]) {
        let pts: Vec<Pos2> = pts.iter().map(|&(x, y)| self.at(x, y)).collect();
        for end in [pts.first(), pts.last()].into_iter().flatten() {
            self.p.circle_filled(*end, self.stroke.width / 2.0, self.stroke.color);
        }
        self.p.add(Shape::line(pts, self.stroke));
    }
    fn closed(&self, pts: &[(f32, f32)]) {
        let pts: Vec<Pos2> = pts.iter().map(|&(x, y)| self.at(x, y)).collect();
        self.p.add(Shape::closed_line(pts, self.stroke));
    }
    fn circle(&self, x: f32, y: f32, r: f32) {
        self.p.circle_stroke(self.at(x, y), r * self.scale, self.stroke);
    }
    fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32, radius: f32) {
        let r = Rect::from_min_max(self.at(x0, y0), self.at(x1, y1));
        self.p.rect_stroke(r, radius * self.scale, self.stroke, egui::StrokeKind::Middle);
    }
    /// An arc around (cx, cy) from `a0` to `a1` radians (0 = right, clockwise
    /// on screen), with an arrow head at the end when `head` is set.
    fn arc(&self, cx: f32, cy: f32, r: f32, a0: f32, a1: f32, head: bool) {
        const STEPS: usize = 18;
        let pt = |a: f32| (cx + r * a.cos(), cy + r * a.sin());
        let pts: Vec<(f32, f32)> = (0..=STEPS).map(|i| pt(a0 + (a1 - a0) * i as f32 / STEPS as f32)).collect();
        self.line(&pts);
        if head {
            let (ex, ey) = pt(a1);
            // Tangent in the direction of travel.
            let s = (a1 - a0).signum();
            let (tx, ty) = (-a1.sin() * s, a1.cos() * s);
            let (nx, ny) = (-ty, tx);
            let h = 2.5;
            self.line(&[(ex - tx * h + nx * h, ey - ty * h + ny * h), (ex, ey), (ex - tx * h - nx * h, ey - ty * h - ny * h)]);
        }
    }
}

/// Paints `icon` centred in `rect` (scaled from the 16 px grid) in `color`.
pub fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let side = rect.width().min(rect.height());
    let scale = side / GRID;
    let origin = rect.center() - vec2(side, side) / 2.0;
    let pen = Pen { p: painter, origin, scale, stroke: Stroke::new(STROKE * scale.max(1.0), color) };
    use std::f32::consts::{FRAC_PI_2, PI};
    match icon {
        Icon::CaretDown => pen.line(&[(4.0, 6.0), (8.0, 10.0), (12.0, 6.0)]),
        Icon::CaretRight => pen.line(&[(6.0, 4.0), (10.0, 8.0), (6.0, 12.0)]),
        Icon::Close => {
            pen.line(&[(4.0, 4.0), (12.0, 12.0)]);
            pen.line(&[(12.0, 4.0), (4.0, 12.0)]);
        }
        Icon::More => {
            for x in [4.0, 8.0, 12.0] {
                pen.dot(x, 8.0, 1.25);
            }
        }
        Icon::Sidebar => {
            pen.rect(2.5, 3.0, 13.5, 13.0, 1.5);
            pen.line(&[(10.0, 3.0), (10.0, 13.0)]);
        }
        Icon::ZoomIn | Icon::ZoomOut => {
            pen.circle(7.0, 7.0, 4.5);
            pen.line(&[(10.5, 10.5), (13.5, 13.5)]);
            pen.line(&[(5.0, 7.0), (9.0, 7.0)]);
            if icon == Icon::ZoomIn {
                pen.line(&[(7.0, 5.0), (7.0, 9.0)]);
            }
        }
        Icon::Fit => {
            for (cx, cy, dx, dy) in [(2.5, 2.5, 1.0, 1.0), (13.5, 2.5, -1.0, 1.0), (2.5, 13.5, 1.0, -1.0), (13.5, 13.5, -1.0, -1.0)] {
                pen.line(&[(cx, cy + 3.5 * dy), (cx, cy), (cx + 3.5 * dx, cy)]);
            }
        }
        Icon::Home => {
            pen.line(&[(2.5, 8.0), (8.0, 3.0), (13.5, 8.0)]);
            pen.line(&[(4.5, 7.0), (4.5, 13.0), (11.5, 13.0), (11.5, 7.0)]);
        }
        Icon::Crosshair => {
            pen.circle(8.0, 8.0, 4.0);
            pen.line(&[(8.0, 1.5), (8.0, 5.0)]);
            pen.line(&[(8.0, 11.0), (8.0, 14.5)]);
            pen.line(&[(1.5, 8.0), (5.0, 8.0)]);
            pen.line(&[(11.0, 8.0), (14.5, 8.0)]);
        }
        Icon::Target => {
            pen.circle(8.0, 8.0, 5.5);
            pen.circle(8.0, 8.0, 2.5);
            pen.dot(8.0, 8.0, 0.9);
        }
        Icon::Stop => pen.rect(4.0, 4.0, 12.0, 12.0, 1.0),
        Icon::Pause => {
            pen.line(&[(5.5, 3.5), (5.5, 12.5)]);
            pen.line(&[(10.5, 3.5), (10.5, 12.5)]);
        }
        Icon::Play => pen.closed(&[(5.0, 3.5), (12.5, 8.0), (5.0, 12.5)]),
        Icon::Bell => {
            pen.line(&[(3.0, 11.5), (4.5, 10.0), (4.5, 7.0)]);
            pen.arc(8.0, 7.0, 3.5, PI, 2.0 * PI, false);
            pen.line(&[(11.5, 7.0), (11.5, 10.0), (13.0, 11.5), (3.0, 11.5)]);
            pen.line(&[(6.5, 13.5), (9.5, 13.5)]);
        }
        Icon::Shield => pen.closed(&[(8.0, 2.0), (13.0, 4.0), (12.5, 9.0), (8.0, 14.0), (3.5, 9.0), (3.0, 4.0)]),
        Icon::Pencil => {
            pen.closed(&[(10.5, 2.5), (13.5, 5.5), (5.5, 13.5), (2.5, 13.5), (2.5, 10.5)]);
            pen.line(&[(9.0, 4.0), (12.0, 7.0)]);
        }
        Icon::Undo => {
            pen.arc(8.5, 9.0, 4.5, -FRAC_PI_2, PI * 0.75, false);
            pen.line(&[(6.0, 2.0), (8.5, 4.5), (6.0, 7.0)]);
        }
        Icon::Warning => {
            pen.closed(&[(8.0, 2.0), (14.5, 13.5), (1.5, 13.5)]);
            pen.line(&[(8.0, 6.0), (8.0, 9.5)]);
            pen.dot(8.0, 11.5, 0.9);
        }
        Icon::Check => pen.line(&[(3.0, 8.5), (6.5, 12.0), (13.0, 4.5)]),
        Icon::Info => {
            pen.circle(8.0, 8.0, 6.0);
            pen.line(&[(8.0, 7.5), (8.0, 11.5)]);
            pen.dot(8.0, 5.0, 0.9);
        }
        Icon::Plug => {
            pen.line(&[(6.0, 2.5), (6.0, 5.5)]);
            pen.line(&[(10.0, 2.5), (10.0, 5.5)]);
            pen.line(&[(4.0, 5.5), (12.0, 5.5), (12.0, 8.0)]);
            pen.arc(8.0, 8.0, 4.0, 0.0, PI, false);
            pen.line(&[(4.0, 8.0), (4.0, 5.5)]);
            pen.line(&[(8.0, 12.0), (8.0, 14.5)]);
        }
        Icon::Bookmark => pen.closed(&[(4.0, 2.5), (12.0, 2.5), (12.0, 13.5), (8.0, 10.5), (4.0, 13.5)]),
        Icon::Arrow(d) => {
            let v = d.vec();
            let c = (8.0, 8.0);
            let tip = (c.0 + v.x * 5.5, c.1 + v.y * 5.5);
            let tail = (c.0 - v.x * 5.5, c.1 - v.y * 5.5);
            let (nx, ny) = (-v.y, v.x);
            let back = (tip.0 - v.x * 4.0, tip.1 - v.y * 4.0);
            pen.line(&[tail, tip]);
            pen.line(&[(back.0 + nx * 4.0, back.1 + ny * 4.0), tip, (back.0 - nx * 4.0, back.1 - ny * 4.0)]);
        }
        Icon::SpindleCw => {
            pen.arc(8.0, 8.0, 5.0, -FRAC_PI_2 + 0.4, PI * 1.25, true);
            pen.dot(8.0, 8.0, 1.2);
        }
        Icon::SpindleCcw => {
            pen.arc(8.0, 8.0, 5.0, -FRAC_PI_2 - 0.4, -PI * 1.25, true);
            pen.dot(8.0, 8.0, 1.2);
        }
        Icon::Rotary => {
            pen.rect(2.0, 5.0, 14.0, 11.0, 2.5);
            pen.line(&[(6.0, 5.0), (6.0, 11.0)]);
            pen.line(&[(10.0, 5.0), (10.0, 11.0)]);
            pen.arc(8.0, 8.0, 6.5, PI * 1.15, PI * 1.85, true);
        }
    }
}

/// An icon on its own (decorative; name the control it sits in instead).
pub fn icon(ui: &mut Ui, icon: Icon) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(GRID, GRID), Sense::hover());
    let color = ui.visuals().text_color();
    paint(ui.painter(), rect, icon, color);
    r
}
