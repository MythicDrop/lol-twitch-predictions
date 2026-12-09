//! The Scoreboard: the live prediction as a meter, after a "love meter" sticker.
//! Shared by the main window, the setup screen's sample and the stream
//! overlay, in the palette picked in Settings.
//!
//! Read it by colour and shape first: a half dial of wedges fills from the
//! left in the first side's colour and from the right in the second's, and a
//! needle points at the split. A badge over it says who leads by how much.
//! The emblems sit at the dial's ends (🏆 💀, or ✅ ❌ on a kills or deaths
//! bet), ringed in their colour while lit; at the end only the winner stays
//! lit. Words are few: one pill in the middle (time left, LOCKED, FINAL), the
//! points in play and how many voted for each side.
//!
//! The badge's number rolls to new values (600 ms, rippling right to left
//! 40 ms apart), the needle and the wedges' split glide to a new share, and
//! the pot and vote tags count up, all on one curve (`Glide`, after ola) that
//! keeps its speed when a new value lands mid-move. Nothing animates while
//! nothing changes.

mod styles;

use crate::emoji::Slot;
use crate::theme::{self, Finish, Look};
use core_bot::bot::PredictionView;
use core_bot::store::Icons;
use egui::epaint::RectShape;
use egui::{
    Align2, Color32, ColorImage, CornerRadius, Mesh, Pos2, Rect, Sense, Shape, Stroke, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2,
};

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Side {
    pub label: String,
    pub users: u64,
    pub points: u64,
}

/// What chat bets on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    Win,
    Kills,
    Deaths,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Phase {
    /// No prediction: the card says why in its pill.
    Idle,
    Open { secs_left: u64,
    },
    Locked,
    Checking,
    Final { first_won: bool,
    },
    Refunded,
}

/// Everything the card shows.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Board {
    /// The question chat is voting on, written across the top.
    pub title: Option<String>,
    pub kind: Kind,
    /// The bet's N, for kills and deaths.
    pub n: Option<u32>,
    pub phase: Phase,
    pub sides: Option<[Side; 2]>,
    /// A finished kills or deaths bet: [your count, N].
    pub stat: Option<[u32; 2]>,
    /// The pill's words when idle.
    pub word: String,
    /// One quiet line under the pill: why it's idle, why it was refunded.
    pub note: Option<String>,
    /// Idle and fine, just waiting for a game: a dot in the pill breathes so
    /// the card reads as alive, not stuck.
    pub waiting: bool,
}

/// Win/Lose, or Yes/No for a kills or deaths bet.
pub fn is_stat(title: Option<&str>) -> bool {
    title.is_some_and(|t| {
        let t = t.trim_start();
        (t.starts_with("Will I get ") || t.starts_with("Will I die ")) && t.contains('+')
    })
}

/// Kills or deaths from the question, and its N.
pub fn kind_of(title: Option<&str>) -> (Kind, Option<u32>) {
    let Some(t) = title.filter(|t| is_stat(Some(t))) else { return (Kind::Win, None);
    };
    let n = t.split(|c: char| !c.is_ascii_digit()).find(|s| !s.is_empty()).and_then(|s| s.parse().ok());
    (if t.trim_start().starts_with("Will I die ") { Kind::Deaths } else { Kind::Kills }, n,
    )
}

/// The two answers, first choice first: the bot's own, or for older views
/// Win/Lose, or Yes/No for a kills or deaths bet.
pub fn labels(p: &PredictionView) -> [String; 2] {
    if let Some(l) = &p.labels {
        return l.clone();
    }
    let yes_no = match &p.outcomes {
        Some(o) => o.iter().any(|o| o.title.eq_ignore_ascii_case("yes")),
        None => is_stat(p.title.as_deref()),
    };
    if yes_no { ["Yes".into(), "No".into()] } else { ["Win".into(), "Lose".into()] }
}

/// Each side's bets from the prediction, when it has any to show.
pub fn sides(p: &PredictionView) -> Option<[Side; 2]> {
    if !["open", "locked", "awaiting", "won", "lost", "refunded"].contains(&p.state) {
        return None;
    }
    if p.state != "open" && p.outcomes.is_none() {
        return None;
    }
    let find = |t: String| {
        let o = p.outcomes.as_ref().and_then(|o| o.iter().find(|o| o.title.eq_ignore_ascii_case(&t)));
        Side { users: o.map_or(0, |o| o.users), points: o.map_or(0, |o| o.points), label: t,
        }
    };
    let [a, b] = labels(p);
    Some([find(a), find(b)])
}

/// 1234 -> "1.2K", like `Intl.NumberFormat('en', { notation: 'compact' })`.
pub fn compact(n: u64) -> String {
    let f = |v: f64, unit: &str| {
        let r = (v * 10.0).round() / 10.0;
        if r >= 1000.0 && unit != "B" {
            return None;
        }
        Some(if r.fract() == 0.0 { format!("{}{unit}", r as u64) } else { format!("{r:.1}{unit}") })
    };
    let n = n as f64;
    if n < 1000.0 {
        return format!("{}", n as u64);
    }
    f(n / 1e3, "K").or_else(|| f(n / 1e6, "M")).or_else(|| f(n / 1e9, "B")).unwrap_or_default()
}

/// A side's share as a whole percent. Rounding never shows 0% or 100% while
/// both sides have points: 99.8% reads 99%, not a sweep.
pub fn percent(x: f32) -> u32 {
    let p = (x * 100.0).round() as u32;
    if x > 0.0 && x < 1.0 { p.clamp(1, 99) } else { p }
}

/// 29650 -> "29,650".
pub fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

// ---------------------------------------------------------- rolling digits ---

const ROLL_SECS: f64 = 0.6;

// When a prediction ends: the losing side (or both, on a refund) fades to
// grey, the winner's emblem pops with one ring pulsing out, and its colour
// sweeps across the pot. Once a game, so it can take a beat.
const FADE_SECS: f64 = 0.3;
const POP_SECS: f64 = 0.45;
const PULSE_SECS: f64 = 0.7;
const SWEEP_DELAY: f64 = 0.15;
const SWEEP_SECS: f64 = 0.5;

fn ease_out_cubic(t: f64) -> f32 {
    let t = t.clamp(0.0, 1.0);
    (1.0 - (1.0 - t).powi(3)) as f32
}
const RIPPLE_SECS: f64 = 0.04;

/// A shown value that glides to each new target, after franciscop/ola (MIT,
/// `position` and `speed` in ola.js): a cubic from where it shows now, at the
/// speed it moves now, that lands on the target at rest after `ROLL_SECS`.
/// A new target mid-glide bends the motion instead of restarting it.
///
/// Two changes from ola: from rest (or slower than this) it sets off at
/// 3 × distance / time, which makes the cubic easeOutCubic, so it answers at
/// once rather than easing in; and it never shows a value past its target.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Glide {
    from: f64,
    to: f64,
    /// Speed at `t0`, in units per second.
    v: f64,
    t0: f64,
}

impl Glide {
    fn at_rest(value: f64) -> Self {
        Self { from: value, to: value, v: 0.0, t0: 0.0,
        }
    }

    /// The cubic's t² and t³ terms: ends on `to` at speed 0 after `ROLL_SECS`.
    fn terms(&self) -> (f64, f64) {
        let (d, v, s) = (self.to - self.from, self.v, ROLL_SECS);
        ((3.0 * d - 2.0 * v * s) / (s * s), (v * s - 2.0 * d) / (s * s * s),
        )
    }

    fn at(&self, now: f64) -> f64 {
        let t = (now - self.t0).max(0.0);
        if t >= ROLL_SECS {
            return self.to;
        }
        let (b, c) = self.terms();
        let x = self.from + self.v * t + b * t * t + c * t * t * t;
        // Past the target (a fast glide turned onto a near one): hold it.
        if (self.to - x) * (self.to - self.from) < 0.0 { self.to } else { x }
    }

    fn speed(&self, now: f64) -> f64 {
        let t = now - self.t0;
        if t < 0.0 || t >= ROLL_SECS {
            return 0.0;
        }
        let (b, c) = self.terms();
        self.v + 2.0 * b * t + 3.0 * c * t * t
    }

    /// Heads for `to` from wherever it shows at `now`, setting off at `start`.
    fn set(&mut self, to: f64, now: f64, start: f64) {
        if to == self.to {
            return;
        }
        let (from, carried) = (self.at(now), self.speed(now));
        let kick = 3.0 * (to - from) / ROLL_SECS;
        // Already heading there faster: keep that speed. Heading away: keep
        // it too and turn (ola). Slower or still: set off like easeOutCubic.
        let v = if carried * kick < 0.0 || carried.abs() > kick.abs() { carried } else { kick };
        *self = Self { from, to, v, t0: if carried == 0.0 { start } else { now },
        };
    }

    fn moving(&self, now: f64) -> bool {
        self.from != self.to && now < self.t0 + ROLL_SECS
    }
}

/// Shows a count that counts up to `n`. A lower count (a new prediction)
/// is shown at once: counting down would read as votes taken back.
fn count(g: &mut Glide, n: u64, now: f64, animate: bool) -> u64 {
    let n = n as f64;
    if animate && n > g.to {
        g.set(n, now, now);
    } else if n != g.to {
        *g = Glide::at_rest(n);
    }
    g.at(now).round() as u64
}

/// One display number whose digits roll to their new values.
#[derive(Default)]
struct Roll {
    text: String,
    /// Per digit place, left to right.
    digits: Vec<Glide>,
}

impl Roll {
    fn set(&mut self, text: &str, now: f64, animate: bool) {
        if self.text == text {
            return;
        }
        let new: Vec<f64> = text.chars().filter_map(|c| c.to_digit(10)).map(f64::from).collect();
        let n = new.len();
        // Each place carries on from where (and how fast) it shows now,
        // matched from the right, so 9 -> 10 still rolls. Places at rest
        // ripple off right to left.
        let old = std::mem::take(&mut self.digits);
        self.digits = new
            .iter()
            .enumerate()
            .map(|(i, &to)| {
                let from_right = n - 1 - i;
                if !animate {
                    return Glide::at_rest(to);
                }
                let mut g = old.len().checked_sub(from_right + 1).map_or(Glide::at_rest(0.0), |j| old[j]);
                g.set(to, now, now + from_right as f64 * RIPPLE_SECS);
                g
            })
            .collect();
        self.text = text.to_string();
    }

    fn moving(&self, now: f64) -> bool {
        self.digits.iter().any(|g| g.moving(now))
    }

    /// Draws the number centred on `center` by its visual weight: digits at
    /// `size`, anything else (%, /) smaller and hung from the digits' top,
    /// and the whole placed so the area-weighted middle of the ink, not the
    /// box, sits on `center`. Digits roll inside their own ink height, so a
    /// rolling one never shows above or below the number.
    fn paint(&self, painter: &egui::Painter, center: Pos2, size: f32, color: Color32, now: f64, look: &Look,
    ) {
        let font = look.card_font(size);
        let small = look.card_font(size * 0.55);
        let digit = painter.layout_no_wrap("0".into(), font.clone(), color);
        let (digit_w, line_h) = (digit.size().x, digit.size().y);
        // The digits' ink, top to bottom, inside their line.
        let ink = if digit.mesh_bounds.is_positive() { digit.mesh_bounds } else { Rect::from_min_size(Pos2::ZERO, digit.size()) };
        // Each glyph: its advance, and its ink box relative to (pen x, digit line top).
        let glyphs: Vec<(char, f32, Rect)> = self
            .text
            .chars()
            .map(|c| {
                if c.is_ascii_digit() {
                    (c, digit_w, Rect::from_min_max(pos2(0.0, ink.min.y), pos2(digit_w, ink.max.y)),
                    )
                } else {
                    let g = painter.layout_no_wrap(c.to_string(), small.clone(), color);
                    let b = if g.mesh_bounds.is_positive() { g.mesh_bounds } else { Rect::NOTHING };
                    // Hung from the digits' top: its own ink top meets theirs.
                    let dy = ink.min.y - b.min.y;
                    (c, g.size().x, if b.is_positive() { b.translate(vec2(0.0, dy)) } else { Rect::NOTHING },
                    )
                }
            })
            .collect();
        // Area-weighted middle of the ink.
        let (mut x, mut sum, mut mx, mut my) = (0.0, 0.0, 0.0, 0.0);
        for (_, adv, b) in &glyphs {
            if b.is_positive() {
                let a = b.area();
                sum += a;
                mx += (x + b.center().x) * a;
                my += b.center().y * a;
            }
            x += adv;
        }
        let (mx, my) = if sum > 0.0 { (mx / sum, my / sum) } else { (x / 2.0, line_h / 2.0) };
        let left = center.x - mx;
        let top = center.y - my;
        let mut x = left;
        let mut k = 0;
        for (c, adv, b) in &glyphs {
            if let Some(g) = c.is_ascii_digit().then(|| self.digits.get(k)).flatten() {
                k += 1;
                let v = g.at(now) as f32;
                let clip = Rect::from_min_max(pos2(x, top + ink.min.y - 1.0), pos2(x + digit_w, top + ink.max.y + 1.0),
                );
                let p = painter.with_clip_rect(clip.intersect(painter.clip_rect()));
                let lo = v.floor();
                for d in [lo, lo + 1.0] {
                    if !(0.0..=9.0).contains(&d) {
                        continue;
                    }
                    let y = top + (d - v) * line_h;
                    if (y - top).abs() < line_h {
                        p.text(pos2(x, y), Align2::LEFT_TOP, format!("{}", d as u8), font.clone(), color,
                        );
                    }
                }
            } else if b.is_positive() {
                let g = painter.layout_no_wrap(c.to_string(), small.clone(), color);
                let gb = g.mesh_bounds;
                painter.galley(pos2(x, top + b.min.y - gb.min.y), g, color);
            }
            x += adv;
        }
    }
}

// --------------------------------------------------------------- the card ---

