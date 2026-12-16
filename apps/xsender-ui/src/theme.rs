//! xsender look: global palette values, role tokens (`Tokens`) per theme, and
//! the helpers components use (`Tone`, `ty`, `space`, `radius`, `elevation`,
//! `motion`, `layout`). Themes swap the token set only; component code never
//! names a raw colour or a literal text size.

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Shadow, Stroke, TextStyle, Vec2};
use std::sync::Arc;

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Role colours. Every pair used for text or strokes is checked for WCAG
/// contrast in `tests/ui_theme.rs`.
#[derive(Clone, Copy)]
pub struct Tokens {
    pub bar: Color32,
    pub field: Color32,
    pub panel: Color32,
    pub header: Color32,
    pub rule: Color32,
    pub hover: Color32,
    /// Pressed fill (distinct from the selected fill).
    pub pressed: Color32,
    /// Card edges; decorative only.
    pub border: Color32,
    /// Input and button edges (≥ 3:1 on panel).
    pub control_border: Color32,
    pub text: Color32,
    pub dim: Color32,
    /// Text, focus and selected strokes.
    pub accent: Color32,
    /// Selected fill, always paired with an accent stroke.
    pub accent_soft: Color32,
    pub view_top: Color32,
    pub view_bottom: Color32,
    pub grid: Color32,
    pub grid_major: Color32,
    /// State colours for text use.
    pub ok: Color32,
    pub warn: Color32,
    pub err: Color32,
    /// Action fills and the text drawn on them.
    pub accent_fill: Color32,
    pub on_accent: Color32,
    pub ok_fill: Color32,
    pub on_ok: Color32,
    pub warn_fill: Color32,
    pub on_warn: Color32,
    pub danger_fill: Color32,
    pub on_danger: Color32,
    /// X, Y, Z.
    pub axis: [Color32; 3],
    /// A (rotary): violet, apart from X, Y, Z and the accent (UI plan E8b).
    /// Read the four axis colours through `axis_color`.
    pub axis_a: Color32,
    /// 3D view: lines still to cut.
    pub view_cut: Color32,
    /// 3D view: lines already cut (dim neutral).
    pub view_done: Color32,
    /// 3D view: rapid moves.
    pub view_rapid: Color32,
    /// 3D view: labels and the origin dot.
    pub view_text: Color32,
    /// 3D view: tools 1, 2, 3, … (tool 0 uses `view_cut`).
    pub tool: [Color32; 6],
    /// 3D view: the laser dot.
    pub laser: Color32,
}

pub const DARK: Tokens = Tokens {
    bar: rgb(0x171B21),
    field: rgb(0x1A1F26),
    panel: rgb(0x22272F),
    header: rgb(0x2A303A),
    rule: rgb(0x313843),
    hover: rgb(0x333B47),
    pressed: rgb(0x262C35),
    border: rgb(0x38404C),
    control_border: rgb(0x7E8794),
    text: rgb(0xE1E5EA),
    dim: rgb(0x8F98A6),
    accent: rgb(0x22A6C8),
    accent_soft: rgb(0x174655),
    view_top: rgb(0x2A313C),
    view_bottom: rgb(0x1A1E25),
    grid: rgb(0x2E3540),
    grid_major: rgb(0x3D4552),
    ok: rgb(0x46C08A),
    warn: rgb(0xE8A93C),
    err: rgb(0xEE5E5A),
    accent_fill: rgb(0x22A6C8),
    on_accent: rgb(0x0E1116),
    ok_fill: rgb(0x46C08A),
    on_ok: rgb(0x0E1116),
    warn_fill: rgb(0xE8A93C),
    on_warn: rgb(0x0E1116),
    danger_fill: rgb(0xC4363A),
    on_danger: rgb(0xFFFFFF),
    axis: [rgb(0xF06A63), rgb(0x57C46B), rgb(0x6AA1F8)],
    axis_a: rgb(0xC38BF0),
    view_cut: rgb(0x3FC1E0),
    view_done: rgb(0x7D8796),
    view_rapid: rgb(0xC9A24A),
    view_text: rgb(0xE1E5EA),
    tool: [rgb(0x4FA3FF), rgb(0xF29D38), rgb(0x6CCB5F), rgb(0xD06CF0), rgb(0xF05D6C), rgb(0x3FD0C9)],
    laser: rgb(0xFF3030),
};

