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

use crate::emoji::Slot;
use core_bot::store::Icons;
use crate::theme::{self, Look};
use core_bot::bot::PredictionView;
use egui::epaint::RectShape;
use egui::{pos2, vec2, Align2, Color32, ColorImage, CornerRadius, Mesh, Pos2, Rect, Sense, Shape, Stroke, TextureHandle, TextureOptions, Ui, Vec2};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Side {
    pub label: String,
    pub users: u64,
    pub points: u64,
}

/// What chat bets on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Win,
    Kills,
    Deaths,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    /// No prediction: the card says why in its pill.
    Idle,
    Open { secs_left: u64 },
    Locked,
    Checking,
    Final { first_won: bool },
    Refunded,
}

/// Everything the card shows.
#[derive(Debug, Clone, PartialEq)]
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
    let Some(t) = title.filter(|t| is_stat(Some(t))) else { return (Kind::Win, None) };
    let n = t.split(|c: char| !c.is_ascii_digit()).find(|s| !s.is_empty()).and_then(|s| s.parse().ok());
    (if t.trim_start().starts_with("Will I die ") { Kind::Deaths } else { Kind::Kills }, n)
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
        Side { users: o.map_or(0, |o| o.users), points: o.map_or(0, |o| o.points), label: t }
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
        Self { from: value, to: value, v: 0.0, t0: 0.0 }
    }

    /// The cubic's t² and t³ terms: ends on `to` at speed 0 after `ROLL_SECS`.
    fn terms(&self) -> (f64, f64) {
        let (d, v, s) = (self.to - self.from, self.v, ROLL_SECS);
        ((3.0 * d - 2.0 * v * s) / (s * s), (v * s - 2.0 * d) / (s * s * s))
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
        *self = Self { from, to, v, t0: if carried == 0.0 { start } else { now } };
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
    fn paint(&self, painter: &egui::Painter, center: Pos2, size: f32, color: Color32, now: f64, look: &Look) {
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
                    (c, digit_w, Rect::from_min_max(pos2(0.0, ink.min.y), pos2(digit_w, ink.max.y)))
                } else {
                    let g = painter.layout_no_wrap(c.to_string(), small.clone(), color);
                    let b = if g.mesh_bounds.is_positive() { g.mesh_bounds } else { Rect::NOTHING };
                    // Hung from the digits' top: its own ink top meets theirs.
                    let dy = ink.min.y - b.min.y;
                    (c, g.size().x, if b.is_positive() { b.translate(vec2(0.0, dy)) } else { Rect::NOTHING })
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
                let clip = Rect::from_min_max(pos2(x, top + ink.min.y - 1.0), pos2(x + digit_w, top + ink.max.y + 1.0));
                let p = painter.with_clip_rect(clip.intersect(painter.clip_rect()));
                let lo = v.floor();
                for d in [lo, lo + 1.0] {
                    if !(0.0..=9.0).contains(&d) {
                        continue;
                    }
                    let y = top + (d - v) * line_h;
                    if (y - top).abs() < line_h {
                        p.text(pos2(x, y), Align2::LEFT_TOP, format!("{}", d as u8), font.clone(), color);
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
        let (o0, o1, i1, i0) = (i as u32, i as u32 + 1, (2 * n - 2 - i) as u32, (2 * n - 1 - i) as u32);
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
        .map(|c| if c.is_ascii_digit() { slot } else { painter.layout_no_wrap(c.to_string(), font.clone(), Color32::WHITE).size().x })
        .sum()
}

fn digit_slot(painter: &egui::Painter, font: &egui::FontId) -> f32 {
    ('0'..='9').map(|d| painter.layout_no_wrap(d.to_string(), font.clone(), Color32::WHITE).size().x).fold(0.0, f32::max)
}

/// Draws `text` in tabular digits from `left`, its line top at `top`.
fn paint_tabular(painter: &egui::Painter, text: &str, font: &egui::FontId, color: Color32, left: f32, top: f32) {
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
        .map(|c| if c.is_ascii_digit() { digit } else { painter.layout_no_wrap(c.to_string(), look.card_font(size * 0.55), Color32::WHITE).size().x })
        .sum()
}

/// The widest the word pill's words can be: the pill stays between the two
/// emblems at their biggest (popping at 1.16 times), with 8 pt to spare.
const PILL_ROOM: f32 = NOMINAL.x - 2.0 * (52.0 + 44.0 * 1.16 + 8.0) - 40.0;
/// The widest a vote count can be: its tag (24 pt wider) stays 8 pt inside the card.
const TAG_ROOM: f32 = 2.0 * (52.0 - 8.0) - 24.0;
/// The widest the dial's number can be inside the hub.
const HUB_ROOM: f32 = 2.0 * HUB - 44.0;

fn chip(painter: &egui::Painter, c: Pos2, size: Vec2, fill: Color32, edge: Color32, s: f32) -> Rect {
    let r = Rect::from_center_size(c, size);
    let round = CornerRadius::same((r.height() / 2.0).min(255.0) as u8);
    painter.rect_filled(r, round, fill);
    painter.rect_stroke(r, round, Stroke::new(2.0 * s, edge), egui::StrokeKind::Inside);
    r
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
}

impl Scoreboard {
    /// Draws `b` filling `rect`, in `look`'s colours, with the streamer's icons.
    pub fn show(&mut self, ui: &mut Ui, rect: Rect, b: &Board, look: &Look, icons: &Icons) {
        let now = ui.input(|i| i.time);
        let animate = self.painted;
        self.painted = true;
        let size = vec2(NOMINAL.x, height(b));
        let s = (rect.width() / size.x).min(rect.height() / size.y);
        // Pinned to the top, so on stream the card grows downward and never jumps.
        let frame = Rect::from_min_size(pos2(rect.center().x - size.x * s / 2.0, rect.top()), size * s);
        let at = |x: f32, y: f32| pos2(frame.left() + x * s, frame.top() + y * s);
        let painter = ui.painter_at(rect);
        let hues = look.sides;
        let stat = b.kind != Kind::Win;
        let emblems = if stat { [Slot::Yes, Slot::No] } else { [Slot::Win, Slot::Lose] };
        let total = b.sides.as_ref().map_or(0, |s| s[0].points + s[1].points);
        let share = |k: usize| b.sides.as_ref().filter(|_| total > 0).map(|s| s[k].points as f32 / total as f32);
        let shown_total = count(&mut self.pot, total, now, animate);
        let users = |k: usize| b.sides.as_ref().map_or(0, |s| s[k].users);
        let shown_votes = [0, 1].map(|k| count(&mut self.votes[k], users(k), now, animate));
        let live = matches!(b.phase, Phase::Open { .. } | Phase::Locked | Phase::Checking);
        let won = match b.phase {
            Phase::Final { first_won } => Some(usize::from(!first_won)),
            _ => None,
        };
        // Which sides are lit: both while it runs, the winner at the end.
        let lit = |k: usize| live || won == Some(k);
        let grey = !live && won.is_none();
        // Seconds since it ended in front of the viewer; never, if it was
        // already over when first shown.
        let over = won.is_some() || b.phase == Phase::Refunded;
        if !over {
            self.ended = None;
        } else if animate && self.was_live && self.ended.is_none() {
            self.ended = Some(now);
        }
        self.was_live = live;
        let since = self.ended.map_or(f64::INFINITY, |t0| now - t0);
        // How lit a side shows: a side going dark fades over `FADE_SECS`.
        let fade = ease_out_cubic(since / FADE_SECS);
        let glow = |k: usize| if lit(k) { 1.0 } else { 1.0 - fade };

        // The card: its fill as a texture, made again only when the colours change.
        if self.texture.as_ref().is_none_or(|(k, _)| *k != look.card) {
            let image = fill_picture([4, 64], look.card[0], look.card[1]);
            match &mut self.texture {
                Some((k, t)) => {
                    t.set(image, TextureOptions::LINEAR);
                    *k = look.card;
                }
                None => self.texture = Some((look.card, ui.ctx().load_texture("scoreboard", image, TextureOptions::LINEAR))),
            }
        }
        let radius = CornerRadius::same((30.0 * s).min(255.0) as u8);
        if let Some((_, tex)) = &self.texture {
            painter.add(RectShape::filled(rect, radius, Color32::WHITE).with_texture(tex.id(), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0))));
        }
        painter.rect_stroke(rect, radius, Stroke::new(2.0 * s, look.rim), egui::StrokeKind::Inside);

        // The meter: the first side fills from the left, the second from the right.
        let c = at(CX, CY);
        let pi = std::f32::consts::PI;
        let target = if grey { 0.5 } else { share(0).unwrap_or(0.5) };
        if animate {
            self.needle.set(f64::from(target), now, now);
        } else {
            self.needle = Glide::at_rest(f64::from(target));
        }
        let first = self.needle.at(now) as f32;
        let split = pi * (1.0 - first);
        let behind = theme::lerp_color(look.card[0], look.card[1], 0.35);
        fill_sector(&painter, &sector(c, pi, 0.0, (RO + 12.0) * s, (RO + 2.0) * s), behind.blend(look.rim));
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
            painter.add(Shape::closed_line(pts, Stroke::new(3.0 * s, look.sep)));
        }
        // On a refund the needle fades out with the colours.
        let needle = if grey { 1.0 - fade } else { 1.0 };
        if needle > 0.0 {
            // Across the wedges only, so it never crosses the number in the hub.
            let on = |r: f32| pos2(c.x + r * s * split.cos(), c.y - r * s * split.sin());
            let (root, tip) = (on(RI - 2.0), on(RO - 14.0));
            for (w, color) in [(16.0, look.sep.gamma_multiply(needle)), (9.0, Color32::WHITE.gamma_multiply(needle))] {
                painter.line_segment([root, tip], Stroke::new(w * s, color));
                painter.circle_filled(root, w * s / 2.0, color);
                painter.circle_filled(tip, w * s / 2.0, color);
            }
        }
        // The question across the top, cut short with an ellipsis if it's long.
        if let Some(t) = &b.title {
            let mut job = egui::text::LayoutJob::simple_singleline(t.clone(), look.card_font(30.0 * s), look.text);
            job.wrap = egui::text::TextWrapping { max_width: (NOMINAL.x - 48.0) * s, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
            let g = painter.layout_job(job);
            let font = look.card_font(30.0 * s);
            painter.galley(pos2(c.x - g.size().x / 2.0, theme::cap_top(&painter, &font, at(CX, 30.0).y)), g, look.text);
        }
        let hub = sector(c, pi, 0.0, HUB * s, 0.0);
        fill_sector(&painter, &hub, look.hub);
        painter.add(Shape::closed_line(hub, Stroke::new(3.0 * s, look.pill_rim)));
        if stat {
            let icon = if b.kind == Kind::Kills { Slot::Kills } else { Slot::Deaths };
            icon.paint_at(ui, icons, at(CX, CY - 62.0), 26.0 * s, false);
        }
        // The number sits higher in the hub when an icon shares it with nothing above.
        let mid = at(CX, if stat { CY - 26.0 } else { CY - 36.0 });

        // The badge over the dial: who leads and by how much, or the count at the end.
        let stat_final = stat && won.is_some();
        let badge = match (won, live) {
            _ if stat_final => b.stat.map(|[v, n]| (format!("{v} / {n}"), won.unwrap_or(0))),
            (Some(w), _) => share(w).map(|x| (format!("{}%", percent(x)), w)),
            (None, true) => {
                let lead = usize::from(share(1).unwrap_or(0.0) > share(0).unwrap_or(0.0));
                share(lead).map(|x| (format!("{}%", percent(x)), lead))
            }
            _ => None,
        };
        if let Some((text, k)) = badge {
            self.roll.set(&text, now, animate);
            // In the leader's colour where it stands out on the hub (3:1, large
            // text in WCAG), else in the card's words colour.
            let ink = if theme::contrast(hues[k].fill, look.hub) >= 3.0 { hues[k].fill } else { look.text };
            let size = if stat { 44.0 } else { 58.0 } * s;
            let size = fit(size, roll_width(&painter, &text, size, look), HUB_ROOM * s);
            // Clipped to the hub, so digits rolling in never show below the dial.
            let hub_box = Rect::from_min_max(pos2(c.x - HUB * s, c.y - HUB * s), pos2(c.x + HUB * s, c.y - 3.0 * s));
            self.roll.paint(&painter.with_clip_rect(hub_box.intersect(painter.clip_rect())), mid, size, ink, now, look);
        } else if let (true, Some(n)) = (stat, b.n) {
            // Before a kills or deaths bet: its N where the badge goes.
            let t = format!("{n}+");
            let w = painter.layout_no_wrap(t.clone(), look.card_font(44.0 * s), look.text).size().x;
            theme::text(&painter, mid, Align2::CENTER_CENTER, t, look.card_font(fit(44.0 * s, w, HUB_ROOM * s)), look.text);
        }

        // The two emblems at the dial's ends, ringed in their side's colour when lit.
        for k in 0..2 {
            let x = if k == 0 { 52.0 } else { NOMINAL.x - 52.0 };
            let p = at(x, ROW_Y);
            // The winner: one ring of its colour pulses out, and it pops.
            let mut pop = 1.0;
            if won == Some(k) {
                if since < PULSE_SECS {
                    let q = since / PULSE_SECS;
                    let r = 44.0 + 40.0 * ease_out_cubic(q);
                    painter.circle_stroke(p, r * s, Stroke::new(4.0 * s, hues[k].fill.gamma_multiply(1.0 - q as f32)));
                }
                if since < POP_SECS {
                    pop += 0.16 * (std::f64::consts::PI * since / POP_SECS).sin() as f32;
                }
            }
            painter.circle_filled(p, 44.0 * pop * s, look.ring);
            let edge = theme::lerp_color(look.ring_off, hues[k].fill, glow(k));
            painter.circle_stroke(p, 42.5 * pop * s, Stroke::new(3.0 * s, edge));
            emblems[k].paint_at(ui, icons, p, 56.0 * pop * s, glow(k) < 0.5);
        }

        // The word in the middle.
        let word = match &b.phase {
            Phase::Idle => b.word.to_uppercase(),
            Phase::Open { secs_left } => format!("{}:{:02}", secs_left / 60, secs_left % 60),
            Phase::Locked => "LOCKED".into(),
            Phase::Checking => "CHECKING".into(),
            Phase::Final { .. } => "FINAL".into(),
            Phase::Refunded => "REFUNDED".into(),
        };
        // Big enough to read when the overlay is shrunk to half size.
        let breathe = b.phase == Phase::Idle && b.waiting;
        let dot = if breathe { 18.0 * s } else { 0.0 };
        // Smaller where a long word or a wide font would reach the emblems.
        let natural = painter.layout_no_wrap(word.clone(), look.card_font(36.0 * s), look.text).size().x;
        let font = look.card_font(fit(36.0 * s, natural, PILL_ROOM * s - dot));
        let g = painter.layout_no_wrap(word.clone(), font.clone(), look.text);
        let pill = chip(&painter, at(CX, ROW_Y), vec2(g.size().x + 40.0 * s + dot, 50.0 * s), look.pill, look.pill_rim, s);
        let text_x = pill.center().x + dot / 2.0;
        if breathe {
            // One slow breath every 1.6 s; a few frames a second is plenty.
            let a = 0.3 + 0.7 * (0.5 + 0.5 * (now * std::f64::consts::TAU / 1.6).sin()) as f32;
            let x = text_x - g.size().x / 2.0 - 12.0 * s;
            painter.circle_filled(pos2(x, pill.center().y), 5.0 * s, look.text.gamma_multiply(a));
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(80));
        }
        painter.galley(pos2(theme::ink_left(&g, text_x), theme::cap_top(&painter, &font, pill.center().y)), g, look.text);

        // Below it: the pot while it runs, the payout, the points handed back, or a quiet line.
        let mut note = b.note.clone();
        let pot = match (&b.phase, &b.sides) {
            (Phase::Final { .. }, Some(sd)) => {
                let w = won.unwrap_or(0);
                if sd[w].users == 0 {
                    note = Some(format!("Nobody picked {}", sd[w].label));
                    None
                } else {
                    Some((Some(Slot::Points), shown_total, Some(w)))
                }
            }
            (Phase::Refunded, Some(_)) if total > 0 => Some((None, shown_total, None)),
            (_, Some(_)) if live => Some((Some(Slot::Points), shown_total, None)),
            _ => None,
        };
        if let Some((icon, n, side)) = pot {
            let font = look.card_font(54.0 * s);
            let icon_w = 50.0 * s;
            let pill_w = |text_w: f32| icon_w + 12.0 * s + text_w + 52.0 * s;
            // Every digit while it fits on the card; past that, "12.5B".
            // Sized to the count it's heading for, so it holds still while
            // the number counts up inside it.
            let fits = pill_w(tabular_width(&painter, &grouped(total), &font)) <= (NOMINAL.x - 40.0) * s;
            let say = |v: u64| if fits { grouped(v) } else { compact(v) };
            let room = tabular_width(&painter, &say(total), &font).max(tabular_width(&painter, &say(n), &font));
            // Even the short form can be too wide in a wide font: then smaller.
            let max = (NOMINAL.x - 40.0) * s;
            let (font, room) = if pill_w(room) > max {
                let f = look.card_font(fit(54.0 * s, room, max - pill_w(0.0)));
                let r = tabular_width(&painter, &say(total), &f).max(tabular_width(&painter, &say(n), &f));
                (f, r)
            } else {
                (font, room)
            };
            let w = pill_w(room);
            let fill = side.map_or(look.pill, |k| theme::lerp_color(behind, hues[k].fill, 0.42));
            let (center, pill) = (at(CX, 414.0), vec2(w, 80.0 * s));
            // The payout: the winner's colour sweeps in from the left.
            let sweep = ease_out_cubic((since - SWEEP_DELAY) / SWEEP_SECS);
            let r = if side.is_some() && sweep < 1.0 {
                let r = chip(&painter, center, pill, look.pill, theme::wash(0.22), s);
                let shown = Rect::from_min_max(r.min, pos2(r.left() + r.width() * sweep, r.max.y));
                chip(&painter.with_clip_rect(shown.intersect(painter.clip_rect())), center, pill, fill, theme::wash(0.22), s);
                r
            } else {
                chip(&painter, center, pill, fill, theme::wash(0.22), s)
            };
            let x = r.left() + 22.0 * s;
            let at = pos2(x + icon_w / 2.0, r.center().y);
            match icon {
                Some(slot) => slot.paint_at(ui, icons, at, icon_w, false),
                None => crate::emoji::paint_text(ui, crate::emoji::REFUND, at, icon_w, false),
            }
            // Right-aligned, so the ones digit stays put as it counts.
            let text = say(n);
            let left = x + icon_w + 12.0 * s + room - tabular_width(&painter, &text, &font);
            paint_tabular(&painter, &text, &font, look.text, left, theme::cap_top(&painter, &font, r.center().y));
        } else if let Some(n) = &note {
            // Each wrapped line centred, not just the block: with halign
            // Center the galley's rows centre on its x (epaint LayoutJob).
            let mut job = egui::text::LayoutJob::simple(n.clone(), theme::body(18.0 * s), look.dim, 300.0 * s);
            job.halign = egui::Align::Center;
            job.wrap.max_rows = 2;
            job.wrap.overflow_character = Some('…');
            let wrap = painter.layout_job(job);
            painter.galley(at(CX, 374.0), wrap, look.dim);
        }
        if pot.is_some()
            && let Some(n) = &note
        {
            let mut job = egui::text::LayoutJob::simple_singleline(n.clone(), theme::body(18.0 * s), look.dim);
            job.wrap = egui::text::TextWrapping { max_width: (NOMINAL.x - 48.0) * s, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
            let g = painter.layout_job(job);
            let y = at(CX, 484.0).y;
            painter.galley(pos2(c.x - g.size().x / 2.0, y - g.size().y / 2.0), g, look.dim);
        }

        // How many viewers picked each side: a tag on the foot of its emblem,
        // in the side's colour while it's lit.
        if let (Some(_), false) = (&b.sides, b.phase == Phase::Idle) {
            for k in 0..2 {
                let x = if k == 0 { 52.0 } else { NOMINAL.x - 52.0 };
                let n = shown_votes[k];
                let text = compact(n);
                let goal = compact(users(k));
                let g = glow(k);
                let (fill, ink) = (theme::lerp_color(look.pill, hues[k].fill, g), theme::lerp_color(look.trail, hues[k].on, g));
                // Sized to stay readable on an overlay shrunk to half size.
                let font = look.card_font(30.0 * s);
                // Sized to the count it's heading for, digits in fixed slots, so
                // nothing shifts while it counts; smaller where it would reach
                // past the card's edge.
                let room = tabular_width(&painter, &goal, &font).max(tabular_width(&painter, &text, &font));
                let font = look.card_font(fit(30.0 * s, room, TAG_ROOM * s));
                let room = tabular_width(&painter, &goal, &font).max(tabular_width(&painter, &text, &font));
                let r = chip(&painter, at(x, ROW_Y + 48.0), vec2((room + 24.0 * s).max(48.0 * s), 38.0 * s), fill, look.ring, s);
                let left = r.center().x + room / 2.0 - tabular_width(&painter, &text, &font);
                paint_tabular(&painter, &text, &font, ink, left, theme::cap_top(&painter, &font, r.center().y));
            }
        }

        // For screen readers: the card as one sentence.
        let resp = ui.interact(rect, ui.scope_id().with("scoreboard"), Sense::hover());
        let summary = match &b.sides {
            Some(sd) if b.phase != Phase::Idle => {
                let pct = |k: usize| share(k).map_or(0, percent);
                format!("{} {}%, {} {}%. {word}", sd[0].label, pct(0), sd[1].label, pct(1))
            }
            _ => word.clone(),
        };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &summary));

        let counting = self.pot.moving(now) || self.votes.iter().any(|g| g.moving(now));
        let ending = since < SWEEP_DELAY + SWEEP_SECS;
        if self.roll.moving(now) || self.needle.moving(now) || counting || ending {
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every font, at the extremes the card can be asked to show: each word
    /// and number stays inside its own space, so nothing runs into anything
    /// else or off the card. Drawn by egui without a window.
    #[test]
    fn every_font_fits_every_extreme() {
        use crate::theme::Font;
        use core_bot::store::Colors;
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        egui_extras::install_image_loaders(&ctx);
        let input = || egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 800.0))), ..Default::default() };
        ctx.run_ui(input(), |_| {}).textures_delta.clear();

        let side = |label: &str, users: u64, points: u64| Side { label: label.into(), users, points };
        let long = "Will I get my first pentakill of the season in this very game?".to_string();
        let note = Some("Refunded because the game was a remake after someone never loaded in".to_string());
        let big = [side("Win", 999_999_999, 999_999_999_999), side("Lose", 999_999_999, 999_999_999_999)];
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
        for sides in [Some(big.clone()), Some([side("Win", 1, 1), side("Lose", 1, 1)]), Some([side("W", 999_999, 1), side("L", 7, 88_888_888)])] {
            for phase in [Phase::Open { secs_left: 5999 }, Phase::Locked, Phase::Checking, Phase::Final { first_won: true }, Phase::Final { first_won: false }, Phase::Refunded] {
                boards.push(card(Kind::Win, None, phase.clone(), sides.clone(), None));
                boards.push(card(Kind::Kills, Some(99), phase.clone(), sides.clone(), Some([999, 99])));
                boards.push(Board { note: note.clone(), ..card(Kind::Deaths, Some(99), phase, sides.clone(), Some([99, 99])) });
            }
        }
        // Nobody picked the winner, with a long label.
        boards.push(card(Kind::Win, None, Phase::Final { first_won: true }, Some([side(&long, 0, 0), side("Lose", 999_999, 999_999_999)]), None));
        for (kind, n) in [(Kind::Win, None), (Kind::Kills, Some(99))] {
            for waiting in [false, true] {
                boards.push(Board { note: note.clone(), waiting, ..card(kind, n, Phase::Idle, None, None) });
            }
        }

        for font in [Font::Classic, Font::Bubbly, Font::Chunky, Font::Arcade, Font::Wide, Font::Esports] {
            let look = Look::of(&Colors { font, ..Colors::default() });
            for b in &boards {
                let h = height(b);
                let mut board = Scoreboard::default();
                let mut out = ctx.run_ui(input(), |ui| board.show(ui, Rect::from_min_size(Pos2::ZERO, vec2(NOMINAL.x, h)), b, &look, &Icons::default()));
                out.textures_delta.clear();
                // Each space, in the card's own points: the title, the hub,
                // the word pill's inside, the tags' insides, the points pill,
                // and the quiet lines.
                let r = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
                let pill = (NOMINAL.x - PILL_ROOM) / 2.0;
                let words = [
                    r(24.0, 0.0, NOMINAL.x - 24.0, 64.0),
                    r(CX - HUB, CY - HUB, CX + HUB, CY),
                    r(pill, ROW_Y - 25.0, NOMINAL.x - pill, ROW_Y + 25.0),
                    r(20.0, ROW_Y + 29.0, 84.0, ROW_Y + 67.0),
                    r(NOMINAL.x - 84.0, ROW_Y + 29.0, NOMINAL.x - 20.0, ROW_Y + 67.0),
                    r(20.0, 374.0, NOMINAL.x - 20.0, 454.0),
                    r(20.0, 470.0, NOMINAL.x - 20.0, 498.0),
                    r(20.0, 360.0, NOMINAL.x - 20.0, h - 8.0),
                ];
                // Emoji: the emblems (popping) and the points pill's icon.
                let emblem = 44.0 * 1.16;
                let icons = [r(52.0 - emblem, ROW_Y - emblem, 52.0 + emblem, ROW_Y + emblem), r(NOMINAL.x - 52.0 - emblem, ROW_Y - emblem, NOMINAL.x - 52.0 + emblem, ROW_Y + emblem), words[5], words[1]];
                for c in &out.shapes {
                    let egui::Shape::Text(t) = &c.shape else { continue };
                    if !t.galley.mesh_bounds.is_positive() {
                        continue;
                    }
                    let ink = t.galley.mesh_bounds.translate(t.pos.to_vec2()).intersect(c.clip_rect).shrink(1.0);
                    if !ink.is_positive() {
                        continue;
                    }
                    let emoji = t.galley.job.sections.first().is_some_and(|s| s.format.font_id.family == theme::emoji_family());
                    let spaces: &[Rect] = if emoji { &icons } else { &words };
                    assert!(
                        spaces.iter().any(|s| s.contains_rect(ink)),
                        "{font:?} {:?} {:?}: {:?} at {ink:?} is outside its space",
                        b.kind,
                        b.phase,
                        t.galley.text()
                    );
                }
            }
        }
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
