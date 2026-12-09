//! Theme tokens: WCAG contrast of every documented colour pair in both
//! themes, tone colour pairs, density overrides, the egui style built from
//! the tokens, and a source scan that keeps raw colours and literal text
//! sizes inside `theme.rs`.

mod common;
use common::*;
use egui::Color32;
use serde_json::json;
use xsender_ui::app::Tab;
use xsender_ui::theme::{self, layout, solid, ty, Density, Tokens, Tone, DARK, LIGHT};

/// WCAG 2.x relative luminance.
fn luminance(c: Color32) -> f64 {
    let lin = |v: u8| {
        let s = v as f64 / 255.0;
        if s <= 0.03928 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

fn contrast(a: Color32, b: Color32) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

const TEXT: f64 = 4.5;
const GRAPHIC: f64 = 3.0;

/// (name, foreground, background, minimum ratio) for one theme.
fn pairs(t: &Tokens, light: bool) -> Vec<(String, Color32, Color32, f64)> {
    let mut p: Vec<(String, Color32, Color32, f64)> = vec![];
    let mut add = |n: &str, fg: Color32, bg: Color32, min: f64| p.push((n.to_string(), fg, bg, min));
    // Surfaces and text.
    add("text on panel", t.text, t.panel, TEXT);
    add("text on bar", t.text, t.bar, TEXT);
    add("text on header", t.text, t.header, TEXT);
    add("text on field", t.text, t.field, TEXT);
    add("text on hover", t.text, t.hover, TEXT);
    add("text on pressed", t.text, t.pressed, TEXT);
    add("text on accent_soft", t.text, t.accent_soft, TEXT);
    add("dim on panel", t.dim, t.panel, TEXT);
    add("dim on bar", t.dim, t.bar, TEXT);
    add("accent on panel", t.accent, t.panel, TEXT);
    add("ok on panel", t.ok, t.panel, TEXT);
    add("warn on panel", t.warn, t.panel, TEXT);
    add("err on panel", t.err, t.panel, TEXT);
    if light {
        add("ok on bar", t.ok, t.bar, TEXT);
        add("warn on bar", t.warn, t.bar, TEXT);
        add("dim on header", t.dim, t.header, TEXT);
    }
    // Borders and the focus ring.
    add("control_border on panel", t.control_border, t.panel, GRAPHIC);
    add("control_border on field", t.control_border, t.field, GRAPHIC);
    // The disabled Hold outline in the top bar.
    add("control_border on bar", t.control_border, t.bar, GRAPHIC);
    add("focus ring on panel", t.accent, t.panel, GRAPHIC);
    add("focus ring on bar", t.accent, t.bar, GRAPHIC);
    add("focus ring on field", t.accent, t.field, GRAPHIC);
    // Action fills and their text.
    add("on_accent on accent_fill", t.on_accent, t.accent_fill, TEXT);
    add("on_ok on ok_fill", t.on_ok, t.ok_fill, TEXT);
    add("on_warn on warn_fill", t.on_warn, t.warn_fill, TEXT);
    add("on_danger on danger_fill", t.on_danger, t.danger_fill, TEXT);
    add("danger outline on panel", t.err, t.panel, TEXT);
    if !light {
        add("danger outline on bar", t.err, t.bar, TEXT);
    }
    // Axis letters.
    for (i, a) in ["X", "Y", "Z"].iter().enumerate() {
        add(&format!("axis {a} on field"), t.axis[i], t.field, TEXT);
        add(&format!("axis {a} on panel"), t.axis[i], t.panel, TEXT);
    }
    if !light {
        add("axis Z on header", t.axis[2], t.header, TEXT);
    }
    // 3D view strokes, on both ends of the background gradient.
    for (bg_name, bg) in [("view_top", t.view_top), ("view_bottom", t.view_bottom)] {
        add(&format!("view_cut on {bg_name}"), t.view_cut, bg, GRAPHIC);
        add(&format!("view_done on {bg_name}"), t.view_done, bg, GRAPHIC);
        add(&format!("view_rapid on {bg_name}"), t.view_rapid, bg, GRAPHIC);
        add(&format!("live segment on {bg_name}"), t.accent, bg, GRAPHIC);
        add(&format!("view_text on {bg_name}"), t.view_text, bg, TEXT);
        add(&format!("laser on {bg_name}"), t.laser, bg, GRAPHIC);
        for (k, c) in t.tool.iter().enumerate() {
            add(&format!("tool {} on {bg_name}", k + 1), *c, bg, GRAPHIC);
        }
    }
    p
}

#[test]
fn every_token_pair_meets_its_contrast_minimum() {
    let mut bad = vec![];
    for (theme, t, light) in [("DARK", &DARK, false), ("LIGHT", &LIGHT, true)] {
        for (name, fg, bg, min) in pairs(t, light) {
            let r = contrast(fg, bg);
            if r < min {
                bad.push(format!("{theme}: {name} is {r:.2}:1, needs {min}:1"));
            }
        }
    }
    assert!(bad.is_empty(), "contrast too low:\n{}", bad.join("\n"));
}

#[test]
fn plan_values_are_the_token_values() {
    let hex = |c: Color32| format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b());
    assert_eq!(hex(DARK.control_border), "#7E8794");
    assert_eq!(hex(LIGHT.control_border), "#707B8B");
    assert_eq!(hex(LIGHT.ok), "#17704A");
    assert_eq!(hex(LIGHT.warn), "#8A5600");
    assert_eq!(hex(LIGHT.accent), "#0B6A83");
    assert_eq!(DARK.axis.map(hex), ["#F06A63", "#57C46B", "#6AA1F8"]);
    assert_eq!(LIGHT.axis.map(hex), ["#C62F2B", "#176F45", "#1F5FD0"]);
    assert_eq!([DARK.view_cut, DARK.view_done, DARK.view_rapid].map(hex), ["#3FC1E0", "#7D8796", "#C9A24A"]);
    assert_eq!([LIGHT.view_cut, LIGHT.view_done, LIGHT.view_rapid].map(hex), ["#0B6A83", "#6E7682", "#8A6A1C"]);
    assert_eq!(hex(DARK.danger_fill), "#C4363A");
}

#[test]
fn shop_floor_raises_edges_and_focus() {
    assert_eq!(theme::DARK_SHOP_FLOOR.control_border, DARK.text);
    assert_eq!(theme::LIGHT_SHOP_FLOOR.control_border, LIGHT.text);
    let (c, s) = (layout::of(Density::Comfortable), layout::of(Density::ShopFloor));
    assert_eq!((c.control_stroke, c.focus_stroke, c.rail_h, c.control_h), (1.0, 2.0, 4.0, 28.0));
    assert_eq!((s.control_stroke, s.focus_stroke, s.rail_h, s.control_h), (1.5, 3.0, 6.0, 40.0));
    for d in Density::ALL {
        assert_eq!(Density::from_key(d.key()), d);
    }
    assert_eq!(Density::from_key("unknown"), Density::Comfortable);
}

#[test]
fn style_follows_tokens_tones_and_density() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    for light in [false, true] {
        patch_config(&mut h, json!({ "ui_light": light, "ui_density": "comfortable" }));
        h.run_steps(2);
        let t: &Tokens = if light { &LIGHT } else { &DARK };
        let s = h.ctx.style_of(h.ctx.theme());
        let w = &s.visuals.widgets;
        assert_eq!(s.spacing.item_spacing, egui::vec2(8.0, 4.0));
        assert_eq!(s.spacing.interact_size.y, 28.0);
        assert_eq!(w.hovered.bg_stroke, egui::Stroke::new(1.0, t.control_border), "no accent on hover");
        assert_eq!(w.hovered.bg_stroke, w.inactive.bg_stroke);
        assert_eq!(w.active.bg_fill, t.pressed, "pressed fill");
        assert_eq!(w.active.bg_stroke, egui::Stroke::new(2.0, t.accent), "focus stroke");
        assert_eq!(s.visuals.selection.stroke, egui::Stroke::new(1.5, t.accent));
        assert_eq!(w.inactive.corner_radius, egui::CornerRadius::same(theme::radius::SM));
        assert_eq!(s.visuals.window_corner_radius, egui::CornerRadius::same(theme::radius::LG));
        for (style, size) in [(ty::caption(), ty::CAPTION), (ty::title(), ty::TITLE), (ty::heading(), ty::HEADING), (ty::dro(), ty::DRO), (ty::display(), ty::DISPLAY)] {
            assert_eq!(s.text_styles[&style].size, size, "{style:?}");
        }
        assert!(s.text_styles.values().all(|f| f.size >= ty::MIN), "no text below the minimum size");

        // Tone pairs read the active theme.
        assert_eq!(solid(Tone::Neutral), (t.header, t.text, egui::Stroke::new(1.0, t.control_border)));
        assert_eq!(solid(Tone::Primary).0, t.accent_fill);
        assert_eq!(solid(Tone::Ok).1, t.on_ok);
        assert_eq!(solid(Tone::Warn), (t.warn_fill, t.on_warn, egui::Stroke::NONE));
        assert_eq!(solid(Tone::Danger), (t.danger_fill, t.on_danger, egui::Stroke::NONE));
        assert_eq!(solid(Tone::DangerOutline), (Color32::TRANSPARENT, t.err, egui::Stroke::new(1.5, t.err)));
        for tone in Tone::ALL {
            let (fill, fg, _) = solid(tone);
            let bg = if fill == Color32::TRANSPARENT { t.panel } else { fill };
            assert!(contrast(fg, bg) >= TEXT, "{tone:?} label on its fill, light={light}");
        }

        patch_config(&mut h, json!({ "ui_density": "shop_floor" }));
        h.run_steps(2);
        let s = h.ctx.style_of(h.ctx.theme());
        assert_eq!(theme::density(), Density::ShopFloor);
        assert_eq!(theme::T.control_border, t.text, "Shop floor edges in the text colour");
        assert_eq!(s.spacing.interact_size.y, 40.0);
        assert_eq!(s.visuals.widgets.inactive.bg_stroke, egui::Stroke::new(1.5, t.text));
        assert_eq!(s.visuals.widgets.active.bg_stroke.width, 3.0, "3 px focus ring");
        assert_eq!(solid(Tone::Neutral).2, egui::Stroke::new(1.5, t.text));
    }
}

