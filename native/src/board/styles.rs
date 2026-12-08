//! The overlay styles beyond the dial and bar, each its own object rather
//! than a restyled card. Three playful ones here: Tug of war (a rope, its
//! knot pulled to the side ahead), Keycaps (two candy keys, the side ahead
//! sits taller) and Chat bubbles (two answers as speech bubbles that grow
//! with their share). Six broadcast ones in `sports.rs`.
//!
//! They run on the same state as the dial and bar: shares glide, counts
//! count up, and at the end the loser greys out while the winner pops. While
//! a prediction is open each has a small idle motion, so the overlay reads
//! as live.
//!
//! Each style has its own colours and font (its `Kit`); a palette and a
//! font picked in Settings swap in for them, and the streamer's icons
//! stand in for the emblems everywhere.

mod sports;

use super::{
    Board, ENTER_SECS, POP_SECS, PULSE_SECS, Phase, Reveal, SWEEP_DELAY, SWEEP_SECS, Scoreboard,
    State, compact, ease_out_cubic, grouped, percent, word_of,
};
use crate::emoji::Slot;
use crate::theme::{self, CardShape, Font, Look};
use core_bot::store::Icons;
use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2,
};
use std::time::Duration;

/// Each style's size at 100%, laid out at this size and scaled to fit.
pub const TUG: Vec2 = vec2(620.0, 190.0);
pub const KEYS: Vec2 = vec2(380.0, 300.0);
pub const CHAT: Vec2 = vec2(420.0, 320.0);

/// How long the tug's knot takes to run to the winner's end.
const SNAP_SECS: f64 = 0.5;

/// A style's size at 100%; the dial's is its tallest.
pub fn size(shape: CardShape) -> Vec2 {
    match shape {
        CardShape::Dial => super::NOMINAL,
        CardShape::Bar => super::BAR,
        CardShape::Tug => TUG,
        CardShape::Keys => KEYS,
        CardShape::Chat => CHAT,
        CardShape::Scorebug => sports::SCOREBUG,
        CardShape::Tape => sports::TAPE,
        CardShape::Tower => sports::TOWER,
        CardShape::Tote => sports::TOTE,
        CardShape::Odds => sports::ODDS,
        CardShape::Momentum => sports::MOMENTUM,
    }
}

/// A style's own colours, for the settings' tile: the card, its words, and
/// each side.
pub fn signature(shape: CardShape) -> (Color32, Color32, [Color32; 2]) {
    let k = Kit::own(shape);
    (k.card, k.ink, k.sides)
}

/// A style's own font.
pub fn own_font(shape: CardShape) -> Font {
    Kit::own(shape).font
}

const fn hex(h: u32) -> Color32 {
    Color32::from_rgb((h >> 16) as u8, (h >> 8) as u8, h as u8)
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    theme::lerp_color(a, b, t)
}

// ------------------------------------------------------------------ kits ---

/// A style's colours and font, by what each does. A style's own kit is its
/// signature look; a palette from Settings fills the same roles.
#[derive(Clone, Copy, Debug)]
struct Kit {
    /// The card, chips and panels on it, words on it, quiet words on it.
    card: Color32,
    alt: Color32,
    ink: Color32,
    dim: Color32,
    /// Each side's colour, words on that colour, and a shade of it that
    /// reads as words or lines on the card.
    sides: [Color32; 2],
    on: [Color32; 2],
    deep: [Color32; 2],
    /// One more colour where the style needs it (a gold clock, a flashing
    /// LED); a palette gives its words' colour.
    accent: Color32,
    font: Font,
    /// The result wipe's font: wide capitals, unless a font was picked.
    wipe: Font,
}

impl Kit {
    fn own(shape: CardShape) -> Kit {
        let k = |card, alt, ink, dim, sides: [u32; 2], on: [u32; 2], deep: [u32; 2], accent, font| {
                Kit {
            card: hex(card),
            alt: hex(alt),
            ink: hex(ink),
            dim: hex(dim),
            sides: sides.map(hex),
            on: on.map(hex),
            deep: deep.map(hex),
            accent: hex(accent),
            font,
            wipe: Font::Wide,
        }
            };
        match shape {
            CardShape::Keys => k(0xB9A8FF, 0xFFFFFF, 0x3A2D6B, 0x5B4E8C, [0xA8F0D1, 0xFFB3D1], [0x3A2D6B, 0x3A2D6B], [0x6CCBA4, 0xE07FA7], 0xFFE7A0, Font::Bubbly,
            ),
            CardShape::Chat => k(0x8C7BFF, 0x2B2350, 0xFFFFFF, 0xE4DFFF, [0xFFFFFF, 0xFFD6F0], [0x2B2350, 0x2B2350], [0x6C5CE7, 0xE0569B], 0xFF5C8A, Font::Bubbly,
            ),
            CardShape::Scorebug => k(0x111418, 0x2A2E35, 0xFFFFFF, 0x9AA3AE, [0x2C56C9, 0xF26A3D], [0xFFFFFF, 0xFFFFFF], [0x5B83F0, 0xF26A3D], 0x8A929C, Font::Classic,
            ),
            CardShape::Tape => k(0x0B0B0B, 0xF5F5F5, 0xF5F5F5, 0x9A9A9A, [0xC8102E, 0x161616], [0xF5F5F5, 0xF5F5F5], [0xE0303F, 0xBDBDBD], 0xE0303F, Font::Classic,
            ),
            CardShape::Tower => k(0x1F1F2B, 0x101018, 0xFFFFFF, 0x8E8EA0, [0x00A3E0, 0xE10600], [0xFFFFFF, 0xFFFFFF], [0x00A3E0, 0xFF3B30], 0xFFD400, Font::Esports,
            ),
            CardShape::Tote => k(0x0A0A0A, 0x2A2A2A, 0xFFB000, 0x2A1E00, [0xFFB000, 0xFFB000], [0x0A0A0A, 0x0A0A0A], [0xFFB000, 0xFFB000], 0xFF3B30, Font::Classic,
            ),
            CardShape::Odds => k(0x0E0F10, 0x16181B, 0xFFFFFF, 0x8A9099, [0x2DD4BF, 0x2DD4BF], [0x0E0F10, 0x0E0F10], [0x2DD4BF, 0x2DD4BF], 0x23262B, Font::Classic,
            ),
            CardShape::Momentum => k(0x0B1220, 0x1E293B, 0xFFFFFF, 0x94A3B8, [0x38BDF8, 0xF43F5E], [0x0B1220, 0x0B1220], [0x38BDF8, 0xF43F5E], 0x1E293B, Font::Esports,
            ),
            // Tug of war, and anything without its own.
            _ => k(0xFFF4E3, 0xF5E2C2, 0x3B2A1A, 0x7A6A58, [0xFF7A45, 0x2EC4B6], [0xFFF4E3, 0xFFF4E3], [0xC2410C, 0x0F766E], 0xE7C9A0, Font::Chunky,
            ),
        }
    }

    /// The style's kit in the palette and font picked in Settings.
    fn of(shape: CardShape, look: &Look) -> Kit {
        let mut k = Kit::own(shape);
        if let Some(w) = look.style {
            k.card = w.card;
            k.alt = w.alt;
            k.ink = w.ink;
            k.dim = w.dim;
            k.sides = w.sides.map(|h| h.fill);
            k.on = w.sides.map(|h| h.on);
            // The shade of each side that stands out most on the card.
            k.deep = w.sides.map(|h| {
                [h.fill, h.ink, mix(h.fill, Color32::BLACK, 0.35)]
                    .into_iter()
                    .max_by(|a, b| {
                        theme::contrast(*a, w.card).total_cmp(&theme::contrast(*b, w.card))
                    })
                    .unwrap_or(h.fill)
            });
            k.accent = w.ink;
        }
        if let Some(f) = look.style_font {
            k.font = f;
            k.wipe = f;
        }
        k
    }

