//! The look: the Scoreboard. A dark stage, one lit card, each side's colour
//! glowing from its corner (after Apple Sports' game card), Bahnschrift for
//! words and condensed Bahnschrift for numbers.

use egui::epaint::text::{FontTweak, VariationCoords};
use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Mesh, Pos2, Rect, Shape, Stroke, Vec2};
use std::sync::Arc;

/// The stage: a dark blue-violet fading down to near black.
pub const BG: Color32 = Color32::from_rgb(0x10, 0x10, 0x18);
pub const BG_LOW: Color32 = Color32::from_rgb(0x08, 0x08, 0x0c);
/// The card, top to bottom.
pub const CARD_TOP: Color32 = Color32::from_rgb(0x1b, 0x1b, 0x25);
pub const CARD_LOW: Color32 = Color32::from_rgb(0x11, 0x11, 0x17);
pub const RULE: Color32 = Color32::from_rgb(0x26, 0x26, 0x32);
/// Raised surfaces: the toast.
pub const RAISED: Color32 = Color32::from_rgb(0x24, 0x24, 0x30);
pub const TEXT: Color32 = Color32::from_rgb(0xf7, 0xf7, 0xfa);
pub const DIM: Color32 = Color32::from_rgb(0xa4, 0xa4, 0xb4);
pub const FAINT: Color32 = Color32::from_rgb(0x6e, 0x6e, 0x7c);
/// The side that trails or lost: its number recedes.
pub const TRAIL: Color32 = Color32::from_rgb(0x55, 0x55, 0x66);
pub const ON_LIGHT: Color32 = Color32::from_rgb(0x11, 0x11, 0x16);

/// Each side's colour: the glow, and a lighter tint for its words.
#[derive(Clone, Copy)]
pub struct Hue {
    pub glow: Color32,
    pub ink: Color32,
}
/// Win: gold. Lose: violet. Yes: green. No: red.
pub const GOLD: Hue = Hue { glow: Color32::from_rgb(0xff, 0xb8, 0x1c), ink: Color32::from_rgb(0xff, 0xd2, 0x7a) };
pub const VIOLET: Hue = Hue { glow: Color32::from_rgb(0x8b, 0x5c, 0xf6), ink: Color32::from_rgb(0xc4, 0xb0, 0xff) };
pub const GREEN: Hue = Hue { glow: Color32::from_rgb(0x34, 0xd3, 0x99), ink: Color32::from_rgb(0x8e, 0xf0, 0xc8) };
pub const RED: Hue = Hue { glow: Color32::from_rgb(0xf4, 0x3f, 0x5e), ink: Color32::from_rgb(0xff, 0x9a, 0xae) };

/// TEXT at `alpha`: glass fills and hovers.
pub fn wash(alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(TEXT.r(), TEXT.g(), TEXT.b(), (alpha * 255.0).round() as u8)
}

pub const GUTTER: f32 = 16.0;
/// Type scale: 16 words, 22 titles, 48 numbers (the card scales its own).
pub const M: f32 = 16.0;
pub const L: f32 = 22.0;
pub const XL: f32 = 48.0;

pub fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
}
pub fn display_family() -> FontFamily {
    FontFamily::Name("display".into())
}
pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, bold_family())
}
/// Condensed bold, for the scoreboard's numbers and words.
pub fn display(size: f32) -> FontId {
    FontId::new(size, display_family())
}

/// Bahnschrift ships with Windows 10 (1709) and later. It's read from the
/// system, not bundled: Microsoft's licence doesn't allow redistributing it.
fn bahnschrift() -> Option<Vec<u8>> {
    let windir = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
    std::fs::read(std::path::Path::new(&windir).join("Fonts").join("bahnschrift.ttf")).ok()
}

/// Bahnschrift at three instances of its weight (300-700) and width (75-100)
/// axes, with egui's own fonts behind it for anything it lacks. Without it,
/// egui's fonts draw everything.
pub fn fonts() -> FontDefinitions {
    let mut f = FontDefinitions::default();
    let fallbacks = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let with = |key: Option<&str>| key.map(str::to_string).into_iter().chain(fallbacks.iter().cloned()).collect::<Vec<_>>();
    let found = bahnschrift();
    if let Some(bytes) = &found {
        let at = |wght: f32, wdth: f32| {
            let tweak = FontTweak { coords: VariationCoords::new([("wght", wght), ("wdth", wdth)]), ..Default::default() };
            Arc::new(FontData::from_owned(bytes.clone()).tweak(tweak))
        };
        f.font_data.insert("bahn".into(), at(400.0, 100.0));
        f.font_data.insert("bahn-bold".into(), at(600.0, 100.0));
        f.font_data.insert("bahn-display".into(), at(700.0, 75.0));
    }
    let key = |k: &'static str| found.as_ref().map(|_| k);
    f.families.insert(FontFamily::Proportional, with(key("bahn")));
    f.families.insert(bold_family(), with(key("bahn-bold")));
    f.families.insert(display_family(), with(key("bahn-display")));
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
            w.corner_radius = CornerRadius::same(16);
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

/// A rectangle filled top to bottom.
pub fn vertical(rect: Rect, top: Color32, bottom: Color32) -> Shape {
    let mut m = Mesh::default();
    for (p, c) in [(rect.left_top(), top), (rect.right_top(), top), (rect.right_bottom(), bottom), (rect.left_bottom(), bottom)] {
        m.colored_vertex(p, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    Shape::mesh(m)
}

/// A glass pill: a soft light fill brighter at the top, and a lit top edge.
pub fn glass(painter: &egui::Painter, rect: Rect, strength: f32) {
    let r = CornerRadius::same((rect.height() / 2.0).min(255.0) as u8);
    painter.rect_filled(rect, r, wash(0.07 * strength));
    let top = Rect::from_min_max(rect.min, Pos2::new(rect.right(), rect.center().y));
    painter.with_clip_rect(top.intersect(painter.clip_rect())).rect_filled(rect, r, wash(0.05 * strength));
    painter.rect_stroke(rect, r, Stroke::new(1.0, wash(0.08 * strength)), egui::StrokeKind::Inside);
}
