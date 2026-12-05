//! The look: a black canvas, graphite tone shifts instead of cards, 1px rules,
//! Atkinson Hyperlegible Next at three sizes, and color only in the chart.
//! Values carried over from the Tauri app's styles (Radix slate-dark and blue/red-dark,
//! the Atlas Card reference for the chapter fade and rules).

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, Vec2};
use std::sync::Arc;

/// Never true black: a graphite blue just above it.
pub const BG: Color32 = Color32::from_rgb(0x0c, 0x0e, 0x13);
/// Top of the lit "spot" fade, down to BG.
pub const SPOT: Color32 = Color32::from_rgb(0x17, 0x1a, 0x22);
pub const RULE: Color32 = Color32::from_rgb(0x24, 0x27, 0x30);
/// Raised surfaces: the toast.
pub const RAISED: Color32 = Color32::from_rgb(0x1e, 0x21, 0x2a);
/// Radix slate-dark 12 / 11 / 10.
/// Never true white either.
pub const TEXT: Color32 = Color32::from_rgb(0xed, 0xee, 0xf0);
pub const DIM: Color32 = Color32::from_rgb(0xb0, 0xb4, 0xba);
pub const FAINT: Color32 = Color32::from_rgb(0x77, 0x7b, 0x84);
/// Radix blue-dark 10 and red-dark 10: the chart's only color.
pub const CHART_WIN: Color32 = Color32::from_rgb(0x3b, 0x9e, 0xff);
pub const CHART_LOSE: Color32 = Color32::from_rgb(0xec, 0x5d, 0x5e);
pub const ON_LIGHT: Color32 = Color32::from_rgb(0x11, 0x11, 0x13);
pub const WARN: Color32 = Color32::from_rgb(0xff, 0xc5, 0x3d);

/// TEXT at `alpha`: the tone shifts and hover fills, never pure white.
pub fn wash(alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(TEXT.r(), TEXT.g(), TEXT.b(), (alpha * 255.0).round() as u8)
}
pub fn hairline() -> Stroke {
    Stroke::new(1.0, wash(0.12))
}

pub const GUTTER: f32 = 24.0;
/// Type scale: 16/24 body, 22/28 title, 48/52 display.
pub const M: f32 = 16.0;
pub const L: f32 = 22.0;
pub const XL: f32 = 48.0;

pub fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
}
pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, bold_family())
}

const REGULAR: &[u8] = include_bytes!("../assets/fonts/AtkinsonHyperlegibleNext-Regular.ttf");
const BOLD: &[u8] = include_bytes!("../assets/fonts/AtkinsonHyperlegibleNext-Bold.ttf");

/// Atkinson Hyperlegible Next (SIL OFL 1.1), regular and bold, with egui's
/// own fonts behind it for anything it lacks. Digits are tabular (frozen into
/// the character map), so counters keep their width.
pub fn fonts() -> FontDefinitions {
    let mut f = FontDefinitions::default();
    f.font_data.insert("atkinson".into(), Arc::new(FontData::from_static(REGULAR)));
    f.font_data.insert("atkinson-bold".into(), Arc::new(FontData::from_static(BOLD)));
    let fallbacks = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    f.families.entry(FontFamily::Proportional).or_default().insert(0, "atkinson".into());
    let mut b = vec!["atkinson-bold".to_string()];
    b.extend(fallbacks);
    f.families.insert(bold_family(), b);
    f
}

pub fn style(ctx: &egui::Context) {
    ctx.all_styles_mut(|s| {
        s.visuals = egui::Visuals::dark();
        let v = &mut s.visuals;
        v.panel_fill = BG;
        v.window_fill = BG;
        v.extreme_bg_color = wash(0.06);
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = wash(0.25);
        v.selection.stroke = Stroke::new(1.0, TEXT);
        v.text_cursor.stroke = Stroke::new(2.0, TEXT);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, RULE);
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = CornerRadius::same(14);
        }
        s.spacing.item_spacing = Vec2::new(8.0, 0.0);
        // egui's own button padding stays: fastframe's caption buttons are
        // 36 points wide only with it. Our buttons are drawn by hand.
        s.text_styles.insert(egui::TextStyle::Body, body(M));
        s.text_styles.insert(egui::TextStyle::Button, body(M));
        s.text_styles.insert(egui::TextStyle::Heading, bold(L));
        s.text_styles.insert(egui::TextStyle::Small, body(M));
        s.interaction.selectable_labels = false;
    });
}

pub fn rule(painter: &egui::Painter, y: f32, x0: f32, x1: f32) {
    painter.hline(x0..=x1, y + 0.5, Stroke::new(1.0, RULE));
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let c = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(c(a.r(), b.r()), c(a.g(), b.g()), c(a.b(), b.b()), c(a.a(), b.a()))
}
