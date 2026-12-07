//! xsender look: one token set ("slate"), applied to egui once.
//! Inspired by SolidCraft's dense dark style; the values and names are our own.

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Shadow, Stroke, Vec2};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Tokens {
    pub bar: Color32,
    pub field: Color32,
    pub panel: Color32,
    pub header: Color32,
    pub rule: Color32,
    pub hover: Color32,
    pub border: Color32,
    pub control_border: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub view_top: Color32,
    pub view_bottom: Color32,
    pub grid: Color32,
    pub grid_major: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub err: Color32,
    pub axis: [Color32; 3],
    pub cut: Color32,
    pub rapid: Color32,
    pub done: Color32,
}

pub const T: Tokens = Tokens {
    bar: Color32::from_rgb(0x17, 0x1B, 0x21),
    field: Color32::from_rgb(0x1A, 0x1F, 0x26),
    panel: Color32::from_rgb(0x22, 0x27, 0x2F),
    header: Color32::from_rgb(0x2A, 0x30, 0x3A),
    rule: Color32::from_rgb(0x31, 0x38, 0x43),
    hover: Color32::from_rgb(0x33, 0x3B, 0x47),
    border: Color32::from_rgb(0x38, 0x40, 0x4C),
    control_border: Color32::from_rgb(0x45, 0x4E, 0x5C),
    text: Color32::from_rgb(0xE1, 0xE5, 0xEA),
    dim: Color32::from_rgb(0x8F, 0x98, 0xA6),
    accent: Color32::from_rgb(0x22, 0xA6, 0xC8),
    accent_soft: Color32::from_rgb(0x17, 0x46, 0x55),
    view_top: Color32::from_rgb(0x2A, 0x31, 0x3C),
    view_bottom: Color32::from_rgb(0x1A, 0x1E, 0x25),
    grid: Color32::from_rgb(0x2E, 0x35, 0x40),
    grid_major: Color32::from_rgb(0x3D, 0x45, 0x52),
    ok: Color32::from_rgb(0x46, 0xC0, 0x8A),
    warn: Color32::from_rgb(0xE8, 0xA9, 0x3C),
    err: Color32::from_rgb(0xEE, 0x5E, 0x5A),
    axis: [Color32::from_rgb(0xE5, 0x53, 0x4B), Color32::from_rgb(0x57, 0xC4, 0x6B), Color32::from_rgb(0x4C, 0x8D, 0xF6)],
    cut: Color32::from_rgb(0x3F, 0xC1, 0xE0),
    rapid: Color32::from_rgba_premultiplied(0x6A, 0x5A, 0x2C, 0xA0),
    done: Color32::from_rgb(0x5E, 0x67, 0x75),
};

pub fn card_shadow() -> Shadow {
    Shadow { offset: [0, 3], blur: 12, spread: 0, color: Color32::from_black_alpha(70) }
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(T.panel)
        .stroke(Stroke::new(1.0, T.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::same(10))
        .shadow(card_shadow())
}

pub const MONO: &str = "plex-mono";

pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let sans = include_bytes!("../assets/fonts/IBMPlexSans.ttf");
    let mono = include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf");
    let weight = |w: f32| {
        FontData::from_static(sans).tweak(egui::epaint::text::FontTweak {
            coords: egui::epaint::text::VariationCoords::new([(*b"wght", w)]),
            ..Default::default()
        })
    };
    fonts.font_data.insert("plex".into(), Arc::new(weight(420.0)));
    fonts.font_data.insert("plex-semibold".into(), Arc::new(weight(600.0)));
    fonts.font_data.insert(MONO.into(), Arc::new(FontData::from_static(mono)));
    fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "plex".into());
    fonts.families.get_mut(&FontFamily::Monospace).unwrap().insert(0, MONO.into());
    let mut semibold = vec!["plex-semibold".to_string()];
    semibold.extend(fonts.families[&FontFamily::Proportional].iter().skip(1).cloned());
    fonts.families.insert(FontFamily::Name("semibold".into()), semibold);
    ctx.set_fonts(fonts);

    let mut v = egui::Visuals::dark();
    v.panel_fill = T.panel;
    v.window_fill = T.panel;
    v.window_stroke = Stroke::new(1.0, T.border);
    v.window_shadow = card_shadow();
    v.extreme_bg_color = T.field;
    v.faint_bg_color = T.header;
    v.override_text_color = Some(T.text);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, T.rule);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, T.text);
    v.widgets.inactive.bg_fill = T.header;
    v.widgets.inactive.weak_bg_fill = T.header;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, T.control_border);
    v.widgets.hovered.bg_fill = T.hover;
    v.widgets.hovered.weak_bg_fill = T.hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, T.accent);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, T.text);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    v.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    v.widgets.open.fg_stroke = Stroke::new(1.0, T.text);
    v.weak_text_color = Some(T.dim);
    v.widgets.active.bg_fill = T.accent_soft;
    v.widgets.active.weak_bg_fill = T.accent_soft;
    v.selection.bg_fill = T.accent_soft;
    v.selection.stroke = Stroke::new(1.0, T.accent);
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(6);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.active, &mut v.widgets.open, &mut v.widgets.hovered] {
        w.corner_radius = CornerRadius::same(4);
    }
    ctx.options_mut(|o| o.theme_preference = egui::ThemePreference::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, v.clone());
    ctx.set_visuals_of(egui::Theme::Light, v);
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
    ctx.style_mut_of(theme, |s| {
        s.spacing.item_spacing = Vec2::new(6.0, 5.0);
        s.spacing.button_padding = Vec2::new(8.0, 4.0);
        s.spacing.interact_size.y = 24.0;
        s.interaction.tooltip_delay = 0.3;
        s.interaction.show_tooltips_only_when_still = false;
        use egui::{FontId, TextStyle};
        s.text_styles.insert(TextStyle::Body, FontId::proportional(13.0));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(13.0));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(11.0));
        s.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.5));
        s.text_styles.insert(TextStyle::Heading, FontId::new(14.0, FontFamily::Name("semibold".into())));
    });
    }
}

/// Small uppercase section title.
pub fn section(ui: &mut egui::Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new(text.to_uppercase()).size(10.5).color(T.dim).extra_letter_spacing(0.6));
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
