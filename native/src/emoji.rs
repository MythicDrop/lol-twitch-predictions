//! Colour emoji as pictures: Twemoji 17.0.3 (graphics CC BY 4.0, see
//! `assets/emoji/LICENSE-GRAPHICS.txt`), drawn from their SVGs by
//! egui_extras. Each one also comes greyed out, for the side that lost.
//!
//! Some default icons, and every icon the streamer picks, are Windows' own
//! colour emoji instead (Segoe UI Emoji, read from the PC, see `theme.rs`).

use egui::load::Bytes;
use core_bot::store::Icons;
use egui::{Color32, ImageSource, Rect, Ui};
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Emoji {
    Trophy,
    Skull,
    Swords,
    Headstone,
    Game,
    Gear,
    Tv,
}

const ALL: [(Emoji, &str, &[u8]); 7] = [
    (Emoji::Trophy, "trophy", include_bytes!("../assets/emoji/trophy.svg")),
    (Emoji::Skull, "skull", include_bytes!("../assets/emoji/skull.svg")),
    (Emoji::Swords, "swords", include_bytes!("../assets/emoji/swords.svg")),
    (Emoji::Headstone, "headstone", include_bytes!("../assets/emoji/headstone.svg")),
    (Emoji::Game, "game", include_bytes!("../assets/emoji/game.svg")),
    (Emoji::Gear, "gear", include_bytes!("../assets/emoji/gear.svg")),
    (Emoji::Tv, "tv", include_bytes!("../assets/emoji/tv.svg")),
];

/// Grey copies of the SVGs, made once.
fn greys() -> &'static [Arc<[u8]>] {
    static GREYS: OnceLock<Vec<Arc<[u8]>>> = OnceLock::new();
    GREYS.get_or_init(|| ALL.iter().map(|(_, _, svg)| Arc::from(grey_svg(&String::from_utf8_lossy(svg)).into_bytes())).collect())
}