pub const LIGHT: Tokens = Tokens {
    bar: rgb(0xE6E9EE),
    field: rgb(0xFFFFFF),
    panel: rgb(0xF4F6F8),
    header: rgb(0xE9ECF0),
    rule: rgb(0xD5DAE1),
    hover: rgb(0xDDE3EA),
    pressed: rgb(0xD3DAE3),
    border: rgb(0xC9D0D9),
    control_border: rgb(0x707B8B),
    text: rgb(0x1C222B),
    dim: rgb(0x5B6573),
    accent: rgb(0x0B6A83),
    accent_soft: rgb(0xC9E8F0),
    view_top: rgb(0xF2F4F7),
    view_bottom: rgb(0xDCE1E8),
    grid: rgb(0xD0D6DE),
    grid_major: rgb(0xB4BDC9),
    ok: rgb(0x17704A),
    warn: rgb(0x8A5600),
    // Darker than the danger fill: the Stop now outline text sits on `bar`.
    err: rgb(0xC02B27),
    accent_fill: rgb(0x0B6A83),
    on_accent: rgb(0xFFFFFF),
    ok_fill: rgb(0x17704A),
    on_ok: rgb(0xFFFFFF),
    // Amber like the dark theme, so Hold reads as a warning, not brown.
    warn_fill: rgb(0xE8A93C),
    on_warn: rgb(0x1C222B),
    danger_fill: rgb(0xC62F2B),
    on_danger: rgb(0xFFFFFF),
    axis: [rgb(0xC62F2B), rgb(0x176F45), rgb(0x1F5FD0)],
    axis_a: rgb(0x7B3FB8),
    view_cut: rgb(0x0B6A83),
    view_done: rgb(0x6E7682),
    view_rapid: rgb(0x8A6A1C),
    view_text: rgb(0x222831),
    tool: [rgb(0x1F5FC9), rgb(0xB35A00), rgb(0x2E7D32), rgb(0x8E3FB0), rgb(0xC0283A), rgb(0x00807A)],
    laser: rgb(0xD91E1E),
};

/// Shop floor colours: the desk set. Its edges are thicker
/// (`Metrics.control_stroke`), not louder: in the text colour they matched
/// the Stop now outline, so Hold and Stop no longer led (UI plan E7). Kept as
/// names so the active set is read per density in one place.
pub const DARK_SHOP_FLOOR: Tokens = DARK;
pub const LIGHT_SHOP_FLOOR: Tokens = LIGHT;

/// How big and how loud the controls are.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Density {
    /// At the desk.
    #[default]
    Comfortable,
    /// Gloves and distance: bigger targets, thicker edges, 3 px focus ring.
    ShopFloor,
}

impl Density {
    pub const ALL: [Density; 2] = [Density::Comfortable, Density::ShopFloor];

    /// Value of the `ui_density` config key.
    pub fn key(self) -> &'static str {
        match self {
            Density::Comfortable => "comfortable",
            Density::ShopFloor => "shop_floor",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Density::Comfortable => "Comfortable",
            Density::ShopFloor => "Shop floor",
        }
    }

    /// Reads a `ui_density` value; anything unknown is Comfortable.
    pub fn from_key(s: &str) -> Density {
        Density::parse(s).unwrap_or(Density::Comfortable)
    }

    /// Reads a `ui_density` value; `None` when it names no density.
    pub fn parse(s: &str) -> Option<Density> {
        Density::ALL.into_iter().find(|d| d.key() == s.trim())
    }
}

/// Environment variable that sets the density for this window over the
/// saved `ui_density` (`comfortable` or `shop_floor`). For a shop PC that
/// should always open in Shop floor, and for the screenshot script.
pub const DENSITY_ENV: &str = "XSENDER_UI_DENSITY";

/// The density named by `XSENDER_UI_DENSITY`, read once. An unknown value is
/// ignored (with a warning), so the saved setting applies.
pub fn density_override() -> Option<Density> {
    static OVERRIDE: std::sync::OnceLock<Option<Density>> = std::sync::OnceLock::new();
    *OVERRIDE.get_or_init(|| {
        let v = std::env::var(DENSITY_ENV).ok()?;
        let d = Density::parse(&v);
        if d.is_none() {
            eprintln!("xsender-ui: ignoring {DENSITY_ENV}={v:?}; use \"comfortable\" or \"shop_floor\"");
        }
        d
    })
}

