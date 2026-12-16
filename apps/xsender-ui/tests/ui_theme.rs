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
/// Disabled text: WCAG exempts it, the plan asks for 3:1 so the reason a
/// control is off can still be read.
const DISABLED: f64 = 3.0;

/// `fg` drawn at `alpha` over `bg` (what `gamma_multiply` and egui's
/// disabled fade do to a colour on screen).
fn over(fg: Color32, alpha: f32, bg: Color32) -> Color32 {
    let mix = |f: u8, b: u8| (f as f32 * alpha + b as f32 * (1.0 - alpha)).round() as u8;
    Color32::from_rgb(mix(fg.r(), bg.r()), mix(fg.g(), bg.g()), mix(fg.b(), bg.b()))
}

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
    // Warn titles and reason lines inside insets (the rotary prompt).
    add("warn on field", t.warn, t.field, TEXT);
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
    // "Stop now" sits on the top bar in both themes.
    add("danger outline on bar", t.err, t.bar, TEXT);
    add("err on bar", t.err, t.bar, TEXT);
    // Key chords under the safety buttons' labels, at full colour.
    add("chord on danger_fill", t.on_danger, t.danger_fill, TEXT);
    add("chord on warn_fill", t.on_warn, t.warn_fill, TEXT);
    add("chord on ok_fill", t.on_ok, t.ok_fill, TEXT);
    // The current G-code line number on its highlighted row.
    add("current line number on accent_soft", t.text, t.accent_soft, TEXT);
    // A long jog step (10, 50) keeps its warn label at rest (the framed
    // chip's header fill), on hover and selected (VD-03, VD-09).
    add("long step warn on header", t.warn, t.header, TEXT);
    add("long step warn on hover", t.warn, t.hover, TEXT);
    add("long step warn on accent_soft", t.warn, t.accent_soft, TEXT);
    // Delete… in a macro's menu: a danger outline on the menu's panel fill,
    // which keeps no hover fill (VD-02).
    add("Delete… danger outline in a menu", t.err, t.panel, TEXT);
    // Badges and chips: `text` on the tone tint, on every surface they sit on.
    for (bg_name, bg) in [("panel", t.panel), ("bar", t.bar), ("field", t.field), ("header", t.header)] {
        for (tone_name, c) in [("dim", t.dim), ("accent", t.accent), ("ok", t.ok), ("warn", t.warn), ("err", t.err)] {
            let tint = over(c, xsender_ui::ui_kit::BADGE_TINT, bg);
            add(&format!("badge text on {tone_name} tint over {bg_name}"), t.text, tint, TEXT);
            add(&format!("badge edge {tone_name} over {bg_name}"), over(c, xsender_ui::ui_kit::BADGE_EDGE, bg), bg, 1.0);
        }
        // Disabled: the kit's dim label, and egui's faded widgets.
        add(&format!("disabled label on {bg_name}"), t.dim, bg, DISABLED);
        add(&format!("faded text on {bg_name}"), over(t.text, theme::DISABLED_ALPHA, bg), bg, DISABLED);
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
        // "View is off (lightweight mode)" and "Reading the program…" (VD-08).
        add(&format!("view note on {bg_name}"), xsender_ui::viewport::note_color(t), bg, TEXT);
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
    // UI plan 2026-12-16 E7: "Shop floor neutral borders softer than Hold
    // and Stop" – no longer the text colour; the edge is thicker instead.
    assert_eq!(theme::DARK_SHOP_FLOOR.control_border, DARK.control_border);
    assert_eq!(theme::LIGHT_SHOP_FLOOR.control_border, LIGHT.control_border);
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
        // Pressed is the pressed fill only; the focus ring is the global
        // one in `ui_kit::a11y` (its width is `focus_stroke`, checked above).
        assert_eq!(w.active.bg_stroke, egui::Stroke::new(1.0, t.control_border), "no ring on press");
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
        // UI plan 2026-12-16 E7: "Shop floor neutral borders softer than
        // Hold and Stop" – the desk edge colour, thicker (1.5 px).
        assert_eq!(theme::T.control_border, t.control_border, "Shop floor edges in the control edge colour");
        assert_eq!(s.spacing.interact_size.y, 40.0);
        assert_eq!(s.visuals.widgets.inactive.bg_stroke, egui::Stroke::new(1.5, t.control_border));
        assert_eq!(s.visuals.widgets.active.bg_stroke, egui::Stroke::new(1.5, t.control_border), "no ring on press");
        assert_eq!(layout::current().focus_stroke, 3.0, "3 px focus ring");
        assert_eq!(solid(Tone::Neutral).2, egui::Stroke::new(1.5, t.control_border));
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

/// The top-level arguments of the call whose `(` is at `open` in `line`
/// (or what is on this line of them).
fn call_args(line: &str, open: usize) -> Vec<String> {
    let mut depth = 0;
    let mut args = vec![String::new()];
    for c in line[open..].chars() {
        match c {
            '(' | '[' | '{' => {
                depth += 1;
                if depth == 1 {
                    continue;
                }
            }
            ')' | ']' | '}' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            ',' if depth == 1 => {
                args.push(String::new());
                continue;
            }
            _ => {}
        }
        args.last_mut().unwrap().push(c);
    }
    args.into_iter().map(|a| a.trim().to_string()).collect()
}

/// A bare number other than zero ("8.0", "-4.0", "3"): a size that should be
/// a token or a named constant.
fn literal_size(arg: &str) -> bool {
    let a = arg.trim_start_matches('-');
    a.starts_with(|c: char| c.is_ascii_digit()) && a.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '_').parse::<f64>().is_ok_and(|v| v != 0.0)
}