/// The card's fill, as a small picture egui stretches with linear filtering:
/// its colour top to bottom.
fn fill_picture(size: [usize; 2], top: Color32, low: Color32) -> ColorImage {
    let [w, h] = size;
    let mut px = Vec::with_capacity(w * h * 4);
    for j in 0..h {
        let c = theme::lerp_color(top, low, (j as f32 + 0.5) / h as f32);
        for _ in 0..w {
            px.extend([c.r(), c.g(), c.b(), 255]);
        }
    }
    ColorImage::from_rgba_unmultiplied(size, &px)
}

/// The size the card is laid out at; it scales to fit.
const NOMINAL: Vec2 = Vec2::new(388.0, 506.0);
/// Between games only the dial, the row and one note show, so the card ends
/// under the note.
const IDLE_HEIGHT: f32 = 440.0;

/// The card's shape for `b`, as width over height.
pub fn aspect(b: &Board) -> f32 {
    NOMINAL.x / height(b)
}

fn height(b: &Board) -> f32 {
    if b.phase == Phase::Idle { IDLE_HEIGHT } else { NOMINAL.y }
}

/// The meter: a half dial of WEDGES wedges around (CX, CY), from RI to RO.
const CX: f32 = 194.0;
const CY: f32 = 232.0;
const RO: f32 = 168.0;
const RI: f32 = 92.0;
/// The half disc inside the dial, where the leading share is written.
const HUB: f32 = 84.0;
/// The row under the dial: the two emblems and the word pill, clear of the hub.
const ROW_Y: f32 = 304.0;
const WEDGES: usize = 10;

/// An annulus sector from angle `a0` to `a1` (radians, counter-clockwise
/// from the right, y up), as points around its edge.
fn sector(c: Pos2, a0: f32, a1: f32, ro: f32, ri: f32) -> Vec<Pos2> {
    let steps = (((a0 - a1).abs() / (std::f32::consts::PI / 72.0)).ceil() as usize).max(2);
    let at = |a: f32, r: f32| pos2(c.x + r * a.cos(), c.y - r * a.sin());
    let outer = (0..=steps).map(|i| at(a0 + (a1 - a0) * i as f32 / steps as f32, ro));
    let inner = (0..=steps).rev().map(|i| at(a0 + (a1 - a0) * i as f32 / steps as f32, ri));
    outer.chain(inner).collect()
}

/// Fills a sector made by `sector` (its outer arc, then its inner arc back).
fn fill_sector(painter: &egui::Painter, pts: &[Pos2], color: Color32) {
    let n = pts.len() / 2;
    let mut m = Mesh::default();
    for p in pts {
        m.colored_vertex(*p, color);
    }
    for i in 0..n - 1 {
        let (o0, o1, i1, i0) = (i as u32, i as u32 + 1, (2 * n - 2 - i) as u32, (2 * n - 1 - i) as u32,
        );
        m.add_triangle(o0, o1, i1);
        m.add_triangle(o0, i1, i0);
    }
    painter.add(Shape::mesh(m));
}

/// A pill centred on `c`: fill, and a 2 pt edge.
/// Every digit gets the widest digit's slot, so a counting number never
/// shifts sideways; other characters keep their own width.
fn tabular_width(painter: &egui::Painter, text: &str, font: &egui::FontId) -> f32 {
    let slot = digit_slot(painter, font);
    text.chars()
        .map(|c| {
            if c.is_ascii_digit() { slot } else { painter.layout_no_wrap(c.to_string(), font.clone(), Color32::WHITE).size().x
            }
        })
        .sum()
}

fn digit_slot(painter: &egui::Painter, font: &egui::FontId) -> f32 {
    ('0'..='9').map(|d| {
            painter.layout_no_wrap(d.to_string(), font.clone(), Color32::WHITE).size().x
        }).fold(0.0, f32::max)
}

/// Draws `text` in tabular digits from `left`, its line top at `top`.
fn paint_tabular(painter: &egui::Painter, text: &str, font: &egui::FontId, color: Color32, left: f32, top: f32,
) {
    let slot = digit_slot(painter, font);
    let mut x = left;
    for c in text.chars() {
        let g = painter.layout_no_wrap(c.to_string(), font.clone(), color);
        let w = g.size().x;
        let adv = if c.is_ascii_digit() { slot } else { w };
        painter.galley(pos2(x + (adv - w) / 2.0, top), g, color);
        x += adv;
    }
}

/// `size`, or smaller so text `natural` wide at `size` fits in `room`. Text
/// width scales with its size, so this fits in one step; 2% spare covers
/// rounding in glyph advances.
fn fit(size: f32, natural: f32, room: f32) -> f32 {
    if natural > room && natural > 0.0 { size * room / natural * 0.98 } else { size }
}

/// How wide `Roll::paint` draws `text` at `size`: digits in the width of a
/// 0, anything else at the smaller size.
fn roll_width(painter: &egui::Painter, text: &str, size: f32, look: &Look) -> f32 {
    let digit = painter.layout_no_wrap("0".into(), look.card_font(size), Color32::WHITE).size().x;
    text.chars()
        .map(|c| {
            if c.is_ascii_digit() { digit } else { painter.layout_no_wrap(c.to_string(), look.card_font(size * 0.55), Color32::WHITE).size().x
            }
        })
        .sum()
}

/// The widest the word pill's words can be: the pill stays between the two
/// emblems at their biggest (popping at 1.16 times), with 8 pt to spare.
const PILL_ROOM: f32 = NOMINAL.x - 2.0 * (52.0 + 44.0 * 1.16 + 8.0) - 40.0;
/// The widest a vote count can be: its tag (24 pt wider) stays 8 pt inside the card.
const TAG_ROOM: f32 = 2.0 * (52.0 - 8.0) - 24.0;
/// The widest the dial's number can be inside the hub.
const HUB_ROOM: f32 = 2.0 * HUB - 44.0;

fn chip(painter: &egui::Painter, c: Pos2, size: Vec2, fill: Color32, edge: Stroke) -> Rect {
    let r = Rect::from_center_size(c, size);
    let round = CornerRadius::same((r.height() / 2.0).min(255.0) as u8);
    painter.rect_filled(r, round, fill);
    painter.rect_stroke(r, round, edge, egui::StrokeKind::Inside);
    r
}

/// The Cute finish's sticker edge: near-white, a little see-through.
const STICKER: Color32 = Color32::from_rgba_premultiplied(242, 242, 242, 242);
/// The Glass finish: how much of the card's colour, and of its parts'
/// (pills, rings, hub), covers what's behind the overlay.
const GLASS_CARD: f32 = 0.58;
const GLASS_PARTS: f32 = 0.72;

/// The light across the top of a Glass card: white fading out by the middle,
/// as a small picture egui stretches over the card.
fn sheen_picture() -> ColorImage {
    let (w, h) = (4, 64);
    let mut px = Vec::with_capacity(w * h * 4);
    for j in 0..h {
        let t = (j as f32 + 0.5) / h as f32;
        let a = (0.20 * (1.0 - t / 0.55).max(0.0) * 255.0).round() as u8;
        for _ in 0..w {
            px.extend([255, 255, 255, a]);
        }
    }
    ColorImage::from_rgba_unmultiplied([w, h], &px)
}

/// Points around a rounded rectangle, clockwise from the top left corner's
/// end, closed: for the Cute finish's stitching.
fn rounded_path(r: Rect, radius: f32) -> Vec<Pos2> {
    let radius = radius.min(r.width() / 2.0).min(r.height() / 2.0);
    let pi = std::f32::consts::PI;
    let corners = [
        (pos2(r.right() - radius, r.top() + radius), -pi / 2.0),
        (pos2(r.right() - radius, r.bottom() - radius), 0.0),
        (pos2(r.left() + radius, r.bottom() - radius), pi / 2.0),
        (pos2(r.left() + radius, r.top() + radius), pi),
    ];
    let mut pts = Vec::new();
    for (c, a0) in corners {
        for i in 0..=12 {
            let a = a0 + pi / 2.0 * i as f32 / 12.0;
            pts.push(pos2(c.x + radius * a.cos(), c.y + radius * a.sin()));
        }
    }
    pts.push(pts[0]);
    pts
}

/// What the card shows on this frame, for either shape.
struct State {
    total: u64,
    share: [Option<f32>; 2],
    shown_total: u64,
    shown_votes: [u64; 2],
    users: [u64; 2],
    /// Running, locked or being checked.
    live: bool,
    /// The winning side, at the end.
    won: Option<usize>,
    /// Neither side lit: idle, or refunded.
    grey: bool,
    /// Seconds since it ended in front of the viewer; never, if it was
    /// already over when first shown.
    since: f64,
    /// How far a side going dark has faded, over `FADE_SECS`.
    fade: f32,
    /// The first side's share as shown: it glides to a new value.
    first: f32,
    stat: bool,
}

impl State {
    /// How lit side `k` shows: both while it runs, the winner at the end.
    fn glow(&self, k: usize) -> f32 {
        if self.live || self.won == Some(k) {
            1.0
        } else {
            1.0 - self.fade
        }
    }

    /// The badge: who leads and by how much, or the count at the end.
    fn badge(&self, b: &Board) -> Option<(String, usize)> {
        match (self.won, self.live) {
            _ if self.stat && self.won.is_some() => b
                .stat
                .map(|[v, n]| (format!("{v} / {n}"), self.won.unwrap_or(0))),
            (Some(w), _) => self.share[w].map(|x| (format!("{}%", percent(x)), w)),
            (None, true) => {
                let lead = usize::from(self.share[1].unwrap_or(0.0) > self.share[0].unwrap_or(0.0));
                self.share[lead].map(|x| (format!("{}%", percent(x)), lead))
            }
            _ => None,
        }
    }

    /// The points pill (its icon, the number, the winning side) and the
    /// quiet line: the pot while it runs, the payout, the points handed
    /// back, or only the line.
    #[allow(clippy::type_complexity)]
    fn pot(&self, b: &Board) -> (Option<(Option<Slot>, u64, Option<usize>)>, Option<String>) {
        let mut note = b.note.clone();
        let pot = match (&b.phase, &b.sides) {
            (Phase::Final { .. }, Some(sd)) => {
                let w = self.won.unwrap_or(0);
                if sd[w].users == 0 {
                    note = Some(format!("Nobody picked {}", sd[w].label));
                    None
                } else {
                    Some((Some(Slot::Points), self.shown_total, Some(w)))
                }
            }
            (Phase::Refunded, Some(_)) if self.total > 0 => Some((None, self.shown_total, None)),
            (_, Some(_)) if self.live => Some((Some(Slot::Points), self.shown_total, None)),
            _ => None,
        };
        (pot, note)
    }
}

/// The word in the middle: time left, LOCKED, FINAL, or why it's idle.
fn word_of(b: &Board) -> String {
    match &b.phase {
        Phase::Idle => b.word.to_uppercase(),
        Phase::Open { secs_left } => format!("{}:{:02}", secs_left / 60, secs_left % 60),
        Phase::Locked => "LOCKED".into(),
        Phase::Checking => "CHECKING".into(),
        Phase::Final { .. } => "FINAL".into(),
        Phase::Refunded => "REFUNDED".into(),
    }
}

/// The Bar shape's size: a wide strip, laid out at this size and scaled to fit.
const BAR: Vec2 = Vec2::new(640.0, 176.0);
/// The bar's emblems, and the column between them for the words and the bar.
const BAR_EMBLEM_X: f32 = 66.0;
const BAR_COL: [f32; 2] = [128.0, 512.0];
const BAR_TRACK: [f32; 2] = [56.0, 104.0];
const BAR_ROW_Y: f32 = 144.0;

/// The Bar shape as width over height.
pub fn bar_aspect() -> f32 {
    BAR.x / BAR.y
}

/// The overlay's card as width over height, in its shape.
pub fn shape_aspect(b: &Board, look: &Look) -> f32 {
    match look.shape {
        theme::CardShape::Dial => aspect(b),
        theme::CardShape::Bar => bar_aspect(),
        shape => {
            let n = styles::size(shape);
            n.x / n.y
        }
    }
}

/// The overlay's size at 100% in its shape: the stream window opens at it.
pub fn natural_size(shape: theme::CardShape) -> Vec2 {
    styles::size(shape)
}

/// A drawn style's own colours: its card, its words, and each side.
pub fn signature(shape: theme::CardShape) -> (Color32, Color32, [Color32; 2]) {
    styles::signature(shape)
}

/// A style's own font.
pub fn own_font(shape: theme::CardShape) -> core_bot::store::Font {
    styles::own_font(shape)
}

/// How long the overlay stays up after a prediction locks, when it hides
/// during the game.
pub const AFTER_LOCK_SECS: f64 = 5.0;
/// The overlay's way in and out: a reveal from the left edge, and a wipe off
/// to the right, like the result wipe's own exit.
pub const ENTER_SECS: f64 = 0.8;
pub const EXIT_SECS: f64 = 0.7;

/// Whether the overlay's card is up, for a streamer who has it hide during
/// the game: up while a prediction is open, `AFTER_LOCK_SECS` after it
/// locks, and the hold once the result is in; down when idle.
#[derive(Default)]
pub struct Presence {
    /// Which stretch it's in (open, locked, ended, idle), and when that
    /// stretch was first seen.
    stretch: Option<u8>,
    seen: f64,
    shown: bool,
    /// When it last came up or went down, if it moved since it first showed.
    edge: Option<f64>,
}

/// Where the card is in coming and going.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reveal {
    pub shown: bool,
    /// How far through its last move, 0 to 1 (1 when it hasn't moved),
    /// and how long ago that move began (forever when it hasn't).
    pub moved: f32,
    pub secs: f64,
    /// Seconds until it moves by itself, if it will.
    pub next: Option<f64>,
}