thread_local! {
    // The window draws on one thread; each test window has its own.
    static LIGHT_ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static DENSITY: std::cell::Cell<Density> = const { std::cell::Cell::new(Density::Comfortable) };
    static STILL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The active colour set. `T.panel` reads the dark or the light value, with
/// the Shop floor overrides when that density is on.
pub struct Active;
pub static T: Active = Active;
impl std::ops::Deref for Active {
    type Target = Tokens;
    fn deref(&self) -> &Tokens {
        match (is_light(), density()) {
            (false, Density::Comfortable) => &DARK,
            (true, Density::Comfortable) => &LIGHT,
            (false, Density::ShopFloor) => &DARK_SHOP_FLOOR,
            (true, Density::ShopFloor) => &LIGHT_SHOP_FLOOR,
        }
    }
}

pub fn is_light() -> bool {
    LIGHT_ON.with(|l| l.get())
}

/// Switches the colour set and re-applies the egui style.
pub fn set_light(ctx: &egui::Context, light: bool) {
    if is_light() != light {
        LIGHT_ON.with(|l| l.set(light));
        style(ctx);
    }
}

pub fn density() -> Density {
    DENSITY.with(|d| d.get())
}

/// Switches the density and re-applies the egui style.
pub fn set_density(ctx: &egui::Context, d: Density) {
    if density() != d {
        DENSITY.with(|c| c.set(d));
        style(ctx);
    }
}

/// True when the user asked for no animation: every `motion` duration is 0.
pub fn reduce_motion() -> bool {
    STILL.with(|s| s.get())
}

pub fn set_reduce_motion(ctx: &egui::Context, on: bool) {
    STILL.with(|s| s.set(on));
    ctx.all_styles_mut(|s| s.animation_time = motion::fast());
}

/// The operating system's "reduce motion" accessibility setting, when known.
/// Read once; the answer does not change while the window is open.
pub fn os_reduce_motion() -> Option<bool> {
    static OS: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
    *OS.get_or_init(read_os_reduce_motion)
}

#[cfg(target_os = "macos")]
fn read_os_reduce_motion() -> Option<bool> {
    let out = std::process::Command::new("defaults").args(["read", "com.apple.universalaccess", "reduceMotion"]).output().ok()?;
    if !out.status.success() {
        // The key is missing until the user touches the setting: off.
        return Some(false);
    }
    Some(String::from_utf8_lossy(&out.stdout).trim() == "1")
}

#[cfg(not(target_os = "macos"))]
fn read_os_reduce_motion() -> Option<bool> {
    None
}

/// What a button means; picks its fill, text and edge colours.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Neutral,
    /// Accent: the main action of a card.
    Primary,
    /// Run, Resume, Allow.
    Ok,
    /// Hold, Pause, Unlock.
    Warn,
    /// Stop job, Stop now in alarm, Deny all.
    Danger,
    /// Stop now at rest, Stop jog: red edge and text, no fill.
    DangerOutline,
}

impl Tone {
    pub const ALL: [Tone; 6] = [Tone::Neutral, Tone::Primary, Tone::Ok, Tone::Warn, Tone::Danger, Tone::DangerOutline];
}

/// (fill, text, edge) for a tone in the active theme.
pub fn solid(tone: Tone) -> (Color32, Color32, Stroke) {
    let w = layout::current().control_stroke;
    match tone {
        Tone::Neutral => (T.header, T.text, Stroke::new(w, T.control_border)),
        Tone::Primary => (T.accent_fill, T.on_accent, Stroke::NONE),
        Tone::Ok => (T.ok_fill, T.on_ok, Stroke::NONE),
        Tone::Warn => (T.warn_fill, T.on_warn, Stroke::NONE),
        Tone::Danger => (T.danger_fill, T.on_danger, Stroke::NONE),
        Tone::DangerOutline => (Color32::TRANSPARENT, T.err, Stroke::new(1.5, T.err)),
    }
}

/// Type scale: base 13, ratio 1.125, with jumps for the DRO and distance mode.
/// Sizes are egui points, so they follow the UI size and keyboard zoom.
pub mod ty {
    use egui::TextStyle;