/// Spacing, margin, radius and size literals on one source line: the
/// spacing scale (`space`), `radius`, `layout::Metrics` or a named constant
/// say what a value is for; a bare number does not. Lines that declare a
/// constant are its definition and pass.
fn spacing_literals(line: &str) -> Vec<&'static str> {
    let code = line.split("//").next().unwrap_or("");
    let t = code.trim_start();
    if t.starts_with("const ") || t.starts_with("pub const ") || t.starts_with("pub(super) const ") || t.starts_with("pub(crate) const ") {
        return vec![];
    }
    let mut bad = vec![];
    for (pat, what) in [("add_space(", "add_space"), ("corner_radius(", "corner_radius"), ("vec2(", "vec2"), ("Vec2::new(", "Vec2::new")] {
        for (i, _) in code.match_indices(pat) {
            // `vec2(` inside a longer name (`my_vec2(`) is not the call.
            if pat == "vec2(" && code[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                continue;
            }
            if call_args(code, i + pat.len() - 1).iter().any(|a| literal_size(a)) {
                bad.push(what);
            }
        }
    }
    for (i, _) in code.match_indices("Margin::") {
        if let Some(open) = code[i..].find('(').map(|o| i + o)
            && call_args(code, open).iter().any(|a| literal_size(a))
        {
            bad.push("Margin");
        }
    }
    bad
}

#[test]
fn the_literal_scan_finds_what_it_should() {
    for bad in ["ui.add_space(8.0);", "Margin::symmetric(10, 6)", "Margin::symmetric(space::S as i8, 3)", ".corner_radius(6)", "vec2(0.0, 26.0)", "egui::vec2(-2.0, 3.0)", "vec2(r.width(), 40.0)"] {
        assert!(!spacing_literals(bad).is_empty(), "{bad}");
    }
    for ok in ["ui.add_space(space::S);", "vec2(0.0, h)", "Margin::same(space::L as i8)", "const ALLOW: Vec2 = vec2(110.0, 36.0);", "egui::Vec2::ZERO", "my_vec2(3.0)", "x // vec2(3.0, 1.0)"] {
        assert!(spacing_literals(ok).is_empty(), "{ok}");
    }
}

/// Every `.rs` file under `src/` for which `keep` holds, with each line
/// before its test module, as (path relative to `src/`, line number,
/// line).
fn source_lines(keep: impl Fn(&std::path::Path) -> bool) -> Vec<(String, usize, String)> {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![];
    let mut dirs = vec![src.clone()];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") && keep(p.strip_prefix(&src).unwrap()) {
                files.push(p);
            }
        }
    }
    assert!(files.len() > 10, "found the sources: {files:?}");
    let mut out = vec![];
    for f in files {
        let name = f.strip_prefix(&src).unwrap().display().to_string();
        for (n, line) in std::fs::read_to_string(&f).unwrap().lines().enumerate() {
            if line.trim_start().starts_with("#[cfg(test)]") {
                break;
            }
            out.push((name.clone(), n + 1, line.to_string()));
        }
    }
    out
}

