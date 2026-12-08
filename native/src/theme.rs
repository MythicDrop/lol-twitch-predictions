//! The look: one card with a meter on a plain stage, in a palette picked in
//! Settings (Neutral graphite by default, Pastel, four built on one card colour
//! each, or Custom with the card and side colours picked).
//! Bahnschrift for words and condensed Bahnschrift for numbers; the card's
//! numbers and words in the font picked in Settings.

use egui::epaint::text::{FontTweak, VariationCoords};
use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Mesh, Pos2, Rect, Shape, Stroke, Vec2};
pub use core_bot::store::{Finish, Font, Shape as CardShape};
use std::cell::Cell;
use std::sync::Arc;

/// egui's own fills, under everything we paint: Neutral's stage.
pub const BG: Color32 = NEUTRAL.page[0];
pub const RULE: Color32 = Color32::from_rgb(0x26, 0x26, 0x32);
/// Raised surfaces: the toast.
pub const RAISED: Color32 = Color32::from_rgb(0x24, 0x24, 0x30);
pub const TEXT: Color32 = Color32::from_rgb(0xf7, 0xf7, 0xfa);
pub const DIM: Color32 = Color32::from_rgb(0xa4, 0xa4, 0xb4);
pub const FAINT: Color32 = Color32::from_rgb(0x6e, 0x6e, 0x7c);
/// The overlay's light while it's open.
/// Twitch's purple, from its brand guide, for anything about the Twitch sign-in.
pub const TWITCH: Color32 = Color32::from_rgb(0x91, 0x46, 0xff);
/// The Overlay pill's light while the overlay hides itself from the stream.
pub const WARN: Color32 = Color32::from_rgb(0xf5, 0xb1, 0x3d);
pub const LIVE: Color32 = Color32::from_rgb(0x45, 0xd4, 0x83);
pub const ON_LIGHT: Color32 = Color32::from_rgb(0x11, 0x11, 0x16);

/// Each side's colour: the fill, a lighter tint for its words, and a dark
/// one for words on the fill.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hue {
    pub fill: Color32,
    pub ink: Color32,
    pub on: Color32,
}

impl Hue {
    /// A side from one picked colour: its words lighter, its chip's words dark.
    pub fn of(rgb: [u8; 3]) -> Self {
        let fill = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
        // A chip's words: deep in its own colour, or pale on a dark fill.
        let on = if ink_on(fill) == TEXT { lerp_color(fill, Color32::WHITE, 0.85) } else { lerp_color(fill, Color32::BLACK, 0.82) };
        Self { fill, ink: lerp_color(fill, Color32::WHITE, 0.45), on }
    }
}

const fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}
const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied_const(r, g, b, (a * 255.0) as u8)
}

/// A palette: the stage, the card and its parts, and the two sides. Picked
/// in Settings; the window and the stream overlay both use it.
#[derive(Clone, Copy, PartialEq)]
pub struct Look {
    /// The window's background, top to bottom.
    pub page: [Color32; 2],
    /// The card, top to bottom, and its edge.
    pub card: [Color32; 2],
    pub rim: Color32,
    /// The emblems' rings, and a ring's edge when its side isn't lit.
    pub ring: Color32,
    pub ring_off: Color32,
    /// The card's pills and their edge.
    pub pill: Color32,
    pub pill_rim: Color32,
    /// Buttons and panels under the card.
    pub panel: Color32,
    pub dim: Color32,
    /// Unlit wedges of the meter, alternating.
    pub off: [Color32; 2],
    /// The lines between wedges, and the needle's outline.
    pub sep: Color32,
    pub hub: Color32,
    /// The side that isn't lit: its viewers.
    pub trail: Color32,
    /// Words on the card: white, or near black on a bright card.
    pub text: Color32,
    pub sides: [Hue; 2],
    /// The card's numbers and words.
    pub font: Font,
    /// The stream overlay's shape and finish.
    pub shape: CardShape,
    pub finish: Finish,
    /// The styles beyond Dial and Bar: a palette in place of their own
    /// colours, and a font in place of their own.
    pub style: Option<Swatch>,
    pub style_font: Option<Font>,
}