    /// Section titles (uppercase, semibold).
    pub const CAPTION: f32 = 11.5;
    /// Help text, captions, status bar, form labels.
    pub const SMALL: f32 = 12.0;
    /// Default text and buttons.
    pub const BODY: f32 = 13.0;
    /// Safety cluster, run row, primary actions.
    pub const BUTTON_LG: f32 = 15.0;
    /// Card titles, file name, dialog titles.
    pub const TITLE: f32 = 15.0;
    /// Modal titles, state pill in Shop floor.
    pub const HEADING: f32 = 17.0;
    /// G-code list, console, gutter.
    pub const MONO: f32 = 12.0;
    /// Line height of `MONO` text (console and G-code rows).
    pub const MONO_LINE: f32 = 16.0;
    /// Work position when the value is too long for its column at `DRO`
    /// (four integer digits, or four decimals): the whole value steps down
    /// one size instead of being cut.
    pub const DRO_SM: f32 = 21.0;
    /// Work position.
    pub const DRO: f32 = 28.0;
    /// Work position, big DRO.
    pub const DRO_LG: f32 = 44.0;
    /// Distance-mode progress percent.
    pub const DISPLAY: f32 = 64.0;
    /// The smallest text anywhere.
    pub const MIN: f32 = CAPTION;

    fn named(n: &'static str) -> TextStyle {
        TextStyle::Name(n.into())
    }
    pub fn caption() -> TextStyle {
        named("caption")
    }
    pub fn button_lg() -> TextStyle {
        named("button_lg")
    }
    pub fn title() -> TextStyle {
        named("title")
    }
    pub fn heading() -> TextStyle {
        named("heading")
    }
    pub fn dro() -> TextStyle {
        named("dro")
    }
    pub fn dro_lg() -> TextStyle {
        named("dro_lg")
    }
    pub fn display() -> TextStyle {
        named("display")
    }
    /// Small monospace (`SMALL` in Plex Mono): live numbers in the status
    /// bar, setting keys, chords. `.monospace().small()` would end up in
    /// Plex Sans – the last text style set wins.
    pub fn mono_small() -> TextStyle {
        named("mono_small")
    }
    /// The semibold family at whatever size the text style gives: selected
    /// items (plan 1.7). egui's `strong()` only changes the colour.
    pub fn semibold() -> egui::FontFamily {
        egui::FontFamily::Name(super::SEMIBOLD.into())
    }
    /// IBM Plex Mono SemiBold: the work position digits (plan E1c).
    pub fn mono_semibold() -> egui::FontFamily {
        egui::FontFamily::Name(super::MONO_SEMIBOLD.into())
    }
}

/// Spacing on a 4 px grid.
pub mod space {
    pub const XXS: f32 = 2.0;
    pub const XS: f32 = 4.0;
    pub const S: f32 = 8.0;
    pub const M: f32 = 12.0;
    pub const L: f32 = 16.0;
    pub const XL: f32 = 24.0;
    pub const XXL: f32 = 32.0;
}

pub mod radius {
    /// Buttons, inputs.
    pub const SM: u8 = 4;
    /// Insets, segmented track.
    pub const MD: u8 = 6;
    /// Cards, toolbar, dialogs, toasts.
    pub const LG: u8 = 10;
    /// State pill, chips, badges.
    pub const PILL: u8 = 255;
}

/// Shadows by height, chosen by theme.
pub mod elevation {
    use super::is_light;
    use egui::{Color32, Shadow};

    fn shadow(y: i8, blur: u8, dark_alpha: u8, light_alpha: u8) -> Shadow {
        let a = if is_light() { light_alpha } else { dark_alpha };
        Shadow { offset: [0, y], blur, spread: 0, color: Color32::from_black_alpha(a) }
    }
    /// Cards.
    pub fn e1() -> Shadow {
        shadow(2, 8, 60, 18)
    }
    /// Toasts, menus.
    pub fn e2() -> Shadow {
        shadow(6, 18, 80, 24)
    }
    /// Modals and the approval dialog.
    pub fn e3() -> Shadow {
        shadow(12, 32, 110, 32)
    }
    /// Dims the window behind a modal.
    pub fn scrim() -> Color32 {
        Color32::from_black_alpha(if is_light() { 60 } else { 110 })
    }
}

/// Animation durations in seconds; all 0 with reduce motion.
pub mod motion {
    use super::reduce_motion;

    /// Hover, exit.
    pub const FAST: f32 = 0.08;
    /// Toast and banner enter, segmented change.
    pub const BASE: f32 = 0.14;
    /// Modal enter, view transition.
    pub const SLOW: f32 = 0.22;

