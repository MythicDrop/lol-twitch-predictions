//! Colour emoji as pictures: Twemoji 17.0.3 (graphics CC BY 4.0, see
//! `assets/emoji/LICENSE-GRAPHICS.txt`), drawn from their SVGs by
//! egui_extras. Each one also comes greyed out, for the side that lost.

use egui::load::Bytes;
use egui::{Color32, ImageSource, Rect, Ui};
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Emoji {
    Trophy,
    Skull,
    Swords,
    Headstone,
    Check,
    Cross,
    Busts,
    Game,
    Refund,
    Coin,
    Gear,
    Tv,
    Slot,
}

const ALL: [(Emoji, &str, &[u8]); 13] = [
    (Emoji::Trophy, "trophy", include_bytes!("../assets/emoji/trophy.svg")),
    (Emoji::Skull, "skull", include_bytes!("../assets/emoji/skull.svg")),
    (Emoji::Swords, "swords", include_bytes!("../assets/emoji/swords.svg")),
    (Emoji::Headstone, "headstone", include_bytes!("../assets/emoji/headstone.svg")),
    (Emoji::Check, "check", include_bytes!("../assets/emoji/check.svg")),
    (Emoji::Cross, "cross", include_bytes!("../assets/emoji/cross.svg")),
    (Emoji::Busts, "busts", include_bytes!("../assets/emoji/busts.svg")),
    (Emoji::Game, "game", include_bytes!("../assets/emoji/game.svg")),
    (Emoji::Refund, "refund", include_bytes!("../assets/emoji/refund.svg")),
    (Emoji::Coin, "coin", include_bytes!("../assets/emoji/coin.svg")),
    (Emoji::Gear, "gear", include_bytes!("../assets/emoji/gear.svg")),
    (Emoji::Tv, "tv", include_bytes!("../assets/emoji/tv.svg")),
    (Emoji::Slot, "slot", include_bytes!("../assets/emoji/slot.svg")),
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