    /// A side's colour at `glow` (1 lit, 0 out): out is a grey in the card's
    /// own family.
    fn lit(&self, k: usize, glow: f32) -> Color32 {
        mix(self.off(), self.sides[k], glow)
    }

    fn off(&self) -> Color32 {
        mix(self.card, self.ink, 0.3)
    }
}

// ------------------------------------------------------------------- pen ---

/// Draws in a style's own points: `at(x, y)` is a point on the card at
/// 100%, sizes are scaled by `s`.
struct Pen<'a> {
    ui: &'a Ui,
    p: Painter,
    o: Pos2,
    s: f32,
    now: f64,
    /// While the card comes (true) or goes, and how many seconds in.
    stage: Option<(bool, f64)>,
}

/// 0 to 1 with a little overshoot past 1 before it settles: easeOutBack,
/// as given at https://easings.net/#easeOutBack.
fn ease_out_back(t: f64) -> f32 {
    let (c1, c3) = (1.70158, 2.70158);
    let u = t.clamp(0.0, 1.0) - 1.0;
    (1.0 + c3 * u * u * u + c1 * u * u) as f32
}

/// 0 to 1, dipping a little below 0 first (a wind-up): easeInBack,
/// https://easings.net/#easeInBack.
fn ease_in_back(t: f64) -> f32 {
    let (c1, c3) = (1.70158, 2.70158);
    let t = t.clamp(0.0, 1.0);
    (c3 * t * t * t - c1 * t * t) as f32
}

/// `part`'s size for a whole panel: the same bounce, a quarter as far
/// past 1, so the card stays inside the overlay's edges.
fn soft(k: f32) -> f32 {
    if k > 1.0 { 1.0 + (k - 1.0) * 0.25 } else { k }
}

impl<'a> Pen<'a> {
    /// How big one part of the card is, 1 at rest: popping in between `a`
    /// and `b` seconds into coming in (a touch past 1 on the way), and out
    /// between `c` and `d` into going (a touch past 1 first, then gone).
    fn part(&self, a: f64, b: f64, c: f64, d: f64) -> f32 {
        match self.stage {
            Some((true, t)) => ease_out_back((t - a) / (b - a)).max(0.0),
            Some((false, t)) => (1.0 - ease_in_back((t - c) / (d - c))).max(0.0),
            None => 1.0,
        }
    }

    /// The same pen grown `k` times about `(x, y)` on the card: a part
    /// popping in its place. In 1/32 steps, so its words' sizes come from a
    /// short list rather than a new one every frame.
    fn zoom(&self, x: f32, y: f32, k: f32) -> Pen<'a> {
        let k = (k.max(0.0) * 32.0).round() / 32.0;
        let c = self.at(x, y);
        Pen {
            ui: self.ui,
            p: self.p.clone(),
            o: c + (self.o - c) * k,
            s: self.s * k,
            now: self.now,
            stage: self.stage,
        }
    }

    fn at(&self, x: f32, y: f32) -> Pos2 {
        pos2(self.o.x + x * self.s, self.o.y + y * self.s)
    }

    fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(self.at(x0, y0), self.at(x1, y1))
    }

    fn radius(&self, r: f32) -> CornerRadius {
        CornerRadius::same((r * self.s).clamp(0.0, 255.0) as u8)
    }

    fn fill(&self, r: Rect, radius: f32, color: Color32) {
        self.p.rect_filled(r, self.radius(radius), color);
    }

    fn edge(&self, r: Rect, radius: f32, width: f32, color: Color32) {
        self.p.rect_stroke(r, self.radius(radius), Stroke::new(width * self.s, color), StrokeKind::Inside,
        );
    }

    fn poly(&self, pts: Vec<Pos2>, color: Color32) {
        self.p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
    }

    fn font(&self, f: Font, size: f32) -> FontId {
        theme::card_font(f, size * self.s)
    }

    /// One line of words no wider than `max` (in the card's points): smaller
    /// first, down to `least` of `size`, then cut short with an ellipsis.
    fn galley(&self, text: &str, f: Font, size: f32, max: f32, least: f32, color: Color32,
    ) -> (std::sync::Arc<egui::Galley>, FontId) {
        let max = max.max(1.0) * self.s;
        let mut font = self.font(f, size);
        let w = self.p.layout_no_wrap(text.to_owned(), font.clone(), color).size().x;
        if w > max {
            font.size = (font.size * max / w).max(font.size * least);
        }
        let mut job = LayoutJob::simple_singleline(text.to_owned(), font.clone(), color);
        job.wrap = TextWrapping { max_width: max, max_rows: 1, break_anywhere: true, overflow_character: Some('…'),
        };
        (self.p.layout_job(job), font)
    }

    /// `galley`, drawn with its capitals centred on `at.y`; `align` places it across.
    #[allow(clippy::too_many_arguments)]
    fn line_fit(&self, at: Pos2, align: Align2, text: &str, f: Font, size: f32, max: f32, least: f32, color: Color32,
    ) -> Rect {
        let (g, font) = self.galley(text, f, size, max, least, color);
        let x = match align.x() {
            Align::Min => at.x,
            Align::Center => at.x - g.size().x / 2.0,
            Align::Max => at.x - g.size().x,
        };
        let r = Rect::from_min_size(pos2(x, theme::cap_top(&self.p, &font, at.y)), g.size());
        self.p.galley(r.min, g, color);
        r
    }

    #[allow(clippy::too_many_arguments)]
    fn line(&self, at: Pos2, align: Align2, text: &str, f: Font, size: f32, max: f32, color: Color32,
    ) -> Rect {
        self.line_fit(at, align, text, f, size, max, 0.75, color)
    }

    /// How wide `line` would draw it, in screen points.
    fn width(&self, text: &str, f: Font, size: f32, max: f32) -> f32 {
        self.galley(text, f, size, max, 0.75, Color32::WHITE).0.size().x
    }

    /// Words on a round-ended pill centred on `c`.
    #[allow(clippy::too_many_arguments)]
    fn pill(&self, c: Pos2, text: &str, f: Font, size: f32, max: f32, fill: Color32, ink: Color32, pad: Vec2,
    ) -> Rect {
        let w = self.width(text, f, size, max);
        let r = Rect::from_center_size(c, vec2(w + 2.0 * pad.x * self.s, size * 1.15 * self.s + 2.0 * pad.y * self.s,
            ),
        );
        self.p.rect_filled(r, CornerRadius::same((r.height() / 2.0).min(255.0) as u8), fill,
        );
        self.line(c, Align2::CENTER_CENTER, text, f, size, max, ink);
        r
    }

    /// The points in play (or paid out, or handed back) on a pill centred
    /// on `c`: the streamer's points icon, then the number, every digit
    /// while it fits in `max`. Sized to the count it's heading for, so it
    /// holds still while the number counts up.
    #[allow(clippy::too_many_arguments)]
    fn points(&self, c: Pos2, icons: &Icons, icon: Option<Slot>, n: u64, total: u64, f: Font, size: f32, max: f32, fill: Color32, ink: Color32,
    ) -> Rect {
        let icon_w = size * 1.1;
        let (say, w) = self.points_text(n, total, f, size, max);
        let r = Rect::from_center_size(c, vec2(12.0 + icon_w + 6.0 + w + 14.0, size * 1.15 + 10.0) * self.s,
        );
        self.p.rect_filled(r, CornerRadius::same((r.height() / 2.0).min(255.0) as u8), fill,
        );
        self.icon(pos2(r.left() + (12.0 + icon_w / 2.0) * self.s, c.y), icons, icon, icon_w,
        );
        self.line(pos2(r.right() - 14.0 * self.s, c.y), Align2::RIGHT_CENTER, &say, f, size, w, ink,
        );
        r
    }

    /// The points icon, or the refund's, `size` tall at `c`.
    fn icon(&self, c: Pos2, icons: &Icons, icon: Option<Slot>, size: f32) {
        match icon {
            Some(slot) => slot.paint_at(self.ui, icons, c, size * self.s, false),
            None => {
                crate::emoji::paint_text(self.ui, crate::emoji::REFUND, c, size * self.s, false)
            }
        }
    }

    /// The points pill's number (every digit while it fits in `max`, past
    /// that "12.5B"), and the room it takes in the card's points.
    fn points_text(&self, n: u64, total: u64, f: Font, size: f32, max: f32) -> (String, f32) {
        let room = max - 12.0 - size * 1.1 - 6.0 - 14.0;
        let goal = self.p.layout_no_wrap(grouped(total), self.font(f, size), Color32::WHITE).size().x / self.s;
        let say = |v: u64| if goal <= room { grouped(v) } else { compact(v) };
        let w = self.width(&say(total), f, size, room).max(self.width(&say(n), f, size, room)) / self.s;
        (say(n), w)
    }

    /// How wide `points` draws its pill, in the card's points.
    fn points_width(&self, n: u64, total: u64, f: Font, size: f32, max: f32) -> f32 {
        12.0 + size * 1.1 + 6.0 + self.points_text(n, total, f, size, max).1 + 14.0
    }

    /// A four-pointed sparkle.
    fn sparkle(&self, c: Pos2, r: f32, color: Color32) {
        let (r, w) = (r * self.s, r * 0.28 * self.s);
        self.poly(vec![c + vec2(0.0, -r), c + vec2(w, 0.0), c + vec2(0.0, r), c + vec2(-w, 0.0),
            ], color,
        );
        self.poly(vec![c + vec2(-r, 0.0), c + vec2(0.0, -w), c + vec2(r, 0.0), c + vec2(0.0, w),
            ], color,
        );
    }

    /// One ring of `color` pulsing out from `c` just after the end.
    fn pulse(&self, c: Pos2, r: f32, st: &State, color: Color32) {
        if st.since < PULSE_SECS {
            let q = st.since / PULSE_SECS;
            let rr = (r + 36.0 * ease_out_cubic(q)) * self.s;
            self.p.circle_stroke(c, rr, Stroke::new(4.0 * self.s, color.gamma_multiply(1.0 - q as f32)),
            );
        }
    }
}