    fn or_still(d: f32) -> f32 {
        if reduce_motion() { 0.0 } else { d }
    }
    pub fn fast() -> f32 {
        or_still(FAST)
    }
    pub fn base() -> f32 {
        or_still(BASE)
    }
    pub fn slow() -> f32 {
        or_still(SLOW)
    }
}

/// Window and control sizes for each density.
pub mod layout {
    use super::{density, Density};
    use egui::Vec2;

    /// Shop floor sizes are for gloved hands (UI plan 2026-12-16, E2, E2b):
    /// the safety buttons are 160×72 pt, 19 mm high at 100 % UI size on a
    /// 96 ppi screen, the jog keys 88×80, the motion buttons and Set 0 72
    /// high, the override steps 72×56 (`tests/ui_visual.rs`). The jog steps
    /// stay narrower than the plan's 72 (see `step_w`).
    pub struct Metrics {
        /// Top bar height; holds a `safety_btn` with `space::XS` above and
        /// below.
        pub bar_h: f32,
        /// State rail under the top bar.
        pub rail_h: f32,
        pub status_h: f32,
        /// Gap between cards and the window edge.
        pub gutter: f32,
        /// Program card width. At the desk it leaves the tool-change card
        /// room between the cards in a 1000 px window, beside the wider
        /// machine card.
        pub left_w: f32,
        /// Machine card width; fits the X/Y keys and the Z column of the
        /// jog pad inside the card padding, and the tab row on one line
        /// with "Machine" (plan D6b).
        pub right_w: f32,
        /// Collapsed machine panel rail.
        pub rail_w: f32,
        /// Narrow layout: pinned bottom safety bar; holds a `safety_btn`.
        pub action_bar_h: f32,
        /// Default control height.
        pub control_h: f32,
        pub small_h: f32,
        /// Floor for any action that moves the machine or changes zero.
        pub motion_h: f32,
        pub jog_key: Vec2,
        /// Hold, Stop job and Stop now.
        pub safety_btn: Vec2,
        /// The feed and spindle override steps (−10, +10, 100 %).
        pub override_step: Vec2,
        /// Edge of inputs and buttons.
        pub control_stroke: f32,
        /// Keyboard focus ring.
        pub focus_stroke: f32,
        /// Card padding.
        pub card_pad: i8,
        /// The DRO's Set 0 button (its height is the motion floor).
        pub set0: Vec2,
        /// Narrowest jog step button (Shop floor: a gloved finger). Shop
        /// floor's 48 is the widest that keeps each step ladder on one row
        /// in the machine card; the plan's 72 would put the jog pad out of
        /// view while a job runs, and waits for the owner.
        pub step_w: f32,
        /// Gap between jog steps: wide in Shop floor, so a gloved finger
        /// cannot pick 50 for 5; tight at the desk, so each ladder fits one
        /// row in the side panel (VD M-3).
        pub step_gap: f32,
        /// Radius of the selected jog step's check badge: larger in Shop
        /// floor, where everything else grows too (VD N-L2).
        pub step_mark_r: f32,
        /// Work position text size in points: `ty::DRO` at the desk,
        /// double in Shop floor so it reads at 1–2 m (UI plan E1a). Draw it
        /// with `FontId::new(m.dro, ty::mono_semibold())` (E1c). The
        /// `ty::dro()` text style stays at `ty::DRO`, so a caller opts in.
        pub dro: f32,
    }

    pub const COMFORTABLE: Metrics = Metrics {
        bar_h: 52.0,
        rail_h: 4.0,
        status_h: 28.0,
        gutter: 12.0,
        left_w: 312.0,
        right_w: 364.0,
        rail_w: 40.0,
        action_bar_h: 64.0,
        control_h: 28.0,
        small_h: 24.0,
        motion_h: 32.0,
        jog_key: Vec2::new(52.0, 44.0),
        safety_btn: Vec2::new(112.0, 40.0),
        override_step: Vec2::new(40.0, 28.0),
        control_stroke: 1.0,
        focus_stroke: 2.0,
        card_pad: 12,
        set0: Vec2::new(64.0, 32.0),
        step_w: 32.0,
        step_gap: super::space::XS,
        step_mark_r: 5.0,
        dro: super::ty::DRO,
    };