impl Presence {
    /// Moved on to `now` for a card in `phase`; `hold` is how long the
    /// result stays up. With `hide` off it is always up.
    pub fn update(&mut self, phase: &Phase, now: f64, hide: bool, hold: f64) -> Reveal {
        let stretch = match phase {
            Phase::Open { .. } => 0,
            Phase::Locked | Phase::Checking => 1,
            Phase::Final { .. } | Phase::Refunded => 2,
            Phase::Idle => 3,
        };
        let first = self.stretch.is_none();
        if self.stretch != Some(stretch) {
            self.stretch = Some(stretch);
            self.seen = now;
        }
        let left = match stretch {
            1 => Some(self.seen + AFTER_LOCK_SECS - now),
            2 => Some(self.seen + hold - now),
            _ => None,
        };
        let want = !hide || stretch == 0 || left.is_some_and(|l| l > 0.0);
        if first {
            // Up from the start comes in; down from the start just isn't there.
            self.shown = want;
            self.edge = want.then_some(now);
        } else if want != self.shown {
            self.shown = want;
            self.edge = Some(now);
        }
        let secs = if self.shown { ENTER_SECS } else { EXIT_SECS };
        let since = self.edge.map_or(f64::INFINITY, |e| now - e);
        let moved = (since / secs).clamp(0.0, 1.0) as f32;
        let next = if hide && self.shown {
            left.filter(|l| *l > 0.0)
        } else {
            None
        };
        Reveal {
            shown: self.shown,
            moved,
            secs: since,
            next,
        }
    }
}

impl Reveal {
    /// The part of `rect` showing: growing from the left edge as it comes
    /// in, shrinking off to the right as it goes.
    pub fn clip(&self, rect: Rect) -> Rect {
        let w = rect.width() * ease_out_cubic(f64::from(self.moved));
        if self.shown {
            Rect::from_min_max(rect.min, pos2(rect.left() + w, rect.bottom()))
        } else {
            Rect::from_min_max(pos2(rect.left() + w, rect.top()), rect.max)
        }
    }

    /// How opaque the card is.
    pub fn opacity(&self) -> f32 {
        let m = ease_out_cubic(f64::from(self.moved));
        if self.shown { m } else { 1.0 - m }
    }

    /// Still moving in or out.
    pub fn moving(&self) -> bool {
        self.moved < 1.0
    }
}

#[derive(Default)]
pub struct Scoreboard {
    /// The badge's number.
    roll: Roll,
    /// The first side's share the needle shows.
    needle: Glide,
    /// The points in play, and how many picked each side, as shown.
    pot: Glide,
    votes: [Glide; 2],
    /// When the prediction ended on screen (paid out or refunded), if it
    /// ended while shown; and whether it was running on the frame before.
    ended: Option<f64>,
    was_live: bool,
    painted: bool,
    texture: Option<([Color32; 2], TextureHandle)>,
    sheen: Option<TextureHandle>,
    /// The first side's share over this prediction, for the styles that
    /// chart it.
    trail: styles::Trail,
}

impl Scoreboard {
    /// Draws `b` filling `rect`, in `look`'s colours, shape and finish, with
    /// the streamer's icons.
    pub fn show(&mut self, ui: &mut Ui, rect: Rect, b: &Board, look: &Look, icons: &Icons) {
        self.show_coming(ui, rect, b, look, icons, None);
    }

    /// As `show`, coming and going as `reveal` says: each style in its own
    /// way. Gone, it's still drawn, unseen, so its counts and the result's
    /// wipe carry on.
    pub fn show_coming(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        b: &Board,
        look: &Look,
        icons: &Icons,
        reveal: Option<Reveal>,
    ) {
        if reveal.is_some_and(|rv| !rv.shown && !rv.moving()) {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
            child.multiply_opacity(0.0);
            self.show_coming(&mut child, rect, b, look, icons, None);
            return;
        }
        match look.shape {
            theme::CardShape::Dial | theme::CardShape::Bar => {
                // Revealed from the left, wiped off to the right.
                if let Some(rv) = reveal.filter(Reveal::moving) {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                    child.set_clip_rect(rv.clip(rect).intersect(ui.clip_rect()));
                    child.multiply_opacity(rv.opacity());
                    self.show_coming(&mut child, rect, b, look, icons, None);
                } else if look.shape == theme::CardShape::Dial {
                    self.show_dial(ui, rect, b, look, icons);
                } else {
                    self.show_bar(ui, rect, b, look, icons);
                }
            }
            _ => self.show_style(ui, rect, b, look, icons, reveal),
        }
    }

    /// Counts, shares and the end, moved on to `now`.
    fn state(&mut self, b: &Board, now: f64, animate: bool) -> State {
        let total = b.sides.as_ref().map_or(0, |s| s[0].points + s[1].points);
        let share = [0, 1].map(|k| {
            b.sides
                .as_ref()
                .filter(|_| total > 0)
                .map(|s| s[k].points as f32 / total as f32)
        });
        let shown_total = count(&mut self.pot, total, now, animate);
        let users = [0, 1].map(|k| b.sides.as_ref().map_or(0, |s| s[k].users));
        let shown_votes = [0, 1].map(|k| count(&mut self.votes[k], users[k], now, animate));
        let live = matches!(
            b.phase,
            Phase::Open { .. } | Phase::Locked | Phase::Checking
        );
        let won = match b.phase {
            Phase::Final { first_won } => Some(usize::from(!first_won)),
            _ => None,
        };
        let grey = !live && won.is_none();
        let over = won.is_some() || b.phase == Phase::Refunded;
        if !over {
            self.ended = None;
        } else if animate && self.was_live && self.ended.is_none() {
            self.ended = Some(now);
        }
        self.was_live = live;
        let since = self.ended.map_or(f64::INFINITY, |t0| now - t0);
        let fade = ease_out_cubic(since / FADE_SECS);
        let target = if grey { 0.5 } else { share[0].unwrap_or(0.5) };
        if animate {
            self.needle.set(f64::from(target), now, now);
        } else {
            self.needle = Glide::at_rest(f64::from(target));
        }
        let first = self.needle.at(now) as f32;
        State {
            total,
            share,
            shown_total,
            shown_votes,
            users,
            live,
            won,
            grey,
            since,
            fade,
            first,
            stat: b.kind != Kind::Win,
        }
    }

    /// The card itself under everything, in its finish: Solid, Glass (see-
    /// through, lit across the top) or Cute (a sticker: thick white edge and
    /// stitching just inside it).
    fn card(&mut self, ui: &Ui, painter: &egui::Painter, frame: Rect, s: f32, look: &Look) {
        if self.texture.as_ref().is_none_or(|(k, _)| *k != look.card) {
            let image = fill_picture([4, 64], look.card[0], look.card[1]);
            match &mut self.texture {
                Some((k, t)) => {
                    t.set(image, TextureOptions::LINEAR);
                    *k = look.card;
                }
                None => {
                    self.texture = Some((
                        look.card,
                        ui.ctx()
                            .load_texture("scoreboard", image, TextureOptions::LINEAR),
                    ))
                }
            }
        }
        let radius = CornerRadius::same((30.0 * s).min(255.0) as u8);
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        let glass = look.finish == Finish::Glass;
        let tint = if glass {
            Color32::WHITE.gamma_multiply(GLASS_CARD)
        } else {
            Color32::WHITE
        };
        if let Some((_, tex)) = &self.texture {
            painter.add(RectShape::filled(frame, radius, tint).with_texture(tex.id(), uv));
        }
        match look.finish {
            Finish::Solid => {
                painter.rect_stroke(
                    frame,
                    radius,
                    Stroke::new(2.0 * s, look.rim),
                    egui::StrokeKind::Inside,
                );
            }
            Finish::Glass => {
                let sheen = self.sheen.get_or_insert_with(|| {
                    ui.ctx().load_texture(
                        "scoreboard-sheen",
                        sheen_picture(),
                        TextureOptions::LINEAR,
                    )
                });
                painter.add(
                    RectShape::filled(frame, radius, Color32::WHITE).with_texture(sheen.id(), uv),
                );
                // A thin light edge all round, brighter where light would
                // catch the top of a pane of glass.
                painter.rect_stroke(
                    frame,
                    radius,
                    Stroke::new(1.5 * s, theme::wash(0.22)),
                    egui::StrokeKind::Inside,
                );
                let top = Rect::from_min_max(
                    frame.min,
                    pos2(frame.right(), frame.top() + frame.height() * 0.35),
                );
                painter
                    .with_clip_rect(top.intersect(painter.clip_rect()))
                    .rect_stroke(
                        frame,
                        radius,
                        Stroke::new(1.5 * s, theme::wash(0.60)),
                        egui::StrokeKind::Inside,
                    );
            }
            Finish::Cute => {
                painter.rect_stroke(
                    frame,
                    radius,
                    Stroke::new(6.0 * s, STICKER),
                    egui::StrokeKind::Inside,
                );
                let inner = frame.shrink(12.0 * s);
                let path = rounded_path(inner, 20.0 * s);
                painter.extend(Shape::dashed_line(
                    &path,
                    Stroke::new(2.5 * s, theme::wash(0.30)),
                    9.0 * s,
                    7.0 * s,
                ));
            }
        }
    }

    /// Sparkles on a Cute card's top corners; they pop with the winner.
    fn sparkles(ui: &Ui, at: impl Fn(f32, f32) -> Pos2, s: f32, st: &State, width: f32) {
        let pop = if st.since < POP_SECS {
            1.0 + 0.3 * (std::f64::consts::PI * st.since / POP_SECS).sin() as f32
        } else {
            1.0
        };
        crate::emoji::paint_text(ui, "✨", at(20.0, 20.0), 32.0 * pop * s, false);
        crate::emoji::paint_text(ui, "✨", at(width - 18.0, 18.0), 22.0 * pop * s, false);
    }