// ------------------------------------------------------------------ read ---

/// What every style reads off the state the same way.
struct Read {
    /// Each side's share as shown (it glides); `shares` is false when there
    /// are none to show: idle, refunded, or no points yet.
    share: [f32; 2],
    shares: bool,
    /// The question across the top, or on a refund with points handed back,
    /// why; and whether it's that quiet line.
    top: Option<(String, bool)>,
    pot: Option<(Option<Slot>, u64, Option<usize>)>,
    /// The quiet line when it has no place at the top.
    note: Option<String>,
    /// Time left, LOCKED, FINAL, or why it's idle; a stat bet's count at the end.
    word: String,
    emblems: [Slot; 2],
    open: bool,
    /// Each side's answer, while there's a prediction to show.
    labels: Option<[String; 2]>,
    /// Points on each side, as they stand.
    points: [u64; 2],
    /// The winner's pop, 1 at rest.
    pop: [f32; 2],
}

fn read(b: &Board, st: &State) -> Read {
    let (pot, note) = st.pot(b);
    let (top, note) = match (&pot, note, &b.title) {
        (Some(_), Some(n), _) => (Some((n, true)), None),
        (_, n, Some(t)) => (Some((t.clone(), false)), n),
        (_, n, None) => (None, n),
    };
    let word = match (st.won, b.stat) {
        (Some(_), Some([v, n])) if st.stat => format!("{v} / {n}"),
        _ => word_of(b),
    };
    let pop = [0, 1].map(|k| {
        if st.won == Some(k) && st.since < POP_SECS { 1.0 + 0.16 * (std::f64::consts::PI * st.since / POP_SECS).sin() as f32 } else { 1.0
        }
    });
    let showing = b.sides.as_ref().filter(|_| b.phase != Phase::Idle);
    Read {
        share: [st.first, 1.0 - st.first],
        shares: st.share[0].is_some() && !st.grey,
        top,
        pot,
        note,
        word,
        emblems: if st.stat { [Slot::Yes, Slot::No] } else { [Slot::Win, Slot::Lose] },
        open: matches!(b.phase, Phase::Open { .. }),
        labels: showing.map(|sd| [sd[0].label.clone(), sd[1].label.clone()]),
        points: showing.map_or([0, 0], |sd| [sd[0].points, sd[1].points]),
        pop,
    }
}

impl Read {
    fn pct(&self, k: usize, live: bool) -> Option<String> {
        if self.shares {
            Some(format!("{}%", percent(self.share[k])))
        } else if live {
            Some("–".into())
        } else {
            None
        }
    }

    /// The side ahead: the winner at the end, else the bigger share.
    fn lead(&self, st: &State) -> usize {
        st.won.unwrap_or(usize::from(self.share[1] > self.share[0]))
    }
}

/// "1 voter", "1.2K voters".
fn people(n: u64, one: &str, many: &str) -> String {
    format!("{} {}", compact(n), if n == 1 { one } else { many })
}

/// How far the winner's colour has swept into the points, 0 to 1.
fn sweep(st: &State) -> f32 {
    if st.since.is_finite() { ease_out_cubic((st.since - SWEEP_DELAY) / SWEEP_SECS) } else { 1.0 }
}

/// A dot that breathes once every 1.6 s: idle and fine, waiting for a game.
fn breath(pen: &Pen, c: Pos2, color: Color32) {
    let a = 0.3 + 0.7 * (0.5 + 0.5 * (pen.now * std::f64::consts::TAU / 1.6).sin()) as f32;
    pen.p.circle_filled(c, 4.5 * pen.s, color.gamma_multiply(a));
}

// ----------------------------------------------------------------- trail ---

/// The first side's share over the prediction, for the charts, and when
/// it opened and locks: the charts' time axis.
#[derive(Default)]
pub(super) struct Trail {
    /// (seconds, first side's share), oldest first.
    pts: Vec<(f64, f32)>,
    start: Option<f64>,
    lock: Option<f64>,
    live: bool,
}

/// Plenty for a chart a few hundred points wide.
const TRAIL_MAX: usize = 600;

impl Trail {
    /// Moves on to `now`: a new prediction starts it over; a sample is kept
    /// when the share moves, and once a second while it holds.
    fn update(&mut self, b: &Board, st: &State, now: f64) {
        if st.live && !self.live {
            *self = Trail::default();
        }
        self.live = st.live;
        match b.phase {
            Phase::Open { secs_left } => {
                let start = *self.start.get_or_insert(now);
                // Seconds come in whole, so only a real change moves the lock.
                let lock = now + secs_left as f64;
                if self.lock.is_none_or(|l| (l - lock).abs() > 2.0) {
                    self.lock = Some(lock.max(start + 1.0));
                }
            }
            _ if st.live || st.won.is_some() => {
                // Locked: the axis ends where it locked.
                if let (Some(start), Some(l)) = (self.start, self.lock)
                    && l > now {
                        self.lock = Some(now.max(start + 1.0));
                }
            }
            _ => {}
        }
        if let Some(x) = st.share[0].filter(|_| st.live) {
            let fresh = self.pts.last().is_none_or(|&(t, v)| (v - x).abs() > 1e-4 || now - t >= 1.0);
            if fresh {
                self.pts.push((now, x));
                if self.pts.len() > TRAIL_MAX {
                    // Thin the older half rather than lose the start.
                    let half = self.pts.len() / 2;
                    let kept: Vec<_> = self.pts[..half].iter().step_by(2).copied().chain(self.pts[half..].iter().copied()).collect();
                    self.pts = kept;
                }
            }
        }
    }