    pub const SHOP_FLOOR: Metrics = Metrics {
        bar_h: 88.0,
        rail_h: 6.0,
        status_h: 32.0,
        gutter: 12.0,
        left_w: 340.0,
        right_w: 416.0,
        rail_w: 48.0,
        action_bar_h: 88.0,
        control_h: 40.0,
        small_h: 32.0,
        motion_h: 72.0,
        jog_key: Vec2::new(88.0, 80.0),
        safety_btn: Vec2::new(160.0, 72.0),
        override_step: Vec2::new(72.0, 56.0),
        control_stroke: 1.5,
        focus_stroke: 3.0,
        card_pad: 12,
        set0: Vec2::new(72.0, 72.0),
        step_w: 48.0,
        step_gap: super::space::M,
        step_mark_r: 7.0,
        dro: 2.0 * super::ty::DRO,
    };

    pub fn of(d: Density) -> &'static Metrics {
        match d {
            Density::Comfortable => &COMFORTABLE,
            Density::ShopFloor => &SHOP_FLOOR,
        }
    }

    /// Metrics for the active density.
    pub fn current() -> &'static Metrics {
        of(density())
    }
}

pub fn card_shadow() -> Shadow {
    elevation::e1()
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(T.panel)
        .stroke(Stroke::new(1.0, T.border))
        .corner_radius(CornerRadius::same(radius::LG))
        .inner_margin(egui::Margin::same(layout::current().card_pad))
        .shadow(card_shadow())
}

pub const MONO: &str = "plex-mono";
/// How far egui fades a disabled plain widget.
pub const DISABLED_ALPHA: f32 = 0.6;
const SEMIBOLD: &str = "semibold";
/// The work position face (`ty::mono_semibold`).
const MONO_SEMIBOLD: &str = "plex-mono-semibold";

pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let sans = include_bytes!("../assets/fonts/IBMPlexSans.ttf");
    let mono = include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf");
    let mono_semibold = include_bytes!("../assets/fonts/IBMPlexMono-SemiBold.ttf");
    let weight = |w: f32| {
        FontData::from_static(sans).tweak(egui::epaint::text::FontTweak {
            coords: egui::epaint::text::VariationCoords::new([(*b"wght", w)]),
            ..Default::default()
        })
    };
    fonts.font_data.insert("plex".into(), Arc::new(weight(420.0)));
    fonts.font_data.insert("plex-semibold".into(), Arc::new(weight(600.0)));
    fonts.font_data.insert(MONO.into(), Arc::new(FontData::from_static(mono)));
    fonts.font_data.insert(MONO_SEMIBOLD.into(), Arc::new(FontData::from_static(mono_semibold)));
    fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "plex".into());
    fonts.families.get_mut(&FontFamily::Monospace).unwrap().insert(0, MONO.into());
    let mut semibold = vec!["plex-semibold".to_string()];
    semibold.extend(fonts.families[&FontFamily::Proportional].iter().skip(1).cloned());
    fonts.families.insert(FontFamily::Name(SEMIBOLD.into()), semibold);
    // The regular mono and its fallbacks for any glyph SemiBold lacks.
    let mut mono_family = vec![MONO_SEMIBOLD.to_string()];
    mono_family.extend(fonts.families[&FontFamily::Monospace].iter().cloned());
    fonts.families.insert(FontFamily::Name(MONO_SEMIBOLD.into()), mono_family);
    ctx.set_fonts(fonts);
    style(ctx);
}

/// Every text style, built-in and named.
fn text_styles() -> [(TextStyle, FontId); 13] {
    let semi = |s: f32| FontId::new(s, FontFamily::Name(SEMIBOLD.into()));
    [
        (TextStyle::Body, FontId::proportional(ty::BODY)),
        (TextStyle::Button, FontId::proportional(ty::BODY)),
        (TextStyle::Small, FontId::proportional(ty::SMALL)),
        (TextStyle::Monospace, FontId::monospace(ty::MONO)),
        (TextStyle::Heading, semi(ty::TITLE)),
        (ty::caption(), semi(ty::CAPTION)),
        (ty::button_lg(), semi(ty::BUTTON_LG)),
        (ty::title(), semi(ty::TITLE)),
        (ty::heading(), semi(ty::HEADING)),
        (ty::dro(), FontId::monospace(ty::DRO)),
        (ty::dro_lg(), FontId::monospace(ty::DRO_LG)),
        (ty::display(), FontId::monospace(ty::DISPLAY)),
        (ty::mono_small(), FontId::monospace(ty::SMALL)),
    ]
}