/// Lines in `src/` (outside `theme.rs`) that name a raw colour, a literal
/// text size, or a literal spacing, margin, radius or size; those belong in
/// the theme tokens (or a named constant). Test modules are skipped.
#[test]
fn colours_and_text_sizes_come_from_the_theme() {
    let mut bad = vec![];
    for (f, n, line) in source_lines(|p| p.file_name().is_some_and(|n| n != "theme.rs")) {
        let literal_size = line.match_indices(".size(").any(|(i, m)| line[i + m.len()..].starts_with(|c: char| c.is_ascii_digit()));
        let spacing = spacing_literals(&line);
        if literal_size || !spacing.is_empty() || line.contains("from_gray") || line.contains("from_rgb") {
            bad.push(format!("{f}:{n}: {spacing:?} {}", line.trim()));
        }
    }
    assert!(bad.is_empty(), "use theme tokens or a named constant instead:\n{}", bad.join("\n"));
}

/// What `kit_bypass` flags on one source line, if anything: a selectable or
/// selected egui button (no check mark, plan 1.7), a disabled egui button
/// (egui's fade, not the kit's disabled look), tone-coloured text on a
/// neutral egui button (below 4.5:1 on its fill and hover, VD-02), or small
/// monospace that ends up in the sans font (VD-05).
fn kit_bypass(line: &str) -> Option<&'static str> {
    let code = line.split("//").next().unwrap_or("");
    let raw_button = code.contains("Button::new(") || code.contains(".button(");
    if code.contains("Button::selectable(") || code.contains(".selected(") || code.contains("selectable_label(") || code.contains("selectable_value(") {
        return Some("a selectable egui button: use ui_kit::choice, choice_btn, step_choice or menu_option");
    }
    if code.contains("add_enabled(") && code.contains("Button") {
        return Some("a disabled egui button: use ui_kit::btn_sm, btn_h, btn_sized or menu_item");
    }
    if raw_button && ["T.err", "T.warn", "T.ok"].iter().any(|t| code.contains(&format!(".color({t})"))) {
        return Some("tone-coloured text on a neutral button: use ui_kit::tone_btn");
    }
    if code.contains(".monospace().small()") || code.contains(".small().monospace()") || code.contains(".monospace().text_style(egui::TextStyle::Small)") {
        return Some("small monospace ends up in the sans font: use .text_style(ty::mono_small())");
    }
    None
}

#[test]
fn the_kit_scan_finds_what_it_should() {
    for bad in [
        "ui.add(egui::Button::selectable(on, text))",
        "egui::Button::new(\"CW\").selected(a.spindle_cw)",
        "if ui.selectable_label(x, \"A\").clicked() {",
        "ui.selectable_value(&mut v, 1, \"One\");",
        "let r = ui.add_enabled(ok, egui::Button::new(\"Save\"));",
        "if ui.button(RichText::new(\"Delete…\").color(T.err)).clicked() {",
        "RichText::new(t).monospace().small()",
        "RichText::new(v).small().monospace()",
    ] {
        assert!(kit_bypass(bad).is_some(), "{bad}");
    }
    for ok in ["ui_kit::choice(ui, on, \"Fine\")", "ui.add_enabled_ui(ok, |ui| ui_kit::segmented(ui, &mut v, &opts))", "ui.label(RichText::new(t).color(T.err))", "RichText::new(t).text_style(ty::mono_small())", "// egui::Button::selectable(on, text)"] {
        assert!(kit_bypass(ok).is_none(), "{ok}");
    }
}

/// App code draws its buttons through `ui_kit` (VD-03): selected items with
/// the check mark, disabled ones with the kit's look, tone text only on tone
/// buttons. The kit itself (`ui_kit/`) is where egui's buttons are wrapped.
#[test]
fn app_controls_go_through_the_kit() {
    let mut bad = vec![];
    for (f, n, line) in source_lines(|p| !p.starts_with("ui_kit")) {
        if let Some(why) = kit_bypass(&line) {
            bad.push(format!("{f}:{n}: {why}\n    {}", line.trim()));
        }
    }
    assert!(bad.is_empty(), "controls that skip ui_kit:\n{}", bad.join("\n"));
}