    /// The half dial on a tall card.
    fn show_dial(&mut self, ui: &mut Ui, rect: Rect, b: &Board, look: &Look, icons: &Icons) {
        let now = ui.input(|i| i.time);
        let animate = self.painted;
        self.painted = true;
        let size = vec2(NOMINAL.x, height(b));
        let s = (rect.width() / size.x).min(rect.height() / size.y);
        // Pinned to the top, so on stream the card grows downward and never jumps.
        let frame = Rect::from_min_size(pos2(rect.center().x - size.x * s / 2.0, rect.top()), size * s,
        );
        let at = |x: f32, y: f32| pos2(frame.left() + x * s, frame.top() + y * s);
        let painter = ui.painter_at(rect);
        let hues = look.sides;
        let st = self.state(b, now, animate);
        let stat = st.stat;
        let emblems = if stat { [Slot::Yes, Slot::No] } else { [Slot::Win, Slot::Lose] };
        let glow = |k: usize| st.glow(k);
        let (glass, cute) = (look.finish == Finish::Glass, look.finish == Finish::Cute);
        // Glass: the card's parts let some of the game through too.
        let part = |c: Color32| {
            if glass {
                c.gamma_multiply(GLASS_PARTS)
            } else {
                c
            }
        };
        // Cute: every pill and ring gets the sticker's white edge.
        let edge = |c: Color32| {
            if cute {
                Stroke::new(3.5 * s, STICKER)
            } else {
                Stroke::new(2.0 * s, c)
            }
        };

        self.card(ui, &painter, frame, s, look);

        // The meter: the first side fills from the left, the second from the right.
        let c = at(CX, CY);
        let pi = std::f32::consts::PI;
        let first = st.first;
        let split = pi * (1.0 - first);
        let behind = part(theme::lerp_color(look.card[0], look.card[1], 0.35));
        fill_sector(&painter, &sector(c, pi, 0.0, (RO + 12.0) * s, (RO + 2.0) * s),
            if cute {
                STICKER
            } else {
                behind.blend(look.rim)
            },
        );
        for k in 0..WEDGES {
            let a0 = pi * (1.0 - k as f32 / WEDGES as f32);
            let a1 = pi * (1.0 - (k + 1) as f32 / WEDGES as f32);
            let left = (a0 + a1) / 2.0 > split;
            let side = usize::from(!left);
            // Deeper towards the needle.
            let t = if left {
                (k as f32 / WEDGES as f32) / first.max(0.01)
            } else {
                ((k + 1) as f32 / WEDGES as f32 - first) / (1.0 - first).max(0.01)
            };
            let on = theme::lerp_color(behind, hues[side].fill, 0.55 + 0.45 * t.min(1.0));
            let color = theme::lerp_color(behind.blend(look.off[k % 2]), on, glow(side));
            let pts = sector(c, a0, a1, RO * s, RI * s);
            fill_sector(&painter, &pts, color);
            painter.add(Shape::closed_line(pts, Stroke::new(3.0 * s, part(look.sep)),
            ));
        }
        // On a refund the needle fades out with the colours.
        let needle = if st.grey { 1.0 - st.fade } else { 1.0 };
        if needle > 0.0 {
            // Across the wedges only, so it never crosses the number in the hub.
            let on = |r: f32| pos2(c.x + r * s * split.cos(), c.y - r * s * split.sin());
            let (root, tip) = (on(RI - 2.0), on(RO - 14.0));
            for (w, color) in [(16.0, look.sep.gamma_multiply(needle)), (9.0, Color32::WHITE.gamma_multiply(needle)),
            ] {
                painter.line_segment([root, tip], Stroke::new(w * s, color));
                painter.circle_filled(root, w * s / 2.0, color);
                painter.circle_filled(tip, w * s / 2.0, color);
            }
        }
        // The question across the top, cut short with an ellipsis if it's
        // long; on a Cute card, clear of the sparkles in its corners.
        if let Some(t) = &b.title {
            let mut job = egui::text::LayoutJob::simple_singleline(t.clone(), look.card_font(30.0 * s), look.text,
            );
            let room = NOMINAL.x - 48.0 - if cute { 48.0 } else { 0.0 };
            job.wrap = egui::text::TextWrapping { max_width: room * s, max_rows: 1, break_anywhere: true, overflow_character: Some('…'),
            };
            let g = painter.layout_job(job);
            let font = look.card_font(30.0 * s);
            painter.galley(pos2(c.x - g.size().x / 2.0, theme::cap_top(&painter, &font, at(CX, 30.0).y),
                ), g, look.text,
            );
        }
        let hub = sector(c, pi, 0.0, HUB * s, 0.0);
        fill_sector(&painter, &hub, part(look.hub));
        painter.add(Shape::closed_line(hub,
            if cute {
                Stroke::new(3.5 * s, STICKER)
            } else {
                Stroke::new(3.0 * s, look.pill_rim)
            },
        ));
        if stat {
            let icon = if b.kind == Kind::Kills { Slot::Kills } else { Slot::Deaths };
            icon.paint_at(ui, icons, at(CX, CY - 62.0), 26.0 * s, false);
        }
        // The number sits higher in the hub when an icon shares it with nothing above.
        let mid = at(CX, if stat { CY - 26.0 } else { CY - 36.0 });

        // The badge over the dial: who leads and by how much, or the count at the end.
        if let Some((text, k)) = st.badge(b) {
            self.roll.set(&text, now, animate);
            // In the leader's colour where it stands out on the hub (3:1, large
            // text in WCAG), else in the card's words colour.
            let ink = if theme::contrast(hues[k].fill, look.hub) >= 3.0 { hues[k].fill } else { look.text };
            let size = if stat { 44.0 } else { 58.0 } * s;
            let size = fit(size, roll_width(&painter, &text, size, look), HUB_ROOM * s);
            // Clipped to the hub, so digits rolling in never show below the dial.
            let hub_box = Rect::from_min_max(pos2(c.x - HUB * s, c.y - HUB * s), pos2(c.x + HUB * s, c.y - 3.0 * s),
            );
            self.roll.paint(&painter.with_clip_rect(hub_box.intersect(painter.clip_rect())), mid, size, ink, now, look,
            );
        } else if let (true, Some(n)) = (stat, b.n) {
            // Before a kills or deaths bet: its N where the badge goes.
            let t = format!("{n}+");
            let w = painter.layout_no_wrap(t.clone(), look.card_font(44.0 * s), look.text).size().x;
            theme::text(&painter, mid, Align2::CENTER_CENTER, t, look.card_font(fit(44.0 * s, w, HUB_ROOM * s)), look.text,
            );
        }

        // The two emblems at the dial's ends, ringed in their side's colour when lit.
        for (k, &slot) in emblems.iter().enumerate() {
            let x = if k == 0 { 52.0 } else { NOMINAL.x - 52.0 };
            self.emblem(ui, &painter, at(x, ROW_Y), s, k, &st, look, icons, slot);
        }

        // The word in the middle.
        let word = word_of(b);
        // Big enough to read when the overlay is shrunk to half size.
        let breathe = b.phase == Phase::Idle && b.waiting;
        let dot = if breathe { 18.0 * s } else { 0.0 };
        // Smaller where a long word or a wide font would reach the emblems.
        let natural = painter.layout_no_wrap(word.clone(), look.card_font(36.0 * s), look.text).size().x;
        let font = look.card_font(fit(36.0 * s, natural, PILL_ROOM * s - dot));
        let g = painter.layout_no_wrap(word.clone(), font.clone(), look.text);
        let pill = chip(&painter, at(CX, ROW_Y), vec2(g.size().x + 40.0 * s + dot, 50.0 * s),
            part(look.pill),
            edge(look.pill_rim),
        );
        let text_x = pill.center().x + dot / 2.0;
        if breathe {
            Self::breath(
                ui,
                &painter,
                pos2(text_x - g.size().x / 2.0 - 12.0 * s, pill.center().y), 5.0 * s, look,
                now,
            );
        }
        painter.galley(pos2(theme::ink_left(&g, text_x), theme::cap_top(&painter, &font, pill.center().y),
            ), g, look.text,
        );

        // Below it: the pot while it runs, the payout, the points handed back, or a quiet line.
        let (pot, note) = st.pot(b);
        if let Some((icon, n, side)) = pot {
            let max = (NOMINAL.x - 40.0) * s;
            self.pot_pill(
                ui,
                &painter,
                at(CX, 414.0),
                80.0 * s,
                54.0 * s,
                50.0 * s,
                max,
                s,
                (icon, n, side), &st, look,
                icons,
                behind,
                part,
                edge,
            );
        } else if let Some(n) = &note {
            // Each wrapped line centred, not just the block: with halign
            // Center the galley's rows centre on its x (epaint LayoutJob).
            let mut job = egui::text::LayoutJob::simple(n.clone(), theme::body(18.0 * s), look.dim, 300.0 * s,
            );
            job.halign = egui::Align::Center;
            job.wrap.max_rows = 2;
            job.wrap.overflow_character = Some('…');
            let wrap = painter.layout_job(job);
            painter.galley(at(CX, 374.0), wrap, look.dim);
        }
        if pot.is_some()
            && let Some(n) = &note
        {
            let mut job = egui::text::LayoutJob::simple_singleline(n.clone(), theme::body(18.0 * s), look.dim,
            );
            job.wrap = egui::text::TextWrapping { max_width: (NOMINAL.x - 48.0) * s, max_rows: 1, break_anywhere: true, overflow_character: Some('…'),
            };
            let g = painter.layout_job(job);
            let y = at(CX, 484.0).y;
            painter.galley(pos2(c.x - g.size().x / 2.0, y - g.size().y / 2.0), g, look.dim,
            );
        }

        // How many viewers picked each side: a tag on the foot of its emblem.
        if let (Some(_), false) = (&b.sides, b.phase == Phase::Idle) {
            for k in 0..2 {
                let x = if k == 0 { 52.0 } else { NOMINAL.x - 52.0 };
                Self::votes(&painter, at(x, ROW_Y + 48.0), s, k, &st, look, edge);
            }
        }
        if cute {
            Self::sparkles(ui, at, s, &st, NOMINAL.x);
        }
        self.finish_frame(ui, rect, b, &st, &word, now);
    }

    /// The bar across a wide strip: the emblems at its ends, the question
    /// over a bar that splits between the two sides' colours, and the word
    /// and the points under it.
    fn show_bar(&mut self, ui: &mut Ui, rect: Rect, b: &Board, look: &Look, icons: &Icons) {
        let now = ui.input(|i| i.time);
        let animate = self.painted;
        self.painted = true;
        let s = (rect.width() / BAR.x).min(rect.height() / BAR.y);
        let frame =
            Rect::from_min_size(pos2(rect.center().x - BAR.x * s / 2.0, rect.top()), BAR * s);
        let at = |x: f32, y: f32| pos2(frame.left() + x * s, frame.top() + y * s);
        let painter = ui.painter_at(rect);
        let hues = look.sides;
        let st = self.state(b, now, animate);
        let emblems = if st.stat {
            [Slot::Yes, Slot::No]
        } else {
            [Slot::Win, Slot::Lose]
        };
        let (glass, cute) = (look.finish == Finish::Glass, look.finish == Finish::Cute);
        let part = |c: Color32| {
            if glass {
                c.gamma_multiply(GLASS_PARTS)
            } else {
                c
            }
        };
        let edge = |c: Color32| {
            if cute {
                Stroke::new(3.5 * s, STICKER)
            } else {
                Stroke::new(2.0 * s, c)
            }
        };
        let behind = part(theme::lerp_color(look.card[0], look.card[1], 0.35));
        let col = BAR_COL[1] - BAR_COL[0];
        let mid_x = (BAR_COL[0] + BAR_COL[1]) / 2.0;

        self.card(ui, &painter, frame, s, look);

        // The question; on a refund with points handed back, why instead.
        let (pot, note) = st.pot(b);
        let (top, top_ink) = match (&pot, &note, &b.title) {
            (Some(_), Some(n), _) => (Some(n.clone()), look.dim),
            (_, _, Some(t)) => (Some(t.clone()), look.text),
            _ => (None, look.text),
        };
        if let Some(t) = top {
            let font = look.card_font(26.0 * s);
            let icon = st.stat.then_some(if b.kind == Kind::Kills {
                Slot::Kills
            } else {
                Slot::Deaths
            });
            let icon_w = if icon.is_some() { 30.0 * s } else { 0.0 };
            let mut job = egui::text::LayoutJob::simple_singleline(t, font.clone(), top_ink);
            job.wrap = egui::text::TextWrapping {
                max_width: col * s - icon_w,
                max_rows: 1,
                break_anywhere: true,
                overflow_character: Some('…'),
            };
            let g = painter.layout_job(job);
            let left = at(mid_x, 0.0).x - (g.size().x + icon_w) / 2.0;
            let y = at(0.0, 30.0).y;
            if let Some(icon) = icon {
                icon.paint_at(ui, icons, pos2(left + 12.0 * s, y), 24.0 * s, false);
            }
            painter.galley(
                pos2(left + icon_w, theme::cap_top(&painter, &font, y)),
                g,
                top_ink,
            );
        }

        // The bar: the first side's colour from the left up to its share, the
        // second's from the right, and a handle at the split.
        let track = Rect::from_min_max(at(BAR_COL[0], BAR_TRACK[0]), at(BAR_COL[1], BAR_TRACK[1]));
        chip(
            &painter,
            track.center(),
            track.size(),
            part(look.pill),
            edge(look.pill_rim),
        );
        let inner = track.shrink(6.0 * s);
        let round = CornerRadius::same((inner.height() / 2.0).min(255.0) as u8);
        let split = inner.left() + inner.width() * st.first;
        for k in 0..2 {
            let off = behind.blend(look.off[k]);
            let color = theme::lerp_color(off, hues[k].fill, st.glow(k));
            let half = if k == 0 {
                Rect::from_min_max(inner.min, pos2(split, inner.max.y))
            } else {
                Rect::from_min_max(pos2(split, inner.min.y), inner.max)
            };
            painter
                .with_clip_rect(half.intersect(painter.clip_rect()))
                .rect_filled(inner, round, color);
        }
        let needle = if st.grey { 1.0 - st.fade } else { 1.0 };
        if needle > 0.0 {
            let (a, z) = (
                pos2(split, track.top() - 2.0 * s),
                pos2(split, track.bottom() + 2.0 * s),
            );
            for (w, color) in [
                (14.0, look.sep.gamma_multiply(needle)),
                (7.0, Color32::WHITE.gamma_multiply(needle)),
            ] {
                painter.line_segment([a, z], Stroke::new(w * s, color));
                painter.circle_filled(a, w * s / 2.0, color);
                painter.circle_filled(z, w * s / 2.0, color);
            }
        }
        // Who leads, inside the leader's part of the bar.
        if let Some((text, k)) = st.badge(b) {
            self.roll.set(&text, now, animate);
            let part_rect = if k == 0 {
                Rect::from_min_max(inner.min, pos2(split - 8.0 * s, inner.max.y))
            } else {
                Rect::from_min_max(pos2(split + 8.0 * s, inner.min.y), inner.max)
            };
            let ink = if theme::contrast(hues[k].on, hues[k].fill) >= 3.0 {
                hues[k].on
            } else {
                look.text
            };
            let size = fit(
                34.0 * s,
                roll_width(&painter, &text, 34.0 * s, look),
                (part_rect.width() - 20.0 * s).max(1.0),
            );
            self.roll.paint(
                &painter.with_clip_rect(part_rect.intersect(painter.clip_rect())),
                part_rect.center(),
                size,
                ink,
                now,
                look,
            );
        } else if let (true, Some(n)) = (st.stat, b.n) {
            let t = format!("{n}+");
            let w = painter
                .layout_no_wrap(t.clone(), look.card_font(34.0 * s), look.text)
                .size()
                .x;
            theme::text(
                &painter,
                inner.center(),
                Align2::CENTER_CENTER,
                t,
                look.card_font(fit(34.0 * s, w, inner.width() / 2.0)),
                look.text,
            );
        }

        for (k, &slot) in emblems.iter().enumerate() {
            let x = if k == 0 {
                BAR_EMBLEM_X
            } else {
                BAR.x - BAR_EMBLEM_X
            };
            self.emblem(ui, &painter, at(x, 80.0), s, k, &st, look, icons, slot);
        }
        if let (Some(_), false) = (&b.sides, b.phase == Phase::Idle) {
            for k in 0..2 {
                let x = if k == 0 {
                    BAR_EMBLEM_X
                } else {
                    BAR.x - BAR_EMBLEM_X
                };
                Self::votes(&painter, at(x, 128.0), s, k, &st, look, edge);
            }
        }

        // Under the bar: the word, and the points beside it, or the quiet line.
        let word = word_of(b);
        let breathe = b.phase == Phase::Idle && b.waiting;
        let dot = if breathe { 16.0 * s } else { 0.0 };
        let gap = 10.0 * s;
        let natural = painter
            .layout_no_wrap(word.clone(), look.card_font(28.0 * s), look.text)
            .size()
            .x;
        // The word never takes more than half the row while points share it.
        let word_room = if pot.is_some() {
            col * s / 2.0 - gap
        } else {
            col * s
        } - 32.0 * s
            - dot;
        let font = look.card_font(fit(28.0 * s, natural, word_room));
        let g = painter.layout_no_wrap(word.clone(), font.clone(), look.text);
        let word_w = g.size().x + 32.0 * s + dot;
        let row_y = at(0.0, BAR_ROW_Y).y;
        let line = note.filter(|_| pot.is_none()).map(|n| {
            let mut job =
                egui::text::LayoutJob::simple_singleline(n, theme::body(17.0 * s), look.dim);
            job.wrap = egui::text::TextWrapping {
                max_width: col * s - word_w - gap,
                max_rows: 1,
                break_anywhere: true,
                overflow_character: Some('…'),
            };
            painter.layout_job(job)
        });
        let pot_w = pot.map(|_| col * s - word_w - gap);
        // The pill and what's beside it, as one group centred under the bar;
        // the points pill takes its own width once laid out.
        let beside = line.as_ref().map_or(0.0, |l| l.size().x + gap);
        let mut left = at(mid_x, 0.0).x - (word_w + beside) / 2.0;
        if let (Some(p), Some(max)) = (pot, pot_w) {
            let w = self.pot_width(&painter, 44.0 * s, 32.0 * s, 34.0 * s, max, s, p, &st, look);
            left = at(mid_x, 0.0).x - (word_w + gap + w) / 2.0;
            self.pot_pill(
                ui,
                &painter,
                pos2(left + word_w + gap + w / 2.0, row_y),
                44.0 * s,
                32.0 * s,
                34.0 * s,
                max,
                s,
                p,
                &st,
                look,
                icons,
                behind,
                part,
                edge,
            );
        }
        let pill = chip(
            &painter,
            pos2(left + word_w / 2.0, row_y),
            vec2(word_w, 44.0 * s),
            part(look.pill),
            edge(look.pill_rim),
        );
        let text_x = pill.center().x + dot / 2.0;
        if breathe {
            Self::breath(
                ui,
                &painter,
                pos2(text_x - g.size().x / 2.0 - 11.0 * s, row_y),
                4.5 * s,
                look,
                now,
            );
        }
        painter.galley(
            pos2(
                theme::ink_left(&g, text_x),
                theme::cap_top(&painter, &font, row_y),
            ),
            g,
            look.text,
        );
        if let Some(l) = line {
            painter.galley(
                pos2(pill.right() + gap, row_y - l.size().y / 2.0),
                l,
                look.dim,
            );
        }
        if cute {
            Self::sparkles(ui, at, s, &st, BAR.x);
        }
        self.finish_frame(ui, rect, b, &st, &word, now);
    }