/// Colours and spacing from the active colour set and density.
fn style(ctx: &egui::Context) {
    let light = is_light();
    let m = layout::current();
    let control = Stroke::new(m.control_stroke, T.control_border);
    let mut v = if light { egui::Visuals::light() } else { egui::Visuals::dark() };
    v.panel_fill = T.panel;
    v.window_fill = T.panel;
    v.window_stroke = Stroke::new(1.0, T.border);
    v.window_shadow = elevation::e3();
    v.popup_shadow = elevation::e2();
    v.extreme_bg_color = T.field;
    v.faint_bg_color = T.header;
    v.override_text_color = Some(T.text);
    v.weak_text_color = Some(T.dim);
    v.hyperlink_color = T.accent;
    v.warn_fg_color = T.warn;
    v.error_fg_color = T.err;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, T.rule);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, T.text);
    v.widgets.inactive.bg_fill = T.header;
    v.widgets.inactive.weak_bg_fill = T.header;
    v.widgets.inactive.bg_stroke = control;
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, T.text);
    // Hover changes the fill only; the accent is kept for focus and selection.
    v.widgets.hovered.bg_fill = T.hover;
    v.widgets.hovered.weak_bg_fill = T.hover;
    v.widgets.hovered.bg_stroke = control;
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, T.text);
    // egui draws pressed widgets with the `active` style: the pressed fill
    // only. Keyboard focus gets the one global ring (`ui_kit::a11y`), so a
    // click never looks like focus or selection.
    v.widgets.active.bg_fill = T.pressed;
    v.widgets.active.weak_bg_fill = T.pressed;
    v.widgets.active.bg_stroke = control;
    v.widgets.active.fg_stroke = Stroke::new(1.0, T.text);
    v.widgets.open.bg_fill = T.pressed;
    v.widgets.open.weak_bg_fill = T.pressed;
    v.widgets.open.bg_stroke = control;
    v.widgets.open.fg_stroke = Stroke::new(1.0, T.text);
    v.selection.bg_fill = T.accent_soft;
    v.selection.stroke = Stroke::new(1.5, T.accent);
    // Disabled widgets fade with the panel instead of looking like a filled,
    // available control, but their text keeps at least 3:1 (checked in
    // `tests/ui_theme.rs`). The `ui_kit` buttons draw their own disabled look.
    v.disabled_alpha = DISABLED_ALPHA;
    v.window_corner_radius = CornerRadius::same(radius::LG);
    v.menu_corner_radius = CornerRadius::same(radius::MD);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.active, &mut v.widgets.open, &mut v.widgets.hovered] {
        w.corner_radius = CornerRadius::same(radius::SM);
        w.expansion = 0.0;
    }
    ctx.options_mut(|o| o.theme_preference = if light { egui::ThemePreference::Light } else { egui::ThemePreference::Dark });
    ctx.set_visuals_of(egui::Theme::Dark, v.clone());
    ctx.set_visuals_of(egui::Theme::Light, v);
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        ctx.style_mut_of(theme, |s| {
            s.spacing.item_spacing = Vec2::new(space::S, space::XS);
            s.spacing.button_padding = Vec2::new(space::S, space::XS);
            s.spacing.interact_size.y = m.control_h;
            s.interaction.tooltip_delay = 0.3;
            s.interaction.show_tooltips_only_when_still = false;
            s.animation_time = motion::fast();
            for (k, f) in text_styles() {
                s.text_styles.insert(k, f);
            }
        });
    }
}

/// Small uppercase section title. Shop floor draws it in the text colour.
pub fn section(ui: &mut egui::Ui, text: &str) {
    ui.add_space(space::XS);
    let color = if density() == Density::ShopFloor { T.text } else { T.dim };
    ui.label(egui::RichText::new(text.to_uppercase()).text_style(ty::caption()).color(color).extra_letter_spacing(0.6));
}

/// The colour of axis `i` in the active theme: 0 X, 1 Y, 2 Z, 3 A. An index
/// past A has no axis colour and gets `dim`.
pub fn axis_color(i: usize) -> Color32 {
    T.axis.get(i).copied().unwrap_or(if i == 3 { T.axis_a } else { T.dim })
}

pub fn state_color(state: &str) -> Color32 {
    match state {
        "Idle" => T.ok,
        "Run" | "Jog" | "Home" => T.accent,
        "Hold" | "Door" | "Tool" | "Sleep" | "Check" => T.warn,
        "Alarm" => T.err,
        _ => T.dim,
    }
}