/// A palette as the styles beyond Dial and Bar use it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Swatch {
    /// The card, the chips on it, its words and its quiet words.
    pub card: Color32,
    pub alt: Color32,
    pub ink: Color32,
    pub dim: Color32,
    pub sides: [Hue; 2],
}

pub const NEUTRAL: Look = Look {
    page: [rgb(0x17181c), rgb(0x0e0f12)],
    card: [rgb(0x25262c), rgb(0x1a1b20)],
    rim: rgba(255, 255, 255, 0.10),
    ring: rgb(0x2a2b31),
    ring_off: rgba(255, 255, 255, 0.12),
    pill: rgb(0x2f3037),
    pill_rim: rgba(255, 255, 255, 0.12),
    panel: rgb(0x222328),
    dim: rgb(0x9a9ba6),
    off: [rgba(255, 255, 255, 0.07), rgba(255, 255, 255, 0.11)],
    sep: rgb(0x1d1e23),
    hub: rgb(0x2d2e35),
    trail: rgb(0x6b6c78),
    text: TEXT,
    sides: [
        Hue { fill: rgb(0x5496ff), ink: rgb(0xa9c9ff), on: rgb(0x0b1f42) },
        Hue { fill: rgb(0xec5454), ink: rgb(0xf5a8a8), on: rgb(0x420f0f) },
    ],
    font: Font::Classic,
    shape: CardShape::Dial,
    finish: Finish::Solid,
    style: None,
    style_font: None,
};

pub const PASTEL: Look = Look {
    page: [rgb(0x8f8ff2), rgb(0x7474dc)],
    card: [rgb(0x2e2c52), rgb(0x201f3a)],
    rim: rgba(196, 196, 255, 0.35),
    ring: rgb(0x34315e),
    ring_off: rgba(160, 158, 210, 0.25),
    pill: rgb(0x42407b),
    pill_rim: rgba(196, 196, 255, 0.40),
    panel: rgb(0x2e2c54),
    dim: rgb(0xbdbcf0),
    off: [rgba(150, 148, 200, 0.18), rgba(150, 148, 200, 0.32)],
    sep: rgb(0x26244a),
    hub: rgb(0x3b3972),
    trail: rgb(0x6c6a9c),
    text: TEXT,
    sides: [
        Hue { fill: rgb(0x7ef0c0), ink: rgb(0xa8f7d8), on: rgb(0x173d30) },
        Hue { fill: rgb(0xff8fc8), ink: rgb(0xffc2e2), on: rgb(0x4a1533) },
    ],
    font: Font::Classic,
    shape: CardShape::Dial,
    finish: Finish::Solid,
    style: None,
    style_font: None,
};

impl Look {
    /// The picked style in its own look. The window takes the same colours:
    /// a palette's, or the style's own around its card.
    pub fn of(c: &core_bot::store::Colors) -> Self {
        use core_bot::store::Palette;
        let s = c.look();
        let themed = c.shape.themed();
        let base = Look::palette(s.palette, s);
        let style = (s.palette != Palette::Signature).then_some(Swatch { card: base.card[0], alt: base.pill, ink: base.text, dim: base.dim, sides: base.sides });
        let base = if themed || style.is_some() {
            base
        } else {
            let (card, _, sides) = crate::board::signature(c.shape);
            let rgb = |c: Color32| [c.r(), c.g(), c.b()];
            // Some styles give both sides one colour; the window still
            // tells them apart.
            let sides = if sides[0] == sides[1] { NEUTRAL.sides } else { sides.map(|x| Hue::of(rgb(x))) };
            Look::around(rgb(card), sides)
        };
        let font = s.font.unwrap_or(if themed { Font::Classic } else { crate::board::own_font(c.shape) });
        let finish = if themed { s.finish } else { Finish::Solid };
        Look { font, shape: c.shape, finish, style, style_font: s.font, ..base }
    }