    /// An emblem at `p`, ringed in its side's colour when lit; the winner
    /// pops and one ring of its colour pulses out.
    #[allow(clippy::too_many_arguments)]
    fn emblem(
        &self,
        ui: &Ui,
        painter: &egui::Painter,
        p: Pos2,
        s: f32,
        k: usize,
        st: &State,
        look: &Look,
        icons: &Icons,
        slot: Slot,
    ) {
        let hues = look.sides;
        let mut pop = 1.0;
        if st.won == Some(k) {
            if st.since < PULSE_SECS {
                let q = st.since / PULSE_SECS;
                let r = 44.0 + 40.0 * ease_out_cubic(q);
                painter.circle_stroke(
                    p,
                    r * s,
                    Stroke::new(4.0 * s, hues[k].fill.gamma_multiply(1.0 - q as f32)),
                );
            }
            if st.since < POP_SECS {
                pop += 0.16 * (std::f64::consts::PI * st.since / POP_SECS).sin() as f32;
            }
        }
        let ring = if look.finish == Finish::Glass {
            look.ring.gamma_multiply(GLASS_PARTS)
        } else {
            look.ring
        };
        painter.circle_filled(p, 44.0 * pop * s, ring);
        let edge = theme::lerp_color(look.ring_off, hues[k].fill, st.glow(k));
        painter.circle_stroke(p, 42.5 * pop * s, Stroke::new(3.0 * s, edge));
        if look.finish == Finish::Cute {
            painter.circle_stroke(p, 46.0 * pop * s, Stroke::new(4.0 * s, STICKER));
        }
        slot.paint_at(ui, icons, p, 56.0 * pop * s, st.glow(k) < 0.5);
    }

    /// How many viewers picked side `k`: a tag in its colour while it's lit.
    fn votes(
        painter: &egui::Painter,
        c: Pos2,
        s: f32,
        k: usize,
        st: &State,
        look: &Look,
        edge: impl Fn(Color32) -> Stroke,
    ) {
        let hues = look.sides;
        let n = st.shown_votes[k];
                let text = compact(n);
                let goal = compact(st.users[k]);
                let g = st.glow(k);
                let (fill, ink) = (theme::lerp_color(look.pill, hues[k].fill, g), theme::lerp_color(look.trail, hues[k].on, g),
        );
        // Sized to stay readable on an overlay shrunk to half size, to the
        // count it's heading for, digits in fixed slots, so nothing shifts
        // while it counts; smaller where it would reach past the card's edge.
        let font = look.card_font(30.0 * s);
        let room = tabular_width(painter, &goal, &font).max(tabular_width(painter, &text, &font));
                let font = look.card_font(fit(30.0 * s, room, TAG_ROOM * s));
                let room = tabular_width(painter, &goal, &font).max(tabular_width(painter, &text, &font));
                let r = chip(
            painter,
            c, vec2((room + 24.0 * s).max(48.0 * s), 38.0 * s), fill,
            edge(look.ring),
        );
                let left = r.center().x + room / 2.0 - tabular_width(painter, &text, &font);
                paint_tabular(
            painter, &text, &font, ink, left, theme::cap_top(painter, &font, r.center().y),
        );
            }