#[test]
fn reduce_motion_zeroes_every_duration() {
    let mut h = harness(Tab::Control, status(&machine("Idle")));
    patch_config(&mut h, json!({ "reduce_motion": true }));
    assert!(theme::reduce_motion());
    assert_eq!((theme::motion::fast(), theme::motion::base(), theme::motion::slow()), (0.0, 0.0, 0.0));
    assert_eq!(h.ctx.style_of(h.ctx.theme()).animation_time, 0.0);
    patch_config(&mut h, json!({ "reduce_motion": false }));
    assert!(!theme::reduce_motion());
    assert_eq!(theme::motion::base(), theme::motion::BASE);
    const { assert!(theme::motion::FAST < theme::motion::BASE && theme::motion::BASE < theme::motion::SLOW) };
}

/// Lines in `src/` (outside `theme.rs`) that name a raw colour or a literal
/// text size; those belong in the theme tokens.
#[test]
fn colours_and_text_sizes_come_from_the_theme() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![];
    let mut dirs = vec![src.clone()];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") && p.file_name().is_some_and(|n| n != "theme.rs") {
                files.push(p);
            }
        }
    }
    assert!(files.len() > 10, "found the sources: {files:?}");
    let mut bad = vec![];
    for f in files {
        for (n, line) in std::fs::read_to_string(&f).unwrap().lines().enumerate() {
            let literal_size = line.match_indices(".size(").any(|(i, m)| line[i + m.len()..].starts_with(|c: char| c.is_ascii_digit()));
            if literal_size || line.contains("from_gray") || line.contains("from_rgb") {
                bad.push(format!("{}:{}: {}", f.strip_prefix(&src).unwrap().display(), n + 1, line.trim()));
            }
        }
    }
    assert!(bad.is_empty(), "use theme tokens instead:\n{}", bad.join("\n"));
}