    /// One palette's colours; Signature (a style's own) reads as Neutral here.
    fn palette(palette: core_bot::store::Palette, c: &core_bot::store::StyleLook) -> Self {
        use core_bot::store::Palette;
        // Colours from Radix Colors' dark scales (github.com/radix-ui/colors,
        // src/dark.ts). A dark card keeps the window in its own colour, only
        // a little darker: deep enough that DIM and FAINT words on it read.
        let hue = |x: u32| Hue::of([(x >> 16) as u8, (x >> 8) as u8, x as u8]);
        let sweet = |card: u32, a: u32, b: u32| {
            let c = rgb(card);
            let l = Look::around([c.r(), c.g(), c.b()], [hue(a), hue(b)]);
            if l.text == TEXT { Look { page: [lerp_color(c, Color32::BLACK, 0.15), lerp_color(c, Color32::BLACK, 0.45)], ..l } } else { l }
        };
        match palette {
            Palette::Neutral | Palette::Signature => NEUTRAL,
            Palette::Pastel => PASTEL,
            // pink 3; sky 11, pink 11
            Palette::Bubblegum => sweet(0x37172f, 0x75c7f0, 0xff8dcc),
            // gray 3; gray 12, gray 10
            Palette::Monochrome => sweet(0x222222, 0xeeeeee, 0x7b7b7b),
            // red 9, black words on it; gray 12, gray 1
            Palette::Redline => sweet(0xe5484d, 0xeeeeee, 0x111111),
            // blue 5; orange 11, pink 11 (yellow on blue mixes to olive in the dim wedges)
            Palette::Navy => sweet(0x004074, 0xffa057, 0xff8dcc),
            Palette::Custom => Look::around(c.card, [Hue::of(c.custom[0]), Hue::of(c.custom[1])]),
        }
    }

    /// The look for a card inside the app's window: always the dial, which
    /// fits its narrow column; the overlay's shape is for the stream.
    pub fn in_window(&self) -> Look {
        Look { shape: CardShape::Dial, ..*self }
    }

    /// The card's font at `size`.
    pub fn card_font(&self, size: f32) -> FontId {
        card_font(self.font, size)
    }

    /// A whole look from one card colour. Its words are white or near black,
    /// whichever stands out more on it, and the dim words lean the same way.
    /// The window stays dark around a bright card, so its words stay white.
    pub fn around(card: [u8; 3], sides: [Hue; 2]) -> Self {
        let base = Color32::from_rgb(card[0], card[1], card[2]);
        let dark = |t| lerp_color(base, Color32::BLACK, t);
        let light = |t| lerp_color(base, Color32::WHITE, t);
        let text = ink_on(base);
        let bright = text != TEXT;
        Look {
            page: if bright { [dark(0.62), dark(0.80)] } else { [dark(0.38), dark(0.62)] },
            card: [base, dark(if bright { 0.10 } else { 0.30 })],
            ring: light(0.023),
            pill: light(0.046),
            panel: if bright { dark(0.55) } else { dark(0.08) },
            dim: lerp_color(base, text, if bright { 0.80 } else { 0.55 }),
            sep: dark(0.22),
            hub: light(0.037),
            trail: lerp_color(base, text, if bright { 0.55 } else { 0.30 }),
            text,
            sides,
            ..NEUTRAL
        }
    }
}