/// Every `#rgb` / `#rrggbb` colour turned to its luminance, darkened.
fn grey_svg(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(i) = rest.find('#') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        let len = tail.chars().take_while(|c| c.is_ascii_hexdigit()).count();
        let rgb = match len {
            3 => Some(tail[..3].chars().map(|c| c.to_digit(16).unwrap_or(0) as f32 * 17.0).collect::<Vec<_>>()),
            6 => Some((0..3).map(|k| u8::from_str_radix(&tail[k * 2..k * 2 + 2], 16).unwrap_or(0) as f32).collect()),
            _ => None,
        };
        match rgb {
            Some(c) => {
                let l = ((0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]) * 0.55).round() as u8;
                out.push_str(&format!("#{l:02x}{l:02x}{l:02x}"));
                rest = &tail[len..];
            }
            None => {
                out.push('#');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

/// A place an icon goes that the streamer can change in Settings, to any
/// emoji from the Windows emoji panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Win,
    Lose,
    Yes,
    No,
    Kills,
    Deaths,
    Points,
}

impl Slot {
    /// In the order of `Icons::all_mut`.
    pub const ALL: [Slot; 7] = [Slot::Win, Slot::Lose, Slot::Yes, Slot::No, Slot::Kills, Slot::Deaths, Slot::Points];

    /// Draws the icon shown when the streamer hasn't picked one: a Twemoji
    /// picture for some, Windows' own emoji for the rest.
    pub fn paint_default(self, ui: &Ui, center: egui::Pos2, size: f32, grey: bool) {
        let picture = |e: Emoji| e.paint_at(ui, center, size, grey);
        let windows = |text: &str| paint_text(ui, text, center, size, grey);
        match self {
            Slot::Win => picture(Emoji::Trophy),
            Slot::Lose => picture(Emoji::Skull),
            Slot::Kills => picture(Emoji::Swords),
            Slot::Deaths => picture(Emoji::Headstone),
            Slot::Yes => windows("✅"),
            Slot::No => windows("❌"),
            Slot::Points => windows("🪙"),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Slot::Win => "Win",
            Slot::Lose => "Lose",
            Slot::Yes => "Yes",
            Slot::No => "No",
            Slot::Kills => "Kills",
            Slot::Deaths => "Deaths",
            Slot::Points => "Points",
        }
    }

    /// The streamer's pick, or "" for the default.
    pub fn custom(self, icons: &Icons) -> &str {
        match self {
            Slot::Win => &icons.win,
            Slot::Lose => &icons.lose,
            Slot::Yes => &icons.yes,
            Slot::No => &icons.no,
            Slot::Kills => &icons.kills,
            Slot::Deaths => &icons.deaths,
            Slot::Points => &icons.points,
        }
    }

    /// Draws the streamer's emoji if they picked one, else the default.
    /// Unlit ones are see-through, so they recede.
    pub fn paint_at(self, ui: &Ui, icons: &Icons, center: egui::Pos2, size: f32, grey: bool) {
        match self.custom(icons) {
            "" => self.paint_default(ui, center, size, grey),
            text => paint_text(ui, text, center, size, grey),
        }
    }
}

/// Points handed back to chat: Windows' money with wings.
pub const REFUND: &str = "💸";

/// Emoji text, its ink centred on `center` and about `size` tall. Colour
/// glyphs keep their colours; the text colour's alpha still fades them.
pub fn paint_text(ui: &Ui, text: &str, center: egui::Pos2, size: f32, grey: bool) {
    let color = Color32::from_white_alpha(if grey { 110 } else { 255 });
    let g = ui.painter().layout_no_wrap(text.to_owned(), crate::theme::emoji(size * 0.86), color);
    let ink = if g.mesh_bounds.is_positive() { g.mesh_bounds } else { Rect::from_min_size(egui::Pos2::ZERO, g.size()) };
    // Shrink anything wider than the square, like a long sequence or a word.
    if ink.width() > size * 1.15 {
        let g2 = ui.painter().layout_no_wrap(text.to_owned(), crate::theme::emoji(size * 0.86 * size * 1.15 / ink.width()), color);
        let ink2 = if g2.mesh_bounds.is_positive() { g2.mesh_bounds } else { Rect::from_min_size(egui::Pos2::ZERO, g2.size()) };
        ui.painter().galley(center - ink2.center().to_vec2(), g2, color);
        return;
    }
    ui.painter().galley(center - ink.center().to_vec2(), g, color);
}

impl Emoji {
    fn index(self) -> usize {
        ALL.iter().position(|(e, ..)| *e == self).expect("every emoji is listed")
    }

    pub fn source(self, grey: bool) -> ImageSource<'static> {
        let (_, name, svg) = ALL[self.index()];
        if grey {
            ImageSource::Bytes { uri: format!("bytes://emoji-{name}-grey.svg").into(), bytes: Bytes::Shared(greys()[self.index()].clone()) }
        } else {
            ImageSource::Bytes { uri: format!("bytes://emoji-{name}.svg").into(), bytes: Bytes::Static(svg) }
        }
    }

    /// Draws it in `rect`. Grey ones are also see-through, so they recede.
    pub fn paint(self, ui: &Ui, rect: Rect, grey: bool) {
        let tint = if grey { Color32::from_white_alpha(150) } else { Color32::WHITE };
        egui::Image::new(self.source(grey)).tint(tint).paint_at(ui, rect);
    }

    /// Centred on `center`, `size` points square.
    pub fn paint_at(self, ui: &Ui, center: egui::Pos2, size: f32, grey: bool) {
        self.paint(ui, Rect::from_center_size(center, egui::Vec2::splat(size)), grey);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grey_keeps_the_shapes_and_drops_the_colour() {
        let g = grey_svg(r##"<path fill="#FFAC33" d="M1 1"/><path fill="#FFF"/>"##);
        assert_eq!(g, r##"<path fill="#656565" d="M1 1"/><path fill="#8c8c8c"/>"##);
    }

    #[test]
    fn every_svg_parses_as_text() {
        for (_, name, svg) in ALL {
            assert!(std::str::from_utf8(svg).is_ok_and(|s| s.starts_with("<svg")), "{name}");
        }
    }
}