    /// How far through the window `now` is, 0..1, or none before it's known.
    fn elapsed(&self, now: f64) -> Option<f32> {
        let (s, l) = (self.start?, self.lock?);
        Some((((now - s) / (l - s)).clamp(0.0, 1.0)) as f32)
    }

    /// The share `secs` ago, against now: how far it moved since.
    fn moved(&self, secs: f64) -> f32 {
        let Some(&(t, now)) = self.pts.last() else { return 0.0;
        };
        let then = self.pts.iter().rev().find(|(u, _)| t - u >= secs).or(self.pts.first()).map_or(now, |p| p.1);
        now - then
    }
}

// ------------------------------------------------------------------- show ---

/// How long the result wipe plays across a broadcast style.
const WIPE_SECS: f64 = 1.6;

impl Scoreboard {
    /// Draws `b` filling `rect` in one of the styles beyond Dial and Bar,
    /// coming or going as `reveal` says, if it's moving.
    pub(super) fn show_style(&mut self, ui: &mut Ui, rect: Rect, b: &Board, look: &Look, icons: &Icons,
        reveal: Option<Reveal>,
    ) {
        let now = ui.input(|i| i.time);
        let animate = self.painted;
        self.painted = true;
        let st = self.state(b, now, animate);
        self.trail.update(b, &st, now);
        let shape = look.shape;
        let full = size(shape);
        let s = (rect.width() / full.x).min(rect.height() / full.y);
        // Pinned to the top, like the others.
        let o = pos2(rect.center().x - full.x * s / 2.0, rect.top());
        let kit = Kit::of(shape, look);
        let r = read(b, &st);
        let trail = &self.trail;
        let draw = |pen: &Pen| match shape {
                CardShape::Tug => tug(pen, &kit, b, &st, &r, icons),
                CardShape::Keys => keys(pen, &kit, b, &st, &r, icons),
                CardShape::Chat => chat(pen, &kit, b, &st, &r, icons),
                CardShape::Scorebug => sports::scorebug(pen, &kit, b, &st, &r, icons),
                CardShape::Tape => sports::tape(pen, &kit, b, &st, &r, icons),
                CardShape::Tower => sports::tower(pen, &kit, b, &st, &r, icons),
                CardShape::Tote => sports::tote(pen, &kit, b, &st, &r),
                CardShape::Odds => sports::odds(pen, &kit, b, &st, &r, icons, trail),
                CardShape::Momentum => sports::momentum(pen, &kit, b, &st, &r, icons, trail),
                CardShape::Dial | CardShape::Bar => {}
            };
        match reveal.filter(Reveal::moving) {
            None => draw(&Pen {
                ui,
                p: ui.painter_at(rect),
                o,
                s,
                now,
                stage: None,
            }),
            // Coming or going: the card drawn in pieces, each clipped and
            // moved its own way, in a child so the icons clip too.
            Some(rv) => {
                let m = sports::motion(shape, &kit, full, rv.shown, rv.secs);
                for pc in &m.pieces {
                    if pc.alpha <= 0.0 || pc.clip.width() <= 0.0 || pc.clip.height() <= 0.0 {
                        continue;
                    }
                    let clip = Rect::from_min_max(
                        o + pc.clip.min.to_vec2() * s,
                        o + pc.clip.max.to_vec2() * s,
                    );
                    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
                    child.set_clip_rect(clip.intersect(rect).intersect(ui.clip_rect()));
                    child.multiply_opacity(pc.alpha);
                    draw(&Pen {
                        ui: &child,
                        p: child.painter_at(rect),
                        o: o + pc.shift * s,
                        s,
                        now,
                        stage: Some((rv.shown, rv.secs)),
                    });
                }
                let p = ui.painter_at(rect);
                for mark in &m.marks {
                    match *mark {
                        sports::Mark::Bar(r, c) => {
                            p.rect_filled(
                                Rect::from_min_max(
                                    o + r.min.to_vec2() * s,
                                    o + r.max.to_vec2() * s,
                                ),
                                0.0,
                                c,
                            );
                        }
                        sports::Mark::Dot(c, rad, color) => {
                            p.circle_filled(o + c.to_vec2() * s, rad * s, color);
                        }
                    }
                }
            }
        }
        // The result's wipe; when the card came back with the result, once
        // it's in.
        let lag = match reveal {
            Some(rv) if rv.shown && (st.since - rv.secs).abs() < 0.3 => ENTER_SECS,
            _ => 0.0,
        };
        let pen = Pen {
            ui,
            p: ui.painter_at(rect),
            o,
            s,
            now,
            stage: None,
        };
        if sports::broadcast(shape) {
                sports::wipe(shape, &pen, &kit, full, b, &st, &r, st.since - lag);
            } else {
            cheer(shape, &pen, &kit, b, &st, &r, st.since - lag);
        }
        self.finish_frame(ui, rect, b, &st, &word_of(b), now);
        // The small idle motions, at about 30 frames a second, and the wipe.
        if matches!(b.phase, Phase::Open { .. }) || (b.phase == Phase::Idle && b.waiting) || st.since < WIPE_SECS + CHEER_DELAY + lag
        {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
    }
}

// ------------------------------------------------------------ tug of war ---

/// A cream strip with the question on a dark tab, a rope between the two
/// sides' discs, and a knot that leans to the side ahead. At the end the
/// knot runs all the way to the winner.
fn tug(pen: &Pen, kit: &Kit, b: &Board, st: &State, r: &Read, icons: &Icons) {
    let p = &pen.p;
    let f = kit.font;
    let (rope, twist) = (hex(0xD9A866), hex(0xA8743A));
    let mid = TUG.x / 2.0;
    // Coming in: the card stretches out from a pill in the middle, the
    // discs pop at its ends, the rope runs in from both of them, then the
    // knot, the tab and the words pop. Going: the other way round.
    let open = pen.part(0.0, 0.32, 0.4, 0.66);
    if open <= 0.0 {
        return;
    }
    let half = 90.0 + (mid - 90.0) * open.min(1.0);
    let lift = 6.0 * (1.0 - open).max(0.0);
    let card = pen.rect(mid - half, 18.0 + lift, mid + half, TUG.y - 6.0 - lift);
    pen.fill(card.translate(vec2(0.0, 6.0 * pen.s)), 26.0, mix(kit.card, Color32::BLACK, 0.12),
    );
    pen.fill(card, 26.0, kit.card);

    // The question on a tab sticking up out of the card.
    let tp = pen.zoom(mid, 20.0, pen.part(0.42, 0.7, 0.0, 0.2));
    if let Some((text, quiet)) = r.top.as_ref().filter(|_| tp.s > 0.0) {
        tp.pill(
            tp.at(mid, 20.0), text, f, 20.0, 470.0, kit.ink, if *quiet { kit.alt } else { kit.card }, vec2(18.0, 7.0),
        );
    }
    // The time left, or why it's idle, under the tab.
    let wp = pen.zoom(mid, 58.0, pen.part(0.5, 0.76, 0.0, 0.16));
    if wp.s > 0.0 {
        let word = wp.pill(
            wp.at(mid, 58.0), &r.word, f, 15.0, 220.0, kit.alt, kit.ink, vec2(10.0, 3.0),
        );
    if b.phase == Phase::Idle && b.waiting {
        breath(
                &wp, pos2(word.left() - 10.0 * wp.s, word.center().y), kit.ink,
            );
    }
    }

    // The rope, twisted, run in from each end to the middle, and a chalk
    // line down the middle.
    let y = 112.0;
    let (x0, x1) = (96.0, TUG.x - 96.0);
    let run = pen.part(0.26, 0.56, 0.12, 0.36).min(1.0);
    if run > 0.0 {
        let (l, rr) = (x0 + (mid - x0) * run, x1 - (x1 - mid) * run);
        let thick = Stroke::new(14.0 * pen.s, rope);
    p.line_segment([pen.at(x0, y), pen.at(l, y)], thick);
        p.line_segment([pen.at(rr, y), pen.at(x1, y)], thick);
    let mut x = x0;
    while x < x1 - 6.0 {
            if x + 7.0 <= l || x >= rr {
        p.line_segment([pen.at(x, y - 6.0), pen.at(x + 7.0, y + 6.0)], Stroke::new(2.5 * pen.s, twist),
                );
            }
            x += 9.0;
    }
    for yy in [76.0, 132.0] {
        p.line_segment([pen.at(mid, yy), pen.at(mid, yy + 12.0)], Stroke::new(2.0 * pen.s, kit.ink.gamma_multiply(0.25 * run)),
            );
        }
    }

    // The knot: pulled toward the side ahead, swaying while it's open; at
    // the end it runs to the winner's end.
    let mut lean = r.share[0];
    if let Some(w) = st.won {
        let end = if w == 0 { 1.0 } else { 0.0 };
        let e = if st.since.is_finite() { ease_out_cubic(st.since / SNAP_SECS) } else { 1.0 };
        lean += (end - lean) * e;
    }
    let sway = if r.open { (pen.now * 2.2).sin() as f32 * 3.0 } else { 0.0 };
    let kx = mid - (lean - 0.5) * (x1 - x0) * 0.9 + sway;
    let knot = if st.grey { kit.off() } else { kit.sides[r.lead(st)] };
    let kp = pen.zoom(kx, y, pen.part(0.44, 0.72, 0.0, 0.18));
    if kp.s > 0.0 {
        let k = |dx: f32, dy: f32| kp.at(kx + dx, y + dy);
        kp.poly(vec![k(-9.0, 0.0), k(9.0, 0.0), k(14.0, 34.0), k(0.0, 26.0), k(-14.0, 34.0),
            ], knot,
        );
    p.circle_filled(k(0.0, 0.0), 11.0 * kp.s, knot);
    p.circle_stroke(k(0.0, 0.0), 11.0 * kp.s, Stroke::new(3.0 * kp.s, kit.card));
    }

    // The two sides: a disc with the emblem, and the share under it, each
    // popping in its place.
    for k in 0..2 {
        let cx = if k == 0 { 52.0 } else { TUG.x - 52.0 };
        let a = 0.16 + 0.06 * k as f64;
        let dp = pen.zoom(
            cx,
            y,
            pen.part(a, a + 0.3, 0.24 + 0.04 * k as f64, 0.46 + 0.04 * k as f64),
        );
        if dp.s <= 0.0 {
            continue;
        }
        let c = dp.at(cx, y);
        dp.pulse(c, 38.0, st, kit.sides[k]);
        let rad = 38.0 * r.pop[k] * dp.s;
        p.circle_filled(c, rad, kit.lit(k, st.glow(k)));
        p.circle_stroke(c, rad, Stroke::new(4.0 * dp.s, kit.card));
        r.emblems[k].paint_at(
            dp.ui, icons, c - vec2(0.0, 3.0 * dp.s), 46.0 * r.pop[k] * dp.s, st.glow(k) < 0.5,
        );
        if let Some(pct) = r.pct(k, st.live) {
            let fill = if st.won == Some(k) { kit.deep[k] } else { kit.ink };
            dp.pill(
                dp.at(cx, 158.0), &pct, f, 18.0, 70.0, fill, kit.card, vec2(10.0, 2.0),
            );
        }
    }

    // Along the bottom: each side's answer and how many picked it, and the
    // points in play between them.
    let row = 164.0;
    let bp = pen.part(0.54, 0.8, 0.0, 0.18);
    if let Some(labels) = &r.labels {
        for k in 0..2 {
            let text = format!("{} · {}", labels[k], compact(st.shown_votes[k]));
            let (x, al) = if k == 0 { (x0 + 4.0, Align2::LEFT_CENTER) } else { (x1 - 4.0, Align2::RIGHT_CENTER) };
            let lp = pen.zoom(x, row, bp);
            if lp.s > 0.0 {
                lp.line(
                    lp.at(x, row), al, &text, f, 17.0, 118.0, mix(kit.off(), kit.deep[k], st.glow(k)),
                );
        }
        }
    }
    let mp = pen.zoom(mid, row, bp);
    if mp.s <= 0.0 {
        return;
    }
    if let Some((icon, n, side)) = r.pot {
        let fill = side.map_or(kit.alt, |w| mix(kit.alt, kit.sides[w], 0.5 * sweep(st)));
        mp.points(
            mp.at(mid, row), icons, icon, n, st.total, f, 17.0, 180.0, fill, kit.ink,
        );
    } else if let Some(n) = &r.note {
        let max = if r.labels.is_some() { 180.0 } else { 420.0 };
        mp.line(
            mp.at(mid, row), Align2::CENTER_CENTER, n, f, 15.0, max, kit.dim,
        );
    }
}

// --------------------------------------------------------------- keycaps ---

/// A panel, the question on a ribbon, and two puffy keys: the side ahead
/// stands taller (and bobs while it's open). At the end the winner springs
/// up with sparkles and the loser presses flat and greys.
fn keys(base: &Pen, kit: &Kit, b: &Board, st: &State, r: &Read, icons: &Icons) {
    // Coming in: the panel springs up from below, the ribbon pops, then
    // each key pops up out of the panel in turn. Going: the keys press down
    // flat and shrink away, then the ribbon, then the panel drops.
    let pen = &base.zoom(KEYS.x / 2.0, KEYS.y, soft(base.part(0.0, 0.36, 0.38, 0.7)));
    if pen.s <= 0.0 {
        return;
    }
    let f = kit.font;
    let (ink, white) = (kit.ink, Color32::WHITE);
    let off = mix(kit.card, Color32::WHITE, 0.5);
    let card = pen.rect(0.0, 0.0, KEYS.x, KEYS.y);
    pen.fill(card, 34.0, kit.card);
    pen.fill(pen.rect(0.0, 0.0, KEYS.x, KEYS.y * 0.45), 34.0, Color32::from_white_alpha(28),
    );
    pen.edge(card, 34.0, 3.0, Color32::from_white_alpha(150));

    let qp = pen.zoom(KEYS.x / 2.0, 38.0, pen.part(0.2, 0.48, 0.14, 0.34));
    if let Some((text, quiet)) = r.top.as_ref().filter(|_| qp.s > 0.0) {
        let q = qp.pill(
            qp.at(KEYS.x / 2.0, 38.0), text, f, 19.0, 300.0, kit.alt, if *quiet { kit.dim } else { ink }, vec2(16.0, 7.0),
        );
        qp.sparkle(pos2(q.left() - 4.0 * qp.s, q.top() + 2.0 * qp.s), 9.0, white,
        );
        qp.sparkle(pos2(q.right() + 4.0 * qp.s, q.bottom() - 2.0 * qp.s), 6.0, kit.accent,
        );
    }

    let bob = if r.open { (pen.now * 3.0).sin() as f32 * 2.0 } else { 0.0 };
    let end = if st.since.is_finite() { ease_out_cubic(st.since / 0.4) } else { 1.0 };
    // Going, the keys press down flat before they shrink.
    let press = match pen.stage {
        Some((false, t)) => 1.0 - ease_out_cubic(t / 0.12),
        _ => 1.0,
    };
    for k in 0..2 {
        let cx = KEYS.x / 2.0 + if k == 0 { -84.0 } else { 84.0 };
        let a = 0.3 + 0.1 * k as f64;
        let c = 0.1 + 0.06 * k as f64;
        let pen = &pen.zoom(cx, 208.0, pen.part(a, a + 0.32, c, c + 0.22));
        if pen.s <= 0.0 {
            continue;
        }
        // How far the key stands up: 5 when level, up to 14 as its side
        // pulls ahead; at the end 18 for the winner, 2 for the loser.
        let ahead = if r.shares { ((r.share[k] - 0.5) * 8.0).clamp(0.0, 1.0) } else { 0.0 };
        let mut lip = 5.0 + 9.0 * ahead + bob * ahead;
        if let Some(w) = st.won {
            let goal = if w == k { 18.0 } else { 2.0 };
            lip += (goal - lip) * end;
        }
        lip *= press;
        let g = st.glow(k);
        let face = mix(off, kit.sides[k], g);
        let side = mix(face, Color32::BLACK, 0.22);
        let words = mix(mix(off, Color32::BLACK, 0.6), kit.on[k], g);
        let base = Rect::from_center_size(pen.at(cx, 152.0), vec2(148.0, 112.0) * pen.s);
        let top = base.translate(vec2(0.0, -lip * pen.s));
        pen.fill(base.translate(vec2(0.0, 4.0 * pen.s)), 26.0, Color32::from_black_alpha(40),
        );
        pen.fill(base, 26.0, side);
        pen.fill(top, 26.0, face);
        pen.fill(Rect::from_min_size(top.min + vec2(10.0, 8.0) * pen.s, vec2(128.0, 20.0) * pen.s), 10.0, Color32::from_white_alpha(70),
        );
        r.emblems[k].paint_at(pen.ui, icons, top.left_top() + vec2(34.0, 36.0) * pen.s, 38.0 * r.pop[k] * pen.s, g < 0.5,
        );
        if let Some(labels) = &r.labels {
            pen.line(top.right_top() + vec2(-14.0, 36.0) * pen.s, Align2::RIGHT_CENTER, &labels[k], f, 20.0, 70.0, words,
            );
        }
        if let Some(pct) = r.pct(k, st.live) {
            pen.line(pos2(top.center().x, top.bottom() - 30.0 * pen.s), Align2::CENTER_CENTER, &pct, f, 40.0, 124.0, words,
            );
        }
        if st.won == Some(k) {
            let tw = 1.0 + 0.25 * (pen.now * 4.0).sin() as f32 * (1.0 - end);
            pen.sparkle(top.left_top() + vec2(-6.0, -4.0) * pen.s, 11.0 * tw, white);
            pen.sparkle(top.right_top() + vec2(4.0, 6.0) * pen.s, 8.0 * tw, kit.accent,
            );
            pen.sparkle(top.right_bottom() + vec2(6.0, -10.0) * pen.s, 7.0 * tw, white,
            );
        }
        if r.labels.is_some() {
            pen.pill(pen.at(cx, 232.0), &people(st.shown_votes[k], "voter", "voters"), f, 14.0, 140.0, kit.alt.gamma_multiply(0.5), ink, vec2(10.0, 3.0),
            );
        }
    }

    // Along the bottom: the time left and the points in play, side by side.
    let row = 272.0;
    let pen = &pen.zoom(KEYS.x / 2.0, row, pen.part(0.5, 0.78, 0.0, 0.2));
    if pen.s <= 0.0 {
        return;
    }
    let gap = 10.0;
    let voters = r.labels.is_some();
    let word_w = pen.width(&r.word, f, 17.0, if r.pot.is_some() || (r.note.is_some() && voters) { 120.0 } else { 300.0 },
    ) / pen.s + 20.0;
    // The quiet line: beside the word if the voters' row is taken, else
    // across the voters' row.
    let note_beside = r.pot.is_none() && voters;
    let beside = match (&r.pot, &r.note) {
        (Some(_), _) => Some(200.0),
        (None, Some(n)) if note_beside => Some(pen.width(n, f, 15.0, 200.0) / pen.s),
        _ => None,
    };
    let mut left = KEYS.x / 2.0 - (word_w + beside.map_or(0.0, |w| w + gap)) / 2.0;
    if let Some((icon, n, side)) = r.pot {
        // The points pill takes its own width; centre the pair on it.
        let fill = side.map_or(ink, |w| {
            mix(ink, mix(kit.sides[w], Color32::BLACK, 0.22), 0.6 * sweep(st),
            )
        });
        let w = pen.points_width(n, st.total, f, 17.0, 200.0);
        left = KEYS.x / 2.0 - (word_w + gap + w) / 2.0;
        pen.points(pen.at(left + word_w + gap + w / 2.0, row), icons, icon, n, st.total, f, 17.0, 200.0, fill, kit.alt,
        );
    } else if let Some(n) = &r.note {
        if note_beside {
            pen.line(pen.at(left + word_w + gap, row), Align2::LEFT_CENTER, n, f, 15.0, 200.0, ink,
            );
        } else {
            pen.line(pen.at(KEYS.x / 2.0, 232.0), Align2::CENTER_CENTER, n, f, 15.0, KEYS.x - 48.0, ink,
            );
        }
    }
    let word = pen.pill(pen.at(left + word_w / 2.0, row), &r.word, f, 17.0, word_w - 20.0, kit.alt, ink, vec2(10.0, 4.0),
    );
    if b.phase == Phase::Idle && b.waiting {
        breath(pen, pos2(word.left() - 10.0 * pen.s, word.center().y), white,
        );
    }
    pen.sparkle(pen.at(KEYS.x - 22.0, KEYS.y - 30.0), 10.0, white);
}

// ---------------------------------------------------------- chat bubbles ---

/// A speech bubble with its tail under one end, drawn as one shape: a box
/// and a separate tail overlap, and a see-through fill shows darker where
/// they do. egui fills only convex shapes (epaint's `PathShape`), so it's
/// built here as a mesh: a fan from a point that sees the whole outline,
/// with a one-pixel soft edge as epaint gives its own fills.
fn bubble(pen: &Pen, r: Rect, fill: Color32, tail_left: bool) {
    use std::f32::consts::{FRAC_PI_2, PI};
    let s = pen.s;
    let big = (22.0 * s).min(r.height() / 2.0).min(r.width() / 2.0);
    // The corner by the tail is tighter, so the tail sits on the flat edge.
    let small = (12.0 * s).min(big);
    let (bl, br) = if tail_left {
        (small, big)
    } else {
        (big, small)
    };
    let (x, dir) = if tail_left { (r.left() + 26.0 * s, -1.0) } else { (r.right() - 26.0 * s, 1.0) };
    let mut pts: Vec<Pos2> = Vec::with_capacity(40);
    let mut push = |q: Pos2| {
        if pts.last().is_none_or(|l| l.distance(q) > 0.05) {
            pts.push(q);
        }
    };
    let mut arc = |c: Pos2, rad: f32, a0: f32| {
        for i in 0..=8 {
            let a = a0 + i as f32 / 8.0 * FRAC_PI_2;
            push(c + vec2(a.cos(), a.sin()) * rad);
        }
    };
    // Round the box clockwise on screen, from the top-left corner.
    arc(pos2(r.left() + big, r.top() + big), big, PI);
    arc(pos2(r.right() - big, r.top() + big), big, 1.5 * PI);
    arc(pos2(r.right() - br, r.bottom() - br), br, 0.0);
    // The tail, along the bottom edge on the way back.
    arc(pos2(x + 12.0 * s, r.bottom()), 0.0, 0.0);
    arc(pos2(x + dir * 18.0 * s, r.bottom() + 14.0 * s), 0.0, 0.0);
    arc(pos2(x - 12.0 * s, r.bottom()), 0.0, 0.0);
    arc(pos2(r.left() + bl, r.bottom() - bl), bl, FRAC_PI_2);
    if pts.len() > 1 && pts[0].distance(pts[pts.len() - 1]) <= 0.05 {
        pts.pop();
    }
    let n = pts.len();
    if n < 3 {
        return;
    }
    let area: f32 = (0..n)
        .map(|i| pts[i].x * pts[(i + 1) % n].y - pts[(i + 1) % n].x * pts[i].y)
        .sum();
    let out = |e: Vec2| {
        let v = vec2(e.y, -e.x).normalized();
        if area > 0.0 { v } else { -v }
    };
    let feather = 1.0 / pen.ui.ctx().pixels_per_point();
    let mut mesh = egui::Mesh::default();
    // Just above the tail: every point of the outline is in sight from here.
    mesh.colored_vertex(pos2(x, r.bottom() - (8.0 * s).min(r.height() / 2.0)), fill);
    for i in 0..n {
        let q = pts[i];
        let m = (out(q - pts[(i + n - 1) % n]) + out(pts[(i + 1) % n] - q)) * 0.5;
        // A mitre, kept to twice the edge's width at the tail's sharp tip.
        let m = m / m.length_sq().max(0.25);
        mesh.colored_vertex(q - m * feather * 0.5, fill);
        mesh.colored_vertex(q + m * feather * 0.5, Color32::TRANSPARENT);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        let (ai, ao, bi, bo) = (
            (1 + 2 * i) as u32,
            (2 + 2 * i) as u32,
            (1 + 2 * j) as u32,
            (2 + 2 * j) as u32,
        );
        mesh.add_triangle(0, ai, bi);
        mesh.add_triangle(ai, ao, bo);
        mesh.add_triangle(ai, bo, bi);
    }
    pen.p.add(Shape::mesh(mesh));
}

/// Three dots hopping one after another, as when someone's typing.
fn typing(pen: &Pen, c: Pos2, color: Color32) {
    for i in 0..3 {
        let hop = ((pen.now * 5.0 - i as f64 * 0.6).sin().max(0.0) * 4.0) as f32;
        pen.p.circle_filled(c + vec2((i as f32 - 1.0) * 12.0, -hop) * pen.s, 4.0 * pen.s, color,
        );
    }
}

/// A glassy panel with a LIVE tag, the question, and the two answers as
/// speech bubbles whose width follows their share. At the end the winner's
/// bubble gets a crown on its avatar and the loser's fades.
fn chat(base: &Pen, kit: &Kit, b: &Board, st: &State, r: &Read, icons: &Icons) {
    // Coming in: the panel pops out of its bottom corner like a message,
    // the tag and question after it, then each answer grows out of its
    // tail like a new message arriving. Going: the answers shrink back into
    // their tails, the header goes, and the panel into its corner.
    let pen = &base.zoom(0.0, CHAT.y, soft(base.part(0.0, 0.32, 0.38, 0.7)));
    if pen.s <= 0.0 {
        return;
    }
    let p = &pen.p;
    let f = kit.font;
    let card = pen.rect(0.0, 0.0, CHAT.x, CHAT.y);
    pen.fill(card, 28.0, kit.card.gamma_multiply(0.82));
    pen.fill(pen.rect(0.0, 0.0, CHAT.x, 70.0), 28.0, Color32::from_white_alpha(30),
    );
    pen.edge(card, 28.0, 1.5, Color32::from_white_alpha(160));

    // The tag: what's happening, a dot pulsing while it's open.
    let head = pen.part(0.14, 0.42, 0.14, 0.34);
    let tag = match b.phase {
        Phase::Open { .. } => "LIVE POLL".to_owned(),
        Phase::Locked => "LOCKED".into(),
        Phase::Checking => "CHECKING".into(),
        Phase::Final { .. } => "RESULTS".into(),
        Phase::Refunded => "REFUNDED".into(),
        Phase::Idle => b.word.to_uppercase(),
    };
    let tp = pen.zoom(18.0, 30.0, head);
    if tp.s > 0.0 {
        let tw = tp.width(&tag, f, 13.0, 220.0) / tp.s;
    let t = tp.rect(18.0, 18.0, 18.0 + 30.0 + tw + 12.0, 42.0);
    p.rect_filled(t, CornerRadius::same((t.height() / 2.0) as u8), kit.alt);
        tp.line(pos2(t.right() - 12.0 * tp.s, t.center().y), Align2::RIGHT_CENTER, &tag, f, 13.0, 220.0, kit.ink,
        );
    let dot = pos2(t.left() + 16.0 * tp.s, t.center().y);
    if r.open {
        let a = 0.6 + 0.4 * (pen.now * 4.0).sin() as f32;
        p.circle_filled(dot, 4.5 * tp.s, kit.accent.gamma_multiply(a));
    } else if b.phase == Phase::Idle && b.waiting {
        breath(&tp, dot, kit.ink);
    } else {
        p.circle_filled(dot, 4.5 * tp.s, kit.ink.gamma_multiply(0.4));
        }
    }
    // The time left, or a stat bet's count at the end.
    let corner = match (&b.phase, st.won) {
        (Phase::Open { .. }, _) => Some(r.word.clone()),
        (_, Some(_)) if st.stat => Some(r.word.clone()),
        _ => None,
    };
    let cp = pen.zoom(CHAT.x - 18.0, 30.0, head);
    if let Some(c) = corner.filter(|_| cp.s > 0.0) {
        let w = cp.width(&c, f, 13.0, 110.0) / cp.s;
        cp.pill(
            cp.at(CHAT.x - 18.0 - 10.0 - w / 2.0, 30.0), &c, f, 13.0, 110.0, kit.ink.gamma_multiply(0.27), kit.alt, vec2(10.0, 4.0),
        );
    }
    let qp = pen.zoom(22.0, 72.0, pen.part(0.2, 0.48, 0.1, 0.3));
    if let Some((text, quiet)) = r.top.as_ref().filter(|_| qp.s > 0.0) {
        qp.line(
            qp.at(22.0, 72.0), Align2::LEFT_CENTER, text, f, 22.0, CHAT.x - 44.0, if *quiet { kit.dim } else { kit.ink },
        );
    }

    // The answers, each growing out of its tail.
    for k in 0..2 {
        let left = k == 0;
        let y = 102.0 + k as f32 * 86.0;
        let a = 0.3 + 0.13 * k as f64;
        let c = 0.08 * (1 - k) as f64;
        let tail = if left { 76.0 } else { CHAT.x - 76.0 };
        let pen = &pen.zoom(tail, y + 68.0, pen.part(a, a + 0.32, c, c + 0.24));
        if pen.s <= 0.0 {
            continue;
        }
        let p = &pen.p;
        let g = st.glow(k);
        let av = pen.at(if left { 38.0 } else { CHAT.x - 38.0 }, y + 48.0);
        pen.pulse(av, 22.0, st, kit.sides[k]);
        p.circle_filled(av, 22.0 * r.pop[k] * pen.s, Color32::from_white_alpha(90));
        r.emblems[k].paint_at(pen.ui, icons, av, 30.0 * r.pop[k] * pen.s, g < 0.5);
        if st.won == Some(k) {
            crate::emoji::paint_text(pen.ui, "👑", av - vec2(0.0, 34.0 * pen.s), 28.0 * pen.s, false,
            );
        }
        let w = if r.shares { 150.0 + r.share[k] * 170.0 } else if r.labels.is_some() { 150.0 } else { 110.0 };
        let w = w * r.pop[k];
        let x = if left { 68.0 } else { CHAT.x - 68.0 - w };
        let rect = pen.rect(x, y, x + w, y + 56.0);
        let off = mix(kit.card, Color32::WHITE, 0.5);
        let fill = mix(off, kit.sides[k], g).gamma_multiply(0.55 + 0.45 * g);
        let words = mix(mix(off, Color32::BLACK, 0.65), kit.on[k], g);
        bubble(pen, rect, fill, left);
        let Some(labels) = &r.labels else {
            // Nothing to answer yet: the bubbles are someone typing.
            typing(pen, rect.center(), words.gamma_multiply(0.5));
            continue;
        };
        let pct = r.pct(k, st.live).unwrap_or_default();
        let pw = if pct.is_empty() { 0.0 } else { pen.width(&pct, f, 28.0, 90.0) / pen.s + 10.0 };
        pen.line(pos2(rect.left() + 18.0 * pen.s, rect.center().y), Align2::LEFT_CENTER, &labels[k], f, 20.0, w - 36.0 - pw, words,
        );
        if !pct.is_empty() {
            pen.line(pos2(rect.right() - 18.0 * pen.s, rect.center().y), Align2::RIGHT_CENTER, &pct, f, 28.0, 90.0, words,
            );
        }
        let meta = people(st.shown_votes[k], "predictor", "predictors");
        let (at, al) = if left { (pos2(rect.right() - 8.0 * pen.s, rect.bottom() + 12.0 * pen.s), Align2::RIGHT_CENTER,
            ) } else { (pos2(rect.left() + 8.0 * pen.s, rect.bottom() + 12.0 * pen.s), Align2::LEFT_CENTER,
            ) };
        pen.line(at, al, &meta, f, 12.0, 200.0, kit.dim);
    }

    // Along the bottom: typing dots while it's open, and the points.
    let row = 294.0;
    let pen = &pen.zoom(CHAT.x / 2.0, row, pen.part(0.52, 0.8, 0.0, 0.2));
    if pen.s <= 0.0 {
        return;
    }
    if r.open {
        typing(pen, pen.at(52.0, row), kit.ink.gamma_multiply(0.9));
    }
    if let Some((icon, n, side)) = r.pot {
        let fill = side.map_or(kit.alt, |w| mix(kit.alt, kit.deep[w], sweep(st)));
        let w = pen.points_width(n, st.total, f, 16.0, 260.0);
        pen.points(pen.at(CHAT.x - 18.0 - w / 2.0, row), icons, icon, n, st.total, f, 16.0, 260.0, fill, kit.ink,
        );
    } else if let Some(n) = &r.note {
        let x = if r.open { 84.0 } else { 22.0 };
        pen.line(pen.at(x, row), Align2::LEFT_CENTER, n, f, 15.0, CHAT.x - 22.0 - x, kit.dim,
        );
    }
}

// ------------------------------------------------------------------ cheer ---

/// How long after the end a playful style's result moment starts: once its
/// own end has played (the knot run home, the key sprung up, the crown on).
const CHEER_DELAY: f64 = 0.6;

/// The result on a playful style: the winner's own piece (the tug's disc,
/// their key, a new bubble out of their avatar) swells into a card in
/// their colour with their answer on it, bounces, throws off sparkles, and
/// shrinks back home. On a refund, out of the middle in grey. Plays over
/// `WIPE_SECS`, `t` seconds after the end (it waits `CHEER_DELAY` itself).
#[allow(clippy::too_many_arguments)]
fn cheer(shape: CardShape, pen: &Pen, kit: &Kit, b: &Board, st: &State, r: &Read, t: f64) {
    let t = t - CHEER_DELAY;
    if !(0.0..WIPE_SECS).contains(&t) || !matches!(b.phase, Phase::Final { .. } | Phase::Refunded) {
        return;
    }
    let (fill, ink, word, caption) = match st.won {
        Some(w) => (
            kit.sides[w],
            kit.on[w],
            r.labels.as_ref().map_or_else(String::new, |l| l[w].clone()),
            "Winner!",
        ),
        None => (
            kit.off(),
            theme::ink_on(kit.off()),
            "Refunded".to_owned(),
            "No contest",
        ),
    };
    let side = |k: usize, x0: f32, x1: f32| if k == 0 { x0 } else { x1 };
    // Where it comes out of and its corners there; what it opens to.
    // Under the question's tab, which stays in sight.
    let tug = Rect::from_min_max(pos2(0.0, 38.0), pos2(TUG.x, TUG.y - 6.0));
    let keys = Rect::from_min_size(Pos2::ZERO, KEYS);
    let chat = Rect::from_min_max(pos2(16.0, 92.0), pos2(CHAT.x - 16.0, 262.0));
    let (from, from_r, to, to_r) = match (shape, st.won) {
        (CardShape::Tug, Some(k)) => (
            Rect::from_center_size(pos2(side(k, 52.0, TUG.x - 52.0), 112.0), Vec2::splat(76.0)),
            38.0,
            tug,
            26.0,
        ),
        (CardShape::Tug, None) => (
            Rect::from_center_size(pos2(TUG.x / 2.0, 112.0), Vec2::splat(22.0)),
            11.0,
            tug,
            26.0,
        ),
        (CardShape::Keys, Some(k)) => (
            Rect::from_center_size(
                pos2(KEYS.x / 2.0 + side(k, -84.0, 84.0), 134.0),
                vec2(148.0, 112.0),
            ),
            26.0,
            keys,
            34.0,
        ),
        (CardShape::Keys, None) => (
            Rect::from_center_size(pos2(KEYS.x / 2.0, 38.0), vec2(160.0, 34.0)),
            17.0,
            keys,
            34.0,
        ),
        (_, Some(k)) => (
            Rect::from_center_size(
                pos2(side(k, 38.0, CHAT.x - 38.0), 150.0 + 86.0 * k as f32),
                Vec2::splat(44.0),
            ),
            22.0,
            chat,
            22.0,
        ),
        (_, None) => (
            Rect::from_center_size(pos2(64.0, 30.0), vec2(92.0, 24.0)),
            12.0,
            chat,
            22.0,
        ),
    };
    // Out with a bounce, held, and back in with a wind-up.
    let q = if t < 1.15 {
        ease_out_back(t / 0.42)
    } else {
        1.0 - ease_in_back((t - 1.15) / 0.35)
    };
    if q <= 0.01 {
        return;
    }
    let lerp = |a: Pos2, b: Pos2| a + (b - a) * q;
    let blob = Rect::from_min_max(lerp(from.min, to.min), lerp(from.max, to.max));
    let screen = pen.rect(blob.min.x, blob.min.y, blob.max.x, blob.max.y);
    let radius = from_r + (to_r - from_r) * q.clamp(0.0, 1.0);
    pen.fill(
        screen.translate(vec2(0.0, 6.0 * pen.s)),
        radius,
        Color32::from_black_alpha(50),
    );
    if shape == CardShape::Chat {
        bubble(pen, screen, fill, st.won != Some(1));
    } else {
        pen.fill(screen, radius, fill);
    }
    pen.edge(screen, radius, 3.0, mix(fill, Color32::WHITE, 0.55));

    // Sparkles thrown off as it opens.
    let fly = ((t - 0.1) / 0.8).clamp(0.0, 1.0);
    if fly > 0.0 && fly < 1.0 {
        let c = to.center();
        let reach = to.width().max(to.height()) * 0.55;
        for i in 0..8 {
            let a = i as f32 * std::f32::consts::TAU / 8.0 + 0.3;
            let d = reach * ease_out_cubic(fly);
            let at = pen.at(c.x + a.cos() * d, c.y + a.sin() * d * 0.7);
            pen.sparkle(
                at,
                (14.0 - 4.0 * (i % 2) as f32) * (1.0 - fly as f32),
                if i % 2 == 0 {
                    Color32::WHITE
                } else {
                    kit.accent
                },
            );
        }
    }

    // The words pop in once it's open, and go with it.
    let words = if t < 1.15 {
        ease_out_back((t - 0.2) / 0.3)
    } else {
        q
    };
    let c = to.center();
    let wp = pen.zoom(c.x, c.y, words.max(0.0));
    if wp.s <= 0.0 {
        return;
    }
    let size = (to.height() * 0.32).min(56.0);
    wp.pill(
        wp.at(c.x, c.y - size * 0.55 - 8.0),
        caption,
        kit.font,
        15.0,
        to.width() - 40.0,
        ink,
        fill,
        vec2(12.0, 4.0),
    );
    if !word.is_empty() {
        wp.line_fit(
            wp.at(c.x, c.y + size * 0.45),
            Align2::CENTER_CENTER,
            &word,
            kit.font,
            size,
            to.width() - 56.0,
            0.45,
            ink,
        );
    }
}