/// WCAG 2 contrast ratio between two colours (w3.org/TR/WCAG21, "contrast ratio").
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let lum = |c: Color32| {
        let ch = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// White words, or near-black ones where they stand out more.
pub fn ink_on(bg: Color32) -> Color32 {
    if contrast(TEXT, bg) >= contrast(ON_LIGHT, bg) { TEXT } else { ON_LIGHT }
}

/// The window's words: white with its two quieter greys on a dark window,
/// near black on a light one (Pastel's). Each grey moves toward the words'
/// colour only as far as it takes to read on every colour of `bg`, by WCAG 2
/// contrast (w3.org/TR/WCAG21): 4.5:1 for dim, 3:1 for faint. Where they
/// already read, they stay exactly as they are.
#[derive(Clone, Copy)]
pub struct Words {
    pub text: Color32,
    pub dim: Color32,
    pub faint: Color32,
}

impl Words {
    pub fn on(bg: &[Color32]) -> Self {
        let worst = |c: Color32| bg.iter().map(|&b| contrast(c, b)).fold(f32::MAX, f32::min);
        let text = if worst(TEXT) >= worst(ON_LIGHT) { TEXT } else { ON_LIGHT };
        let (dim, faint) = if text == TEXT { (DIM, FAINT) } else { (lerp_color(bg[0], text, 0.55), lerp_color(bg[0], text, 0.4)) };
        let reach = |from: Color32, min: f32| (0..=20).map(|i| lerp_color(from, text, i as f32 / 20.0)).find(|&c| worst(c) >= min).unwrap_or(text);
        Words { text, dim: reach(dim, 4.5), faint: reach(faint, 3.0) }
    }
}

thread_local! {
    static WORDS: Cell<Words> = const { Cell::new(Words { text: TEXT, dim: DIM, faint: FAINT }) };
}

/// The words' colours for what's being painted now.
pub fn words() -> Words {
    WORDS.with(Cell::get)
}

/// Puts back the words that were in use before `words_on`.
pub struct WordsOn(Words);

impl Drop for WordsOn {
    fn drop(&mut self) {
        WORDS.with(|w| w.set(self.0));
    }
}

/// Words that read on `bg` until the returned guard drops: the window's
/// colours, or a panel's inside the window.
#[must_use]
pub fn words_on(bg: &[Color32]) -> WordsOn {
    let before = words();
    WORDS.with(|w| w.set(Words::on(bg)));
    WordsOn(before)
}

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

/// A font from Windows' own Fonts folder. Read, never bundled: Microsoft's
/// licence doesn't allow redistributing these.
pub fn system_font(file: &str) -> Option<Vec<u8>> {
    let windir = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
    std::fs::read(std::path::Path::new(&windir).join("Fonts").join(file)).ok()
}

pub fn emoji_family() -> FontFamily {
    FontFamily::Name("emoji".into())
}
/// Windows' colour emoji, for the icons a streamer picks.
pub fn emoji(size: f32) -> FontId {
    FontId::new(size, emoji_family())
}

/// The card fonts bundled with the app, all under the SIL Open Font License
/// (licences in assets/fonts): Fredoka (github.com/hafontia/Fredoka-One),
/// Lilita One, Bungee (github.com/djrrb/Bungee), Unbounded
/// (github.com/googlefonts/unbounded, ExtraBold, cut to Latin) and Chakra
/// Petch Bold, from github.com/google/fonts.
const FREDOKA: &[u8] = include_bytes!("../assets/fonts/Fredoka.ttf");
const LILITA: &[u8] = include_bytes!("../assets/fonts/LilitaOne.ttf");
const BUNGEE: &[u8] = include_bytes!("../assets/fonts/Bungee.ttf");
const UNBOUNDED: &[u8] = include_bytes!("../assets/fonts/Unbounded-ExtraBold.ttf");
const CHAKRA: &[u8] = include_bytes!("../assets/fonts/ChakraPetch-Bold.ttf");

/// The card's font family: Classic is the window's condensed display face.
pub fn card_family(font: Font) -> FontFamily {
    match font {
        Font::Classic => display_family(),
        Font::Bubbly => FontFamily::Name("card-bubbly".into()),
        Font::Chunky => FontFamily::Name("card-chunky".into()),
        Font::Arcade => FontFamily::Name("card-arcade".into()),
        Font::Wide => FontFamily::Name("card-wide".into()),
        Font::Esports => FontFamily::Name("card-esports".into()),
    }
}

pub fn card_font(font: Font, size: f32) -> FontId {
    FontId::new(size, card_family(font))
}

/// Bahnschrift (Windows 10 1709 and later) at three instances of its weight
/// (300-700) and width (75-100) axes, then Segoe UI Emoji for colour emoji
/// (egui draws its COLR glyphs in colour), then egui's own fonts for anything
/// else. Without them, egui's fonts draw everything.
pub fn fonts() -> FontDefinitions {
    let mut f = FontDefinitions::default();
    let fallbacks = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let emoji = system_font("seguiemj.ttf");
    if let Some(bytes) = emoji {
        f.font_data.insert("segoe-emoji".into(), Arc::new(FontData::from_owned(bytes)));
    }
    let has_emoji = f.font_data.contains_key("segoe-emoji");
    let with = |key: Option<&str>| {
        key.map(str::to_string)
            .into_iter()
            .chain(has_emoji.then(|| "segoe-emoji".to_string()))
            .chain(fallbacks.iter().cloned())
            .collect::<Vec<_>>()
    };
    let found = system_font("bahnschrift.ttf");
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
    f.families.insert(emoji_family(), with(None));
    // Fredoka is variable (wght 300-700, wdth 75-125): Medium, at its normal width.
    let medium = FontTweak { coords: VariationCoords::new([("wght", 500.0), ("wdth", 100.0)]), ..Default::default() };
    for (font, key, data) in [
        (Font::Bubbly, "fredoka", FontData::from_static(FREDOKA).tweak(medium)),
        (Font::Chunky, "lilita", FontData::from_static(LILITA)),
        (Font::Arcade, "bungee", FontData::from_static(BUNGEE)),
        (Font::Wide, "unbounded", FontData::from_static(UNBOUNDED)),
        (Font::Esports, "chakra", FontData::from_static(CHAKRA)),
    ] {
        f.font_data.insert(key.into(), Arc::new(data));
        f.families.insert(card_family(font), with(Some(key)));
    }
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

/// Where a line of `font` goes so its capitals sit centred on `y`: the top
/// of the galley. A line's own height includes room for descenders (g, y),
/// so centring on it leaves capitals and digits sitting high.
pub fn cap_top(painter: &egui::Painter, font: &FontId, y: f32) -> f32 {
    let h = painter.layout_no_wrap("H".into(), font.clone(), TEXT);
    y - if h.mesh_bounds.is_positive() { h.mesh_bounds.center().y } else { h.size().y / 2.0 }
}

/// Where a galley goes so its ink, not its advance box, is centred on `x`.
pub fn ink_left(galley: &egui::Galley, x: f32) -> f32 {
    x - if galley.mesh_bounds.is_positive() { galley.mesh_bounds.center().x } else { galley.size().x / 2.0 }
}

/// `Painter::text`, with vertical centres on the capitals and horizontal
/// centres on the ink.
pub fn text(painter: &egui::Painter, pos: Pos2, align: egui::Align2, text: impl ToString, font: FontId, color: Color32) -> Rect {
    let g = painter.layout_no_wrap(text.to_string(), font.clone(), color);
    let x = match align.x() {
        egui::Align::Min => pos.x,
        egui::Align::Center => ink_left(&g, pos.x),
        egui::Align::Max => pos.x - g.size().x,
    };
    let y = match align.y() {
        egui::Align::Min => pos.y,
        egui::Align::Center => cap_top(painter, &font, pos.y),
        egui::Align::Max => pos.y - g.size().y,
    };
    let rect = Rect::from_min_size(Pos2::new(x, y), g.size());
    painter.galley(rect.min, g, color);
    rect
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_bot::store::{Colors, Palette};

    #[test]
    fn window_words_read_on_every_palette() {
        for palette in [Palette::Neutral, Palette::Pastel, Palette::Bubblegum, Palette::Monochrome, Palette::Redline, Palette::Navy] {
            let look = Look::of(&Colors::with(core_bot::store::Shape::Dial, core_bot::store::StyleLook { palette, ..core_bot::store::StyleLook::default() }));
            let w = Words::on(&look.page);
            for b in look.page {
                assert!(contrast(w.text, b) >= 4.5, "{palette:?} text");
                assert!(contrast(w.dim, b) >= 4.5, "{palette:?} dim");
                assert!(contrast(w.faint, b) >= 3.0, "{palette:?} faint");
            }
        }
    }

    #[test]
    fn neutral_keeps_its_words() {
        let w = Words::on(&NEUTRAL.page);
        assert!(w.text == TEXT && w.dim == DIM && w.faint == FAINT);
    }
}