    /// A dot that breathes once every 1.6 s: idle and fine, waiting for a game.
    fn breath(ui: &Ui, painter: &egui::Painter, c: Pos2, r: f32, look: &Look, now: f64) {
        let a = 0.3 + 0.7 * (0.5 + 0.5 * (now * std::f64::consts::TAU / 1.6).sin()) as f32;
        painter.circle_filled(c, r, look.text.gamma_multiply(a));
        // A few frames a second is plenty.
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(80));
    }

    /// The points pill's font and the room its number takes: every digit
    /// while it fits in `max`, past that "12.5B", and smaller still in a
    /// wide font. Sized to the count it's heading for, so it holds still
    /// while the number counts up inside it.
    #[allow(clippy::too_many_arguments)]
    fn pot_font(
        painter: &egui::Painter,
        font_size: f32,
        icon_w: f32,
        max: f32,
        s: f32,
        n: u64,
        st: &State,
        look: &Look,
    ) -> (egui::FontId, f32, bool) {
        let font = look.card_font(font_size);
        let pill_w = |text_w: f32| icon_w + 12.0 * s + text_w + 52.0 * s;
        let fits = pill_w(tabular_width(painter, &grouped(st.total), &font)) <= max;
        let say = |v: u64| if fits { grouped(v) } else { compact(v) };
        let room = tabular_width(painter, &say(st.total), &font).max(tabular_width(
            painter,
            &say(n),
            &font,
        ));
        if pill_w(room) > max {
            let f = look.card_font(fit(font_size, room, max - pill_w(0.0)));
            let r =
                tabular_width(painter, &say(st.total), &f).max(tabular_width(painter, &say(n), &f));
            (f, r, fits)
        } else {
            (font, room, fits)
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn pot_width(
        &self,
        painter: &egui::Painter,
        _h: f32,
        font_size: f32,
        icon_w: f32,
        max: f32,
        s: f32,
        p: (Option<Slot>, u64, Option<usize>),
        st: &State,
        look: &Look,
    ) -> f32 {
        let (_, room, _) = Self::pot_font(painter, font_size, icon_w, max, s, p.1, st, look);
        icon_w + 12.0 * s + room + 52.0 * s
    }

    /// The points pill centred on `center`: the pot, the payout (the
    /// winner's colour sweeping in from the left) or the points handed back.
    #[allow(clippy::too_many_arguments)]
    fn pot_pill(
        &self,
        ui: &Ui,
        painter: &egui::Painter,
        center: Pos2,
        h: f32,
        font_size: f32,
        icon_w: f32,
        max: f32,
        s: f32,
        (icon, n, side): (Option<Slot>, u64, Option<usize>),
        st: &State,
        look: &Look,
        icons: &Icons,
        behind: Color32,
        part: impl Fn(Color32) -> Color32,
        edge: impl Fn(Color32) -> Stroke,
    ) {
        let hues = look.sides;
        let (font, room, fits) = Self::pot_font(painter, font_size, icon_w, max, s, n, st, look);
        let w = icon_w + 12.0 * s + room + 52.0 * s;
        let fill = side.map_or(part(look.pill), |k| {
            theme::lerp_color(behind, hues[k].fill, 0.42)
        });
        let pill = vec2(w, h);
        let sweep = ease_out_cubic((st.since - SWEEP_DELAY) / SWEEP_SECS);
        let r = if side.is_some() && sweep < 1.0 {
            let r = chip(
                painter,
                center,
                pill,
                part(look.pill),
                edge(theme::wash(0.22)),
            );
            let shown = Rect::from_min_max(r.min, pos2(r.left() + r.width() * sweep, r.max.y));
            chip(
                &painter.with_clip_rect(shown.intersect(painter.clip_rect())),
                center,
                pill,
                fill,
                edge(theme::wash(0.22)),
            );
            r
        } else {
            chip(painter, center, pill, fill, edge(theme::wash(0.22)))
        };
        let x = r.left() + 22.0 * s;
        let icon_at = pos2(x + icon_w / 2.0, r.center().y);
        match icon {
            Some(slot) => slot.paint_at(ui, icons, icon_at, icon_w, false),
            None => crate::emoji::paint_text(ui, crate::emoji::REFUND, icon_at, icon_w, false),
        }
        // Right-aligned, so the ones digit stays put as it counts.
        let text = if fits { grouped(n) } else { compact(n) };
        let left = x + icon_w + 12.0 * s + room - tabular_width(painter, &text, &font);
        paint_tabular(
            painter,
            &text,
            &font,
            look.text,
            left,
            theme::cap_top(painter, &font, r.center().y),
        );
    }

    /// For screen readers, the card as one sentence; and frames while
    /// anything still moves.
    fn finish_frame(&self, ui: &mut Ui, rect: Rect, b: &Board, st: &State, word: &str, now: f64) {
        let resp = ui.interact(rect, ui.scope_id().with("scoreboard"), Sense::hover());
        let summary = match &b.sides {
            Some(sd) if b.phase != Phase::Idle => {
                let pct = |k: usize| st.share[k].map_or(0, percent);
                format!("{} {}%, {} {}%. {word}", sd[0].label, pct(0), sd[1].label, pct(1))
            }
            _ => word.to_owned(),
        };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &summary));
        let counting = self.pot.moving(now) || self.votes.iter().any(|g| g.moving(now));
        let ending = st.since < SWEEP_DELAY + SWEEP_SECS;
        if self.roll.moving(now) || self.needle.moving(now) || counting || ending {
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every board the card can be asked to show at its extremes: the
    /// longest question, the biggest counts, every phase and kind.
    fn extreme_boards() -> Vec<Board> {
        let side = |label: &str, users: u64, points: u64| Side { label: label.into(), users, points,
        };
        let long = "Will I get my first pentakill of the season in this very game?".to_string();
        let note = Some("Refunded because the game was a remake after someone never loaded in".to_string(),
        );
        let big = [side("Win", 999_999_999, 999_999_999_999), side("Lose", 999_999_999, 999_999_999_999),
        ];
        let card = |kind, n, phase, sides: Option<[Side; 2]>, stat| Board {
            title: Some(long.clone()),
            kind,
            n,
            phase,
            sides,
            stat,
            word: "Your own prediction".into(),
            note: None,
            waiting: false,
        };
        let mut boards = vec![];
        for sides in [Some(big.clone()), Some([side("Win", 1, 1), side("Lose", 1, 1)]), Some([side("W", 999_999, 1), side("L", 7, 88_888_888)]),
        ] {
            for phase in [Phase::Open { secs_left: 5999 }, Phase::Locked, Phase::Checking, Phase::Final { first_won: true }, Phase::Final { first_won: false }, Phase::Refunded,
            ] {
                boards.push(card(Kind::Win, None, phase.clone(), sides.clone(), None));
                boards.push(card(Kind::Kills, Some(99), phase.clone(), sides.clone(), Some([999, 99]),
                ));
                boards.push(Board { note: note.clone(), ..card(Kind::Deaths, Some(99), phase, sides.clone(), Some([99, 99])) });
            }
        }
        // Nobody picked the winner, with a long label.
        boards.push(card(Kind::Win, None, Phase::Final { first_won: true }, Some([side(&long, 0, 0), side("Lose", 999_999, 999_999_999)]), None,
        ));
        for (kind, n) in [(Kind::Win, None), (Kind::Kills, Some(99))] {
            for waiting in [false, true] {
                boards.push(Board { note: note.clone(), waiting, ..card(kind, n, Phase::Idle, None, None) });
            }
        }
        boards
    }

    /// Draws `b` at its natural size without a window and checks every word
    /// and number: each inside one of `words` (emoji inside one of `icons`),
    /// all inside the card, and no two overlapping.
    fn check_layout(
        ctx: &egui::Context,
        b: &Board,
        look: &Look,
        size: Vec2,
        words: &[Rect],
        icons: &[Rect],
    ) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 800.0))), ..Default::default() };
                let mut board = Scoreboard::default();
                let mut out = ctx.run_ui(input, |ui| {
            board.show(ui, Rect::from_min_size(Pos2::ZERO, size), b,
                look, &Icons::default(),
            )
        });
                out.textures_delta.clear();
        let card = Rect::from_min_size(Pos2::ZERO, size);
        let what = format!(
            "{:?} {:?} {:?} {:?} {:?}",
            look.shape, look.finish, look.font, b.kind, b.phase
        );
        let mut seen: Vec<(String, Rect)> = vec![];
        for c in &out.shapes {
            let egui::Shape::Text(t) = &c.shape else {
                continue;
            };
            if !t.galley.mesh_bounds.is_positive() {
                continue;
            }
            let ink = t
                .galley
                .mesh_bounds
                .translate(t.pos.to_vec2())
                .intersect(c.clip_rect)
                .shrink(1.0);
            if !ink.is_positive() {
                continue;
            }
            let text = t.galley.text().to_owned();
            let emoji = t
                .galley
                .job
                .sections
                .first()
                .is_some_and(|s| s.format.font_id.family == theme::emoji_family());
            let spaces = if emoji { icons } else { words };
            assert!(
                card.contains_rect(ink),
                "{what}: {text:?} at {ink:?} runs off the card"
            );
            assert!(
                spaces.iter().any(|s| s.contains_rect(ink)),
                "{what}: {text:?} at {ink:?} is outside its space"
            );
            if !emoji {
                for (other, at) in &seen {
                    assert!(
                        !at.shrink(0.5).intersects(ink.shrink(0.5)),
                        "{what}: {text:?} at {ink:?} runs into {other:?} at {at:?}"
                    );
                }
                seen.push((text, ink));
            }
        }
    }

    fn fonts_ctx() -> egui::Context {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        egui_extras::install_image_loaders(&ctx);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 800.0))),
            ..Default::default()
        };
        ctx.run_ui(input, |_| {}).textures_delta.clear();
        ctx
    }

    const FONTS: [theme::Font; 6] = [
        theme::Font::Classic,
        theme::Font::Bubbly,
        theme::Font::Chunky,
        theme::Font::Arcade,
        theme::Font::Wide,
        theme::Font::Esports,
    ];
    const FINISHES: [Finish; 3] = [Finish::Solid, Finish::Glass, Finish::Cute];

    /// The dial, in every font and finish, at every extreme.
    #[test]
    fn every_dial_fits_every_extreme() {
        use core_bot::store::Colors;
        let ctx = fonts_ctx();
        let r = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
        for font in FONTS {
            for finish in FINISHES {
                let look = Look::of(&Colors::with(
                    core_bot::store::Shape::Dial,
                    core_bot::store::StyleLook {
                        font: Some(font),
                        finish,
                        ..core_bot::store::StyleLook::default()
                    },
                ));
                for b in &extreme_boards() {
                    let h = height(b);
                    // Each space, in the card's own points: the title, the hub,
                    // the word pill's inside, the tags' insides, the points
                    // pill, and the quiet lines.
                    let pill = (NOMINAL.x - PILL_ROOM) / 2.0;
                let words = [
                    r(24.0, 0.0, NOMINAL.x - 24.0, 64.0),
                    r(CX - HUB, CY - HUB, CX + HUB, CY),
                    r(pill, ROW_Y - 25.0, NOMINAL.x - pill, ROW_Y + 25.0),
                    r(20.0, ROW_Y + 29.0, 84.0, ROW_Y + 67.0),
                    r(NOMINAL.x - 84.0, ROW_Y + 29.0, NOMINAL.x - 20.0, ROW_Y + 67.0,
                        ),
                    r(20.0, 374.0, NOMINAL.x - 20.0, 454.0),
                    r(20.0, 470.0, NOMINAL.x - 20.0, 498.0),
                    r(20.0, 360.0, NOMINAL.x - 20.0, h - 8.0),
                ];
                    // Emoji: the emblems (popping), the points pill's icon,
                    // the hub's icon, and a Cute card's sparkles in its corners.
                    let emblem = 44.0 * 1.16;
                let icons = [r(52.0 - emblem, ROW_Y - emblem, 52.0 + emblem, ROW_Y + emblem), r(NOMINAL.x - 52.0 - emblem, ROW_Y - emblem, NOMINAL.x - 52.0 + emblem, ROW_Y + emblem,
                        ), words[5], words[1],
                        r(0.0, 0.0, 44.0, 44.0),
                        r(NOMINAL.x - 36.0, 0.0, NOMINAL.x, 36.0),
                    ];
                    // The title stays clear of a Cute card's sparkles.
                    let mut words = words.to_vec();
                    if finish == Finish::Cute {
                        words[0] = r(44.0, 0.0, NOMINAL.x - 44.0, 64.0);
                    }
                    check_layout(&ctx, b, &look, vec2(NOMINAL.x, h), &words, &icons);
                }
            }
        }
    }

    /// The bar, in every font and finish, at every extreme.
    #[test]
    fn every_bar_fits_every_extreme() {
        use core_bot::store::Colors;
        let ctx = fonts_ctx();
        let r = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
        let [c0, c1] = BAR_COL;
        let e = BAR_EMBLEM_X;
        // The question, the bar's inside, the row under it, and the tags.
        let words = [
            r(c0, 0.0, c1, 48.0),
            r(c0 + 6.0, BAR_TRACK[0] + 6.0, c1 - 6.0, BAR_TRACK[1] - 6.0),
            r(c0, BAR_ROW_Y - 22.0, c1, BAR_ROW_Y + 22.0),
            r(e - 46.0, 109.0, e + 46.0, 147.0),
            r(BAR.x - e - 46.0, 109.0, BAR.x - e + 46.0, 147.0),
        ];
        let emblem = 44.0 * 1.16;
        let icons = [
            r(e - emblem, 80.0 - emblem, e + emblem, 80.0 + emblem),
            r(
                BAR.x - e - emblem,
                80.0 - emblem,
                BAR.x - e + emblem,
                80.0 + emblem,
            ),
            words[0],
            words[2],
            r(0.0, 0.0, 44.0, 44.0),
            r(BAR.x - 36.0, 0.0, BAR.x, 36.0),
        ];
        for font in FONTS {
            for finish in FINISHES {
                let look = Look::of(&Colors::with(
                    core_bot::store::Shape::Bar,
                    core_bot::store::StyleLook {
                        font: Some(font),
                        finish,
                        ..core_bot::store::StyleLook::default()
                    },
                ));
                for b in &extreme_boards() {
                    check_layout(&ctx, b, &look, BAR, &words, &icons);
                }
            }
        }
    }

    /// With hiding off the card is always up, idle included; with it on, it
    /// comes in when a prediction opens, goes `AFTER_LOCK_SECS` after it
    /// locks, comes back with the result for the hold, and goes again.
    #[test]
    fn overlay_comes_and_goes() {
        let mut p = Presence::default();
        for (phase, t) in [
            (Phase::Idle, 0.0),
            (Phase::Open { secs_left: 60 }, 1.0),
            (Phase::Locked, 70.0),
            (Phase::Locked, 900.0),
            (Phase::Final { first_won: true }, 2000.0),
            (Phase::Idle, 9000.0),
        ] {
            let r = p.update(&phase, t, false, 30.0);
            assert!(
                r.shown && r.next.is_none(),
                "{phase:?}: hidden with hiding off"
            );
        }

        let mut p = Presence::default();
        let r = p.update(&Phase::Idle, 0.0, true, 30.0);
        assert!(!r.shown && !r.moving(), "idle at the start: just not there");
        let r = p.update(&Phase::Open { secs_left: 60 }, 10.0, true, 30.0);
        assert!(
            r.shown && r.moving() && r.opacity() < 0.01,
            "opening: comes in from nothing"
        );
        let r = p.update(&Phase::Open { secs_left: 59 }, 10.2, true, 30.0);
        let half = r.clip(Rect::from_min_size(Pos2::ZERO, vec2(100.0, 50.0)));
        assert!(
            half.left() == 0.0 && half.width() > 0.0 && half.width() < 100.0,
            "revealed from the left: {half:?}"
        );
        assert!(
            !p.update(&Phase::Open { secs_left: 1 }, 70.0, true, 30.0)
                .moving()
        );
        let r = p.update(&Phase::Locked, 70.0, true, 30.0);
        assert!(
            r.shown && r.next == Some(AFTER_LOCK_SECS),
            "stays up after the lock"
        );
        let r = p.update(&Phase::Locked, 74.9, true, 30.0);
        assert!(r.shown);
        let r = p.update(&Phase::Locked, 75.1, true, 30.0);
        assert!(!r.shown && r.moving(), "then goes");
        let r = p.update(&Phase::Checking, 400.0, true, 30.0);
        assert!(
            !r.shown && !r.moving() && r.opacity() == 0.0,
            "gone for the game"
        );
        let r = p.update(&Phase::Final { first_won: false }, 1800.0, true, 30.0);
        assert!(
            r.shown && r.moving() && r.next == Some(30.0),
            "back with the result"
        );
        assert!(
            p.update(&Phase::Final { first_won: false }, 1829.0, true, 30.0)
                .shown
        );
        assert!(
            !p.update(&Phase::Final { first_won: false }, 1830.5, true, 30.0)
                .shown,
            "gone after the hold"
        );
        assert!(
            !p.update(&Phase::Idle, 1900.0, true, 30.0).shown,
            "and stays gone until the next one"
        );
        assert!(
            p.update(&Phase::Open { secs_left: 60 }, 2500.0, true, 30.0)
                .shown
        );
    }

    /// Every drawn style at every extreme: every word on the card and none
    /// overlapping. The tote board's words are LED dots, not text.
    #[test]
    fn every_style_fits_every_extreme() {
        use core_bot::store::{Colors, Shape};
        let ctx = fonts_ctx();
        for shape in [
            Shape::Tug,
            Shape::Keys,
            Shape::Chat,
            Shape::Scorebug,
            Shape::Tape,
            Shape::Tower,
            Shape::Tote,
            Shape::Odds,
            Shape::Momentum,
        ] {
            let look = Look::of(&Colors {
                shape,
                ..Colors::default()
            });
            let size = styles::size(shape);
            let card = [Rect::from_min_size(Pos2::ZERO, size)];
            for b in &extreme_boards() {
                check_layout(&ctx, b, &look, size, &card, &card);
                // Nothing cut off by the card's edge either: these styles
                // clip nothing on purpose.
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 800.0))),
                    ..Default::default()
                };
                let mut board = Scoreboard::default();
                let mut out = ctx.run_ui(input, |ui| {
                    board.show(ui, card[0], b, &look, &Icons::default())
                });
                out.textures_delta.clear();
                let words = out
                    .shapes
                    .iter()
                    .filter(|c| matches!(c.shape, egui::Shape::Text(_)))
                    .count();
                assert!(
                    words >= 2 || shape == Shape::Tote,
                    "{shape:?} {:?}: only {words} words drawn",
                    b.phase
                );
                for c in &out.shapes {
                    let egui::Shape::Text(t) = &c.shape else { continue;
                    };
                    if !t.galley.mesh_bounds.is_positive() {
                        continue;
                    }
                    let ink = t.galley.mesh_bounds.translate(t.pos.to_vec2()).shrink(1.0);
                    assert!(
                        card[0].contains_rect(ink),
                        "{shape:?} {:?}: {:?} at {ink:?} is cut off",
                        b.phase,
                        t.galley.text()
                    );
                }
            }
        }
    }

    /// The drawn styles in every phase, over a busy backdrop, saved as a PNG:
    /// `GALLERY=out.png cargo test --release gallery_styles -- --ignored`.
    /// `GALLERY_SHAPES=scorebug,tape` picks the styles (Tug, Keycaps and Chat
    /// bubbles by default), `GALLERY_SCALE` their size, and `GALLERY_AT` the
    /// frame to save: the third row turns final on frame 20, so an early
    /// frame catches its result wipe.
    #[test]
    #[ignore]
    fn gallery_styles() {
        use core_bot::store::{Colors, Shape};
        let out = std::env::var("GALLERY").expect("GALLERY=path.png");
        let side = |label: &str, users: u64, points: u64| Side {
            label: label.into(),
            users,
            points,
        };
        let base = Board {
            title: Some("Will we win this game?".into()),
            kind: Kind::Win,
            n: None,
            phase: Phase::Open { secs_left: 74 },
            sides: Some([side("Win", 128, 41_250), side("Lose", 77, 18_900)]),
            stat: None,
            word: "Your own prediction".into(),
            note: None,
            waiting: false,
        };
        let boards = [
            base.clone(),
            Board {
                phase: Phase::Locked,
                ..base.clone()
            },
            Board {
                phase: Phase::Final { first_won: false },
                ..base.clone()
            },
            Board {
                phase: Phase::Refunded,
                note: Some("Refunded: the game was a remake".into()),
                ..base.clone()
            },
            Board {
                phase: Phase::Idle,
                sides: None,
                title: None,
                word: "Waiting for a game".into(),
                note: Some("Starts when your next game loads".into()),
                waiting: true,
                ..base.clone()
            },
            Board {
                title: Some(
                    "Will I get my first pentakill of the season in this very game?".into(),
                ),
                kind: Kind::Kills,
                n: Some(10),
                sides: Some([
                    side("Yes", 999_999, 999_999_999_999),
                    side("No", 7, 88_888_888),
                ]),
                ..base.clone()
            },
        ];
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([960.0, 1240.0])
                .with_title("gallery styles"),
            event_loop_builder: Some(Box::new(|e| {
                use winit::platform::windows::EventLoopBuilderExtWindows;
                e.with_any_thread(true);
            })),
            ..Default::default()
        };
        let shapes: Vec<Shape> = std::env::var("GALLERY_SHAPES")
            .unwrap_or_else(|_| "tug,keys,chat".into())
            .split(',')
            .map(|n| match n.trim() {
                "tug" => Shape::Tug,
                "keys" => Shape::Keys,
                "chat" => Shape::Chat,
                "scorebug" => Shape::Scorebug,
                "tape" => Shape::Tape,
                "tower" => Shape::Tower,
                "tote" => Shape::Tote,
                "odds" => Shape::Odds,
                "momentum" => Shape::Momentum,
                other => panic!("no style called {other}"),
            })
            .collect();
        // GALLERY_SWAP=pastel,wide: a palette and font in place of the styles' own.
        let swap = std::env::var("GALLERY_SWAP").ok().map(|v| {
            let (p, f) = v.split_once(',').unwrap_or((&v, ""));
            let palette = match p {
                "pastel" => core_bot::store::Palette::Pastel,
                "bubblegum" => core_bot::store::Palette::Bubblegum,
                "monochrome" => core_bot::store::Palette::Monochrome,
                "redline" => core_bot::store::Palette::Redline,
                "navy" => core_bot::store::Palette::Navy,
                _ => core_bot::store::Palette::Signature,
            };
            let font = match f {
                "classic" => Some(theme::Font::Classic),
                "bubbly" => Some(theme::Font::Bubbly),
                "chunky" => Some(theme::Font::Chunky),
                "arcade" => Some(theme::Font::Arcade),
                "wide" => Some(theme::Font::Wide),
                "esports" => Some(theme::Font::Esports),
                _ => None,
            };
            (palette, font)
        });
        let scale: f32 = std::env::var("GALLERY_SCALE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.6);
        let at: u32 = std::env::var("GALLERY_AT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(200);
        let row_h = shapes
            .iter()
            .map(|&s| styles::size(s).y)
            .fold(0.0, f32::max)
            * scale
            + 12.0;
        let width = shapes
            .iter()
            .map(|&s| styles::size(s).x * scale + 12.0)
            .sum::<f32>()
            + 10.0;
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([width.max(400.0), row_h * boards.len() as f32 + 10.0])
                .with_title("gallery styles"),
            ..options
        };
        let mut cards: Vec<Scoreboard> = (0..shapes.len() * boards.len())
            .map(|_| Scoreboard::default())
            .collect();
        let mut frames = 0u32;
        // Frames come faster than real time here, so the save waits on the
        // clock too: GALLERY_WAIT seconds after the third row turns final.
        let wait: f64 = std::env::var("GALLERY_WAIT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(2.5);
        let mut turned: Option<std::time::Instant> = None;
        let mut saved: Option<u32> = None;
        eframe::run_ui_native("gallery styles", options, move |ui, _| {
            let ctx = ui.ctx().clone();
            if frames == 0 {
                ctx.set_fonts(theme::fonts());
                egui_extras::install_image_loaders(&ctx);
            }
            frames += 1;
            let p = ui.painter();
            let full = ui.max_rect();
            p.rect_filled(full, 0.0, Color32::from_rgb(24, 32, 40));
            for (i, (c, r)) in [
                ((60, 140, 90), 260.0),
                ((200, 90, 60), 180.0),
                ((70, 110, 220), 220.0),
                ((230, 200, 80), 120.0),
            ]
            .iter()
            .enumerate()
            {
                p.circle_filled(
                    pos2(160.0 + i as f32 * 260.0, 150.0 + i as f32 * 300.0),
                    *r,
                    Color32::from_rgb(c.0, c.1, c.2),
                );
            }
            let mut i = 0;
            for (row, b) in boards.iter().enumerate() {
                // The open board's split drifts, so the charts have a line;
                // the final one is open until frame 20.
                let mut b = b.clone();
                if let (0, Some(sides)) = (row, &mut b.sides) {
                    sides[0].points = (41_250.0 + 14_000.0 * (frames as f32 / 23.0).sin()) as u64;
                }
                if row == 2 && frames < 20 {
                    b.phase = Phase::Open { secs_left: 3 };
                }
                let mut x = 10.0;
                for &shape in &shapes {
                    let (palette, font) =
                        swap.unwrap_or((core_bot::store::Palette::Signature, None));
                    let look = Look::of(&Colors::with(
                        shape,
                        core_bot::store::StyleLook {
                            palette,
                            font,
                            ..core_bot::store::StyleLook::default()
                        },
                    ));
                    let size = styles::size(shape) * scale;
                    cards[i].show(
                        ui,
                        Rect::from_min_size(pos2(x, 10.0 + row as f32 * row_h), size),
                        &b,
                        &look,
                        &Icons::default(),
                    );
                    x += size.x + 12.0;
                    i += 1;
                }
            }
            ctx.request_repaint();
            if frames == 20 {
                turned = Some(std::time::Instant::now());
            }
            if saved.is_none()
                && frames >= at
                && turned.is_some_and(|t| t.elapsed().as_secs_f64() >= wait)
            {
                saved = Some(frames);
                let out = out.clone();
                ctx.request_screenshot(move |img| {
                    let file = std::fs::File::create(&out).expect("create png");
                    let mut enc = png::Encoder::new(
                        std::io::BufWriter::new(file),
                        img.size[0] as u32,
                        img.size[1] as u32,
                    );
                    enc.set_color(png::ColorType::Rgba);
                    enc.set_depth(png::BitDepth::Eight);
                    let data: Vec<u8> = img
                        .pixels
                        .iter()
                        .flat_map(|c| c.to_srgba_unmultiplied())
                        .collect();
                    enc.write_header().unwrap().write_image_data(&data).unwrap();
                });
            }
            if saved.is_some_and(|f| frames == f + 20) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        })
        .expect("gallery window");
    }

    /// The overlay live: each broadcast style in turn running a scripted
    /// prediction at real speed with "Hide during the game" on: idle, open
    /// with the split moving, locked (up 5 s, then gone for the "game"), the
    /// result coming back with its wipe, held, gone. Over a busy backdrop.
    /// `cargo test --release live_overlay -- --ignored --nocapture`
    /// (`LIVE_HOLD` sets the hold, 6 s by default; `LIVE_SHAPES=tape,odds`).
    #[test]
    #[ignore]
    fn live_overlay() {
        use core_bot::store::{Colors, Shape};
        let shapes: Vec<Shape> = std::env::var("LIVE_SHAPES")
            .unwrap_or_else(|_| "scorebug,tape,tower,tote,odds,momentum".into())
            .split(',')
            .map(|n| match n.trim() {
                "scorebug" => Shape::Scorebug,
                "tape" => Shape::Tape,
                "tower" => Shape::Tower,
                "tote" => Shape::Tote,
                "odds" => Shape::Odds,
                "momentum" => Shape::Momentum,
                "tug" => Shape::Tug,
                "keys" => Shape::Keys,
                "chat" => Shape::Chat,
                "dial" => Shape::Dial,
                "bar" => Shape::Bar,
                other => panic!("no style called {other}"),
            })
            .collect();
        let hold: f64 = std::env::var("LIVE_HOLD")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(6.0);
        // One run: idle 1.5 s, open 7 s, locked until 16 s, the result, held,
        // then 2.5 s gone before the next style.
        let run = 16.0 + hold + 3.5;
        let side = |label: &str, users: u64, points: u64| Side {
            label: label.into(),
            users,
            points,
        };
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([840.0, 470.0])
                .with_title("Prediction overlay (live demo)"),
            event_loop_builder: Some(Box::new(|e| {
                use winit::platform::windows::EventLoopBuilderExtWindows;
                e.with_any_thread(true);
            })),
            ..Default::default()
        };
        let mut current: Option<(usize, Scoreboard, Presence, f64)> = None;
        let mut first = true;
        eframe::run_ui_native("live overlay", options, move |ui, _| {
            let ctx = ui.ctx().clone();
            if first {
                ctx.set_fonts(theme::fonts());
                egui_extras::install_image_loaders(&ctx);
                first = false;
            }
            let now = ctx.input(|i| i.time);
            let full = ui.max_rect();
            let p = ui.painter();
            // A busy "game" behind it.
            p.rect_filled(full, 0.0, Color32::from_rgb(24, 32, 40));
            for (i, (c, r)) in [
                ((60, 140, 90), 200.0),
                ((200, 90, 60), 140.0),
                ((70, 110, 220), 170.0),
                ((230, 200, 80), 90.0),
            ]
            .iter()
            .enumerate()
            {
                let x = 120.0 + i as f32 * 210.0 + 30.0 * ((now * 0.4 + i as f64).sin() as f32);
                p.circle_filled(
                    pos2(x, 120.0 + i as f32 * 90.0),
                    *r,
                    Color32::from_rgb(c.0, c.1, c.2).gamma_multiply(0.7),
                );
            }
            let index = ((now / run) as usize) % shapes.len();
            if current.as_ref().is_none_or(|c| c.0 != index) {
                current = Some((index, Scoreboard::default(), Presence::default(), now));
            }
            let (_, board, presence, start) = current.as_mut().expect("set above");
            let t = now - *start;
            let shape = shapes[index];
            let wobble = (t * 1.3).sin() * 0.5 + (t * 0.37).sin() * 0.5;
            let points0 = (41_250.0 + 22_000.0 * wobble) as u64;
            let phase = if t < 1.5 {
                Phase::Idle
            } else if t < 8.5 {
                Phase::Open {
                    secs_left: (8.5 - t).ceil() as u64,
                }
            } else if t < 16.0 {
                Phase::Locked
            } else {
                Phase::Final {
                    first_won: index.is_multiple_of(2),
                }
            };
            let b = Board {
                title: Some("Will we win this game?".into()),
                kind: Kind::Win,
                n: None,
                sides: (phase != Phase::Idle).then(|| {
                    [
                        side("Win", 128 + (t * 3.0) as u64, points0),
                        side("Lose", 77 + (t * 2.0) as u64, 18_900 + (t * 400.0) as u64),
                    ]
                }),
                phase: phase.clone(),
                stat: None,
                word: "Next game".into(),
                note: Some("Will we win this game?".into()),
                waiting: phase == Phase::Idle,
            };
            let what = match phase {
                Phase::Idle => "idle: hidden",
                Phase::Open { .. } => "prediction open",
                Phase::Locked if t < 8.5 + AFTER_LOCK_SECS => "locked: up 5 s",
                Phase::Locked => "in game: hidden",
                _ if t < 16.0 + hold => "result",
                _ => "after the hold: hidden",
            };
            p.text(
                full.left_top() + vec2(10.0, 8.0),
                Align2::LEFT_TOP,
                format!("{shape:?}  ·  {what}"),
                egui::FontId::proportional(14.0),
                Color32::WHITE,
            );
            let look = Look::of(&Colors {
                shape,
                ..Colors::default()
            });
            let size = styles::size(shape);
            let k = ((full.width() - 40.0) / size.x)
                .min((full.height() - 50.0) / size.y)
                .min(1.0);
            let rect = Rect::from_center_size(full.center() + vec2(0.0, 14.0), size * k);
            let reveal = presence.update(&b.phase, now, true, hold);
            board.show_coming(ui, rect, &b, &look, &Icons::default(), Some(reveal));
            ctx.request_repaint();
        })
        .expect("live window");
    }

    /// One style coming in, going, and its result wipe, six moments each, as
    /// a filmstrip saved as a PNG: each cell sets its own clock before it
    /// draws, so the moments are exact.
    /// `GALLERY=out.png GALLERY_SHAPE=tape cargo test --release gallery_motion -- --ignored`
    #[test]
    #[ignore]
    fn gallery_motion() {
        use core_bot::store::{Colors, Shape};
        let out = std::env::var("GALLERY").expect("GALLERY=path.png");
        let shape = match std::env::var("GALLERY_SHAPE").as_deref() {
            Ok("scorebug") => Shape::Scorebug,
            Ok("tape") => Shape::Tape,
            Ok("tower") => Shape::Tower,
            Ok("tote") => Shape::Tote,
            Ok("odds") => Shape::Odds,
            Ok("momentum") => Shape::Momentum,
            Ok("tug") => Shape::Tug,
            Ok("keys") => Shape::Keys,
            Ok("chat") => Shape::Chat,
            Ok("dial") => Shape::Dial,
            other => panic!("GALLERY_SHAPE: {other:?}"),
        };
        let side = |label: &str, users: u64, points: u64| Side {
            label: label.into(),
            users,
            points,
        };
        let open = Board {
            title: Some("Will we win this game?".into()),
            kind: Kind::Win,
            n: None,
            phase: Phase::Open { secs_left: 74 },
            sides: Some([side("Win", 128, 41_250), side("Lose", 77, 18_900)]),
            stat: None,
            word: "Your own prediction".into(),
            note: None,
            waiting: false,
        };
        let done = Board {
            phase: Phase::Final {
                first_won: std::env::var("GALLERY_SECOND").is_err(),
            },
            ..open.clone()
        };
        let enter = [0.06, 0.15, 0.25, 0.35, 0.5, 0.7];
        let leave = [0.05, 0.15, 0.25, 0.35, 0.45, 0.6];
        // GALLERY_WIPE=a,b,c,d,e,f: other moments for the result row.
        let wipe: [f64; 6] = std::env::var("GALLERY_WIPE")
            .ok()
            .and_then(|v| {
                v.split(',')
                    .map(|x| x.trim().parse().ok())
                    .collect::<Option<Vec<f64>>>()
            })
            .and_then(|v| v.try_into().ok())
            .unwrap_or([0.12, 0.3, 0.7, 1.1, 1.3, 1.5]);
        let cell_w = 220.0;
        let size = styles::size(shape) * (cell_w / styles::size(shape).x);
        let row_h = size.y + 22.0;
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([6.0 * (cell_w + 8.0) + 8.0, 3.0 * row_h + 8.0])
                .with_title("gallery motion"),
            event_loop_builder: Some(Box::new(|e| {
                use winit::platform::windows::EventLoopBuilderExtWindows;
                e.with_any_thread(true);
            })),
            ..Default::default()
        };
        let mut cards: Vec<Scoreboard> = (0..18).map(|_| Scoreboard::default()).collect();
        let mut frames = 0u32;
        eframe::run_ui_native("gallery motion", options, move |ui, _| {
            let ctx = ui.ctx().clone();
            if frames == 0 {
                ctx.set_fonts(theme::fonts());
                egui_extras::install_image_loaders(&ctx);
            }
            frames += 1;
            let p = ui.painter();
            p.rect_filled(ui.max_rect(), 0.0, Color32::from_rgb(70, 80, 92));
            let look = Look::of(&Colors {
                shape,
                ..Colors::default()
            });
            for row in 0..3 {
                for col in 0..6 {
                    let i = row * 6 + col;
                    let at = pos2(8.0 + col as f32 * (cell_w + 8.0), 4.0 + row as f32 * row_h);
                    let rect = Rect::from_min_size(at + vec2(0.0, 16.0), size);
                    let (label, b, time, reveal) = match row {
                        0 => (
                            format!("in {:.2}s", enter[col]),
                            &open,
                            5.0,
                            Some(Reveal {
                                shown: true,
                                moved: (enter[col] / ENTER_SECS) as f32,
                                secs: enter[col],
                                next: None,
                            }),
                        ),
                        1 => (
                            format!("out {:.2}s", leave[col]),
                            &open,
                            5.0,
                            Some(Reveal {
                                shown: false,
                                moved: (leave[col] / EXIT_SECS) as f32,
                                secs: leave[col],
                                next: None,
                            }),
                        ),
                        // Open for the first frames, the result on frame 6
                        // at 10 s, then each cell its own moment after it.
                        _ if frames < 6 => (String::new(), &open, frames as f64 * 0.1, None),
                        _ if frames == 6 => (String::new(), &done, 10.0, None),
                        _ => (
                            format!("result {:.2}s", wipe[col]),
                            &done,
                            10.0 + wipe[col],
                            None,
                        ),
                    };
                    ui.ctx().input_mut(|inp| inp.time = time);
                    ui.painter().text(
                        at,
                        Align2::LEFT_TOP,
                        label,
                        egui::FontId::proportional(12.0),
                        Color32::WHITE,
                    );
                    cards[i].show_coming(ui, rect, b, &look, &Icons::default(), reveal);
                }
            }
            ctx.request_repaint();
            if frames == 30 {
                let out = out.clone();
                ctx.request_screenshot(move |img| {
                    let file = std::fs::File::create(&out).expect("create png");
                    let mut enc = png::Encoder::new(
                        std::io::BufWriter::new(file),
                        img.size[0] as u32,
                        img.size[1] as u32,
                    );
                    enc.set_color(png::ColorType::Rgba);
                    enc.set_depth(png::BitDepth::Eight);
                    let data: Vec<u8> = img
                        .pixels
                        .iter()
                        .flat_map(|c| c.to_srgba_unmultiplied())
                        .collect();
                    enc.write_header().unwrap().write_image_data(&data).unwrap();
                });
            }
            if frames == 50 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        })
        .expect("gallery window");
    }

    /// Opens a window with every shape and finish over a busy backdrop and
    /// saves it as a PNG, to look at by eye:
    /// `GALLERY=out.png cargo test --release gallery -- --ignored`
    #[test]
    #[ignore]
    fn gallery() {
        use core_bot::store::{Colors, Shape};
        let out = std::env::var("GALLERY").expect("GALLERY=path.png");
        let phase = match std::env::var("GALLERY_PHASE").as_deref() {
            Ok("final") => Phase::Final { first_won: true },
            Ok("idle") => Phase::Idle,
            _ => Phase::Open { secs_left: 74 },
        };
        let sides = (phase != Phase::Idle).then(|| {
            [
                Side {
                    label: "Win".into(),
                    users: 128,
                    points: 41_250,
                },
                Side {
                    label: "Lose".into(),
                    users: 77,
                    points: 18_900,
                },
            ]
        });
        let b = Board {
            title: Some("Will we win this game?".into()),
            kind: Kind::Win,
            n: None,
            phase,
            sides,
            stat: None,
            word: "Your own prediction".into(),
            note: None,
            waiting: false,
        };
        let pastel = std::env::var("GALLERY_PASTEL").is_ok();
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1280.0, 600.0])
                .with_title("gallery"),
            event_loop_builder: Some(Box::new(|e| {
                use winit::platform::windows::EventLoopBuilderExtWindows;
                e.with_any_thread(true);
            })),
            ..Default::default()
        };
        let mut boards: Vec<Scoreboard> = (0..6).map(|_| Scoreboard::default()).collect();
        let mut frames = 0u32;
        eframe::run_ui_native("gallery", options, move |ui, _frame| {
            let ctx = ui.ctx().clone();
            if frames == 0 {
                ctx.set_fonts(theme::fonts());
                egui_extras::install_image_loaders(&ctx);
            }
            frames += 1;
            let p = ui.painter();
            let full = ui.max_rect();
            // A stand-in for a game: dark ground, bright blobs, stripes.
            p.rect_filled(full, 0.0, Color32::from_rgb(24, 32, 40));
            for (i, (c, r)) in [
                ((60, 140, 90), 260.0),
                ((200, 90, 60), 180.0),
                ((70, 110, 220), 220.0),
                ((230, 200, 80), 120.0),
            ]
            .iter()
            .enumerate()
            {
                let at = pos2(
                    160.0 + i as f32 * 330.0,
                    if i % 2 == 0 { 170.0 } else { 430.0 },
                );
                p.circle_filled(at, *r, Color32::from_rgb(c.0, c.1, c.2));
            }
            for k in 0..32 {
                let x = k as f32 * 44.0;
                p.line_segment(
                    [pos2(x, 0.0), pos2(x + 300.0, 600.0)],
                    Stroke::new(3.0, Color32::from_white_alpha(40)),
                );
            }
            let mut i = 0;
            for shape in [Shape::Dial, Shape::Bar] {
                for (col, finish) in [Finish::Solid, Finish::Glass, Finish::Cute]
                    .into_iter()
                    .enumerate()
                {
                    let palette = if pastel {
                        core_bot::store::Palette::Bubblegum
                    } else {
                        core_bot::store::Palette::Signature
                    };
                    let look = Look::of(&Colors::with(
                        shape,
                        core_bot::store::StyleLook {
                            palette,
                            finish,
                            ..core_bot::store::StyleLook::default()
                        },
                    ));
                    let rect = match shape {
                        Shape::Dial => Rect::from_min_size(
                            pos2(30.0 + col as f32 * 250.0, 20.0),
                            NOMINAL * 0.62,
                        ),
                        _ => {
                            Rect::from_min_size(pos2(770.0, 20.0 + col as f32 * 190.0), BAR * 0.75)
                        }
                    };
                    boards[i].show(ui, rect, &b, &look, &Icons::default());
                    i += 1;
                }
            }
            ctx.request_repaint();
            if frames == 240 {
                let out = out.clone();
                ctx.request_screenshot(move |img| {
                    let file = std::fs::File::create(&out).expect("create png");
                    let mut enc = png::Encoder::new(
                        std::io::BufWriter::new(file),
                        img.size[0] as u32,
                        img.size[1] as u32,
                    );
                    enc.set_color(png::ColorType::Rgba);
                    enc.set_depth(png::BitDepth::Eight);
                    let data: Vec<u8> = img
                        .pixels
                        .iter()
                        .flat_map(|c| c.to_srgba_unmultiplied())
                        .collect();
                    enc.write_header().unwrap().write_image_data(&data).unwrap();
                });
            }
            if frames == 260 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        })
        .expect("gallery window");
    }

    /// The stream overlay's set-up, for checking OBS by hand: a solid main
    /// window and a see-through child window "MG gallery overlay" with a
    /// glass card, both cleared to nothing as the app does. Stays open
    /// `GALLERY_SECS` seconds (default 40).
    /// `cargo test --release obs_gallery -- --ignored`
    #[test]
    #[ignore]
    fn obs_gallery() {
        use core_bot::store::{Colors, Shape};
        struct Gallery {
            board: Scoreboard,
            b: Board,
            look: Look,
            until: f64,
            started: bool,
        }
        impl eframe::App for Gallery {
            fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
                [0.0; 4]
            }
            fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
                let ctx = ui.ctx().clone();
                if !self.started {
                    ctx.set_fonts(theme::fonts());
                    egui_extras::install_image_loaders(&ctx);
                    self.started = true;
                }
                ui.painter()
                    .rect_filled(ui.max_rect(), 0.0, Color32::from_rgb(24, 26, 30));
                ui.label("obs_gallery: the main window");
                let (board, b, look) = (&mut self.board, &self.b, &self.look);
                ctx.show_viewport_immediate(
                    egui::ViewportId::from_hash_of("mg-gallery-overlay"),
                    egui::ViewportBuilder::default()
                        .with_title("MG gallery overlay")
                        .with_transparent(true)
                        .with_inner_size(NOMINAL),
                    |ui, _| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE.fill(Color32::TRANSPARENT))
                            .show(ui, |ui| {
                                let rect = ui.max_rect();
                                board.show(ui, rect, b, look, &Icons::default());
                            });
                    },
                );
                if ctx.input(|i| i.time) > self.until {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
            }
        }
        let secs: f64 = std::env::var("GALLERY_SECS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(40.0);
        let b = Board {
            title: Some("Will we win this game?".into()),
            kind: Kind::Win,
            n: None,
            phase: Phase::Open { secs_left: 74 },
            sides: Some([
                Side {
                    label: "Win".into(),
                    users: 128,
                    points: 41_250,
                },
                Side {
                    label: "Lose".into(),
                    users: 77,
                    points: 18_900,
                },
            ]),
            stat: None,
            word: "Your own prediction".into(),
            note: None,
            waiting: false,
        };
        let look = Look::of(&Colors::with(
            Shape::Dial,
            core_bot::store::StyleLook {
                finish: Finish::Glass,
                ..core_bot::store::StyleLook::default()
            },
        ));
        let options = eframe::NativeOptions {
            // As in main.rs: the alpha channel comes from the main window.
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([360.0, 120.0])
                .with_title("obs_gallery")
                .with_transparent(true),
            event_loop_builder: Some(Box::new(|e| {
                use winit::platform::windows::EventLoopBuilderExtWindows;
                e.with_any_thread(true);
            })),
            ..Default::default()
        };
        let app = Gallery {
            board: Scoreboard::default(),
            b,
            look,
            until: secs,
            started: false,
        };
        eframe::run_native("obs_gallery", options, Box::new(|_| Ok(Box::new(app))))
            .expect("gallery window");
    }

    #[test]
    fn glide_lands_on_target_at_rest() {
        let mut g = Glide::at_rest(0.0);
        g.set(100.0, 1.0, 1.0);
        assert_eq!(g.at(1.0), 0.0);
        // easeOutCubic from rest: 1 - (1 - 0.5)^3 = 87.5% at half time.
        assert!((g.at(1.0 + ROLL_SECS / 2.0) - 87.5).abs() < 1e-9);
        assert_eq!(g.at(1.0 + ROLL_SECS), 100.0);
        assert!(g.speed(1.0 + ROLL_SECS - 1e-6).abs() < 1e-3);
        assert!(!g.moving(1.0 + ROLL_SECS));
    }

    #[test]
    fn glide_keeps_its_speed_when_retargeted() {
        let mut g = Glide::at_rest(0.0);
        g.set(100.0, 0.0, 0.0);
        let mid = ROLL_SECS / 3.0;
        let (x, v) = (g.at(mid), g.speed(mid));
        // Turned back mid-glide: no jump in place or speed (ola).
        g.set(-50.0, mid, mid);
        assert!((g.at(mid) - x).abs() < 1e-9);
        assert!((g.speed(mid) - v).abs() < 1e-9);
        assert!((g.at(mid + ROLL_SECS) + 50.0).abs() < 1e-9);
        // Pushed further the same way: never slower than it was.
        let mut g = Glide::at_rest(0.0);
        g.set(100.0, 0.0, 0.0);
        let v = g.speed(mid);
        g.set(101.0, mid, mid);
        assert!(g.speed(mid) >= v);
    }

    #[test]
    fn glide_never_shows_past_its_target() {
        let mut g = Glide::at_rest(0.0);
        g.set(100.0, 0.0, 0.0);
        g.set(60.0, 0.1, 0.1);
        for i in 0..=60 {
            assert!(g.at(0.1 + i as f64 * 0.01) <= 60.0 + 1e-9);
        }
    }

    #[test]
    fn counts_count_up_and_drop_at_once() {
        let mut g = Glide::at_rest(0.0);
        assert_eq!(count(&mut g, 1_000, 0.0, true), 0);
        assert_eq!(count(&mut g, 1_000, ROLL_SECS, true), 1_000);
        assert_eq!(count(&mut g, 10, ROLL_SECS + 0.1, true), 10);
        // Big pots keep every digit (f64, not f32).
        assert_eq!(count(&mut g, 50_009_999_999, 0.0, false), 50_009_999_999);
    }

    #[test]
    fn compact_matches_intl() {
        assert_eq!(compact(950), "950");
        assert_eq!(compact(1000), "1K");
        assert_eq!(compact(14_200), "14.2K");
        assert_eq!(compact(999_960), "1M");
        assert_eq!(compact(2_500_000), "2.5M");
        assert_eq!(compact(50_009_999_999), "50B");
    }

    #[test]
    fn percent_never_rounds_to_a_sweep() {
        assert_eq!(percent(0.62), 62);
        assert_eq!(percent(0.998), 99);
        assert_eq!(percent(0.002), 1);
        assert_eq!(percent(1.0), 100);
        assert_eq!(percent(0.0), 0);
    }

    #[test]
    fn grouped_puts_commas_in_thousands() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(950), "950");
        assert_eq!(grouped(29_650), "29,650");
        assert_eq!(grouped(1_234_567), "1,234,567");
    }

    #[test]
    fn stat_titles_are_recognized() {
        assert!(is_stat(Some("Will I get 10+ kills?")));
        assert!(is_stat(Some("Will I die 5+ times?")));
        assert!(!is_stat(Some("Will I win this game?")));
        assert_eq!(kind_of(Some("Will I get 10+ kills?")), (Kind::Kills, Some(10)));
        assert_eq!(kind_of(Some("Will I die 5+ times?")), (Kind::Deaths, Some(5)));
        assert_eq!(kind_of(Some("Will I win this game?")), (Kind::Win, None));
    }

    #[test]
    fn the_fill_runs_top_to_bottom() {
        let img = fill_picture([2, 8], Color32::WHITE, Color32::BLACK);
        assert_eq!(img.size, [2, 8]);
        assert!(img.pixels[0].r() > img.pixels[15].r());
    }

    #[test]
    fn a_sector_has_its_outer_and_inner_arcs() {
        let pts = sector(pos2(0.0, 0.0), std::f32::consts::PI, 0.0, 10.0, 5.0);
        assert_eq!(pts.len() % 2, 0);
        // Starts at the left of the outer arc and comes back on the inner one.
        assert!((pts[0].x + 10.0).abs() < 1e-4);
        assert!((pts[pts.len() - 1].x + 5.0).abs() < 1e-4);
    }
}
