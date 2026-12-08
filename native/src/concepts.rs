//! Design explorations for the stream overlay, round two: sports-broadcast
//! and sportsbook graphics, each its own object with its own pieces,
//! colours and type. Test-only; `gallery_concepts` draws them to a PNG.
//! (Tug of war, Keycaps and Chat bubbles from round one are real styles
//! now, in `board/styles.rs`.)
//!
//! References, for structure only (nothing copied):
//! - Scorebug: NBC's Super Bowl LVI package by Jacob LaPlante,
//!   behance.net/gallery/140188833 (two team slabs meeting at a clock).
//! - Tale of the tape: ProBox TV by Vadim Rzhavin, behance.net/gallery/246085399
//!   (hard red/black split, condensed caps, stat lines).
//! - Timing tower: F1 graphics recreations by Patrick Lomasney,
//!   behance.net/gallery/226295085 (position, code tile, gap readout).
//! - Tote board: racetrack pool boards (computerhistory.org/blog/racetrack-betting-mechanized/),
//!   pools and tickets per runner plus a grand total.
//! - Odds board: Outlier's sportsbook UI, behance.net/gallery/211794343
//!   (odds pills, +/- movement, line chart).
//! - Momentum: a centre-zero win-probability chart, as NFL broadcasts show.

use crate::theme::{self, Font};
use egui::epaint::Mesh;
use egui::{Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

/// What every concept shows: one prediction, mid-way.
pub struct Sample {
    pub question: &'static str,
    pub labels: [&'static str; 2],
    pub emblems: [&'static str; 2],
    pub users: [u64; 2],
    pub points: [u64; 2],
    pub timer: &'static str,
    /// How far through the prediction window, 0..1.
    pub elapsed: f32,
    /// The first side's share over time, oldest first; the last is now.
    pub history: Vec<f32>,
}

impl Sample {
    pub fn open() -> Self {
        // A made-up run: even at first, a swing to the second side, then
        // the first pulling ahead.
        let history = (0..60)
            .map(|i| {
                let x = i as f32 / 59.0;
                0.5 + 0.19 * (x * 1.6 - 0.35).tanh() - 0.08 * (x * 9.0).sin() * (1.0 - x) + 0.015 * (x * 31.0).sin()
            })
            .collect();
        Sample {
            question: "Will we win this game?",
            labels: ["Win", "Lose"],
            emblems: ["🏆", "💀"],
            users: [128, 77],
            points: [41_250, 18_900],
            timer: "1:14",
            elapsed: 0.38,
            history,
        }
    }
    fn total(&self) -> u64 {
        self.points[0] + self.points[1]
    }
    fn share(&self, k: usize) -> f32 {
        let s = self.points[0] as f32 / self.total() as f32;
        if k == 0 { s } else { 1.0 - s }
    }
    fn pct(&self, k: usize) -> u32 {
        (self.share(k) * 100.0).round() as u32
    }
    /// What one point on side `k` pays back if it wins: Twitch's own ratio.
    fn pays(&self, k: usize) -> f32 {
        self.total() as f32 / self.points[k] as f32
    }
    /// The share as American odds, no margin: -223 for the favourite.
    fn moneyline(&self, k: usize) -> String {
        let p = self.share(k);
        if p >= 0.5 { format!("-{}", (100.0 * p / (1.0 - p)).round()) } else { format!("+{}", (100.0 * (1.0 - p) / p).round()) }
    }
    /// How far the first side's share moved over the last few samples.
    fn moved(&self) -> f32 {
        let n = self.history.len();
        self.history[n - 1] - self.history[n - 6]
    }
}

fn hex(h: u32) -> Color32 {
    Color32::from_rgb((h >> 16) as u8, (h >> 8) as u8, h as u8)
}

fn rr(p: &Painter, r: Rect, radius: f32, fill: Color32) {
    p.rect_filled(r, CornerRadius::same(radius.min(255.0) as u8), fill);
}

fn rs(p: &Painter, r: Rect, radius: f32, stroke: Stroke) {
    p.rect_stroke(r, CornerRadius::same(radius.min(255.0) as u8), stroke, StrokeKind::Inside);
}

fn txt(p: &Painter, at: Pos2, align: Align2, s: impl ToString, font: FontId, color: Color32) -> Rect {
    theme::text(p, at, align, s, font, color)
}

fn font(f: Font, size: f32) -> FontId {
    theme::card_font(f, size)
}

/// Condensed bold, the broadcast workhorse.
fn cond(size: f32) -> FontId {
    font(Font::Classic, size)
}

fn emoji(ui: &Ui, s: &str, c: Pos2, size: f32) {
    crate::emoji::paint_text(ui, s, c, size, false);
}

fn poly(p: &Painter, pts: Vec<Pos2>, fill: Color32) {
    p.add(Shape::convex_polygon(pts, fill, Stroke::NONE));
}

/// A slanted bar (parallelogram), leaning right by `lean`.
fn slant(p: &Painter, r: Rect, lean: f32, fill: Color32) {
    poly(p, vec![pos2(r.left() + lean, r.top()), pos2(r.right() + lean, r.top()), pos2(r.right(), r.bottom()), pos2(r.left(), r.bottom())], fill);
}

/// A triangle pointing up (or down): the odds moved.
fn arrow(p: &Painter, c: Pos2, r: f32, up: bool, fill: Color32) {
    let d = if up { -1.0 } else { 1.0 };
    poly(p, vec![c + vec2(0.0, d * r), c + vec2(r, -d * r * 0.7), c + vec2(-r, -d * r * 0.7)], fill);
}

/// A light streak sweeping across `r` once every `period` seconds.
fn flare(p: &Painter, r: Rect, t: f64, period: f64) {
    let q = ((t % period) / period) as f32;
    let x = r.left() - 120.0 + q * (r.width() + 240.0);
    let clip = p.with_clip_rect(r.intersect(p.clip_rect()));
    for (w, a) in [(70.0, 18), (26.0, 40)] {
        poly(&clip, vec![pos2(x, r.top()), pos2(x + w, r.top()), pos2(x + w - 40.0, r.bottom()), pos2(x - 40.0, r.bottom())], Color32::from_white_alpha(a));
    }
}

fn grouped(n: u64) -> String {
    crate::board::grouped(n)
}

// ---------------------------------------------------------------------------
// 1. Scorebug: two team slabs meeting at a round clock, a tab above with the
// question, a thin rail below with the points. The share is the score.

pub const SLAB: Vec2 = vec2(760.0, 124.0);

pub fn slab(ui: &Ui, o: Pos2, b: &Sample, t: f64) {
    let p = ui.painter();
    let teams = [(hex(0x2C56C9), hex(0x1E3A8A)), (hex(0xF26A3D), hex(0xC93A12))];
    let (ink, steel, rail) = (Color32::WHITE, hex(0x2A2E35), hex(0x111418));
    // The tab.
    let tab = Rect::from_center_size(pos2(o.x + SLAB.x / 2.0, o.y + 13.0), vec2(380.0, 26.0));
    poly(p, vec![tab.left_bottom(), tab.left_top() + vec2(14.0, 0.0), tab.right_top() - vec2(14.0, 0.0), tab.right_bottom()], rail);
    txt(p, tab.center(), Align2::CENTER_CENTER, b.question.to_uppercase(), font(Font::Esports, 15.0), ink);
    // The slabs.
    let bar = Rect::from_min_size(o + vec2(0.0, 34.0), vec2(SLAB.x, 66.0));
    for k in 0..2 {
        let (x0, x1) = if k == 0 { (bar.left(), bar.center().x - 40.0) } else { (bar.center().x + 40.0, bar.right()) };
        let r = Rect::from_x_y_ranges(x0..=x1, bar.y_range());
        p.add(theme::vertical(r, teams[k].0, teams[k].1));
        let dir = if k == 0 { 1.0 } else { -1.0 };
        let edge = |x: f32| if k == 0 { x } else { r.right() - (x - r.left()) };
        // The emblem's dark tile at the outer end.
        let tile = Rect::from_x_y_ranges(if k == 0 { r.left()..=r.left() + 68.0 } else { r.right() - 68.0..=r.right() }, r.y_range());
        rr(p, tile, 0.0, Color32::from_black_alpha(90));
        emoji(ui, b.emblems[k], tile.center(), 40.0);
        let al = if k == 0 { Align2::LEFT_CENTER } else { Align2::RIGHT_CENTER };
        txt(p, pos2(edge(r.left() + 84.0), r.top() + 24.0), al, b.labels[k].to_uppercase(), cond(28.0), ink);
        txt(p, pos2(edge(r.left() + 84.0), r.top() + 50.0), al, format!("{} PREDICTORS  ·  {}", b.users[k], grouped(b.points[k])), cond(13.0), Color32::from_white_alpha(200));
        // The score: the share, big, on the inner end.
        let sx = if k == 0 { r.right() - 46.0 } else { r.left() + 46.0 };
        let score = txt(p, pos2(sx - dir * 10.0, r.center().y), Align2::CENTER_CENTER, b.pct(k), cond(50.0), ink);
        txt(p, pos2(score.right() + 2.0, r.center().y + 10.0), Align2::LEFT_CENTER, "%", cond(18.0), Color32::from_white_alpha(200));
        let _ = dir;
    }
    flare(p, bar, t, 4.5);
    // The clock medallion.
    let c = bar.center();
    for (r, col) in [(42.0, hex(0x8A929C)), (39.0, hex(0x3A3F47)), (35.0, steel), (30.0, hex(0x1C1F24))] {
        p.circle_filled(c, r, col);
    }
    txt(p, c - vec2(0.0, 5.0), Align2::CENTER_CENTER, b.timer, cond(27.0), ink);
    txt(p, c + vec2(0.0, 16.0), Align2::CENTER_CENTER, "TO LOCK", cond(9.0), hex(0x9AA3AE));
    // The rail: the split as a hairline, and the points in play.
    let r = Rect::from_min_size(o + vec2(60.0, 100.0), vec2(SLAB.x - 120.0, 22.0));
    poly(p, vec![r.left_top(), r.right_top(), r.right_bottom() - vec2(12.0, 0.0), r.left_bottom() + vec2(12.0, 0.0)], rail);
    let split = r.left() + r.width() * b.share(0);
    p.line_segment([r.left_top(), pos2(split, r.top())], Stroke::new(3.0, teams[0].0));
    p.line_segment([pos2(split, r.top()), r.right_top()], Stroke::new(3.0, teams[1].0));
    emoji(ui, "🪙", pos2(r.center().x - 62.0, r.center().y + 1.0), 15.0);
    txt(p, pos2(r.center().x - 50.0, r.center().y + 1.0), Align2::LEFT_CENTER, format!("{} PTS IN PLAY", grouped(b.total())), cond(14.0), ink);
}

// ---------------------------------------------------------------------------
// 2. Tale of the tape: a hard red/black split, each corner's name in heavy
// condensed capitals, and the numbers facing off down a stat ladder.

pub const TAPE: Vec2 = vec2(520.0, 360.0);

pub fn tape(ui: &Ui, o: Pos2, b: &Sample, t: f64) {
    let p = ui.painter();
    let (red, black, white, rule) = (hex(0xC8102E), hex(0x0B0B0B), hex(0xF5F5F5), hex(0xE0303F));
    let at = |x: f32, y: f32| o + vec2(x, y);
    // The split, on a slant.
    poly(p, vec![at(0.0, 0.0), at(286.0, 0.0), at(234.0, TAPE.y), at(0.0, TAPE.y)], red);
    poly(p, vec![at(286.0, 0.0), at(TAPE.x, 0.0), at(TAPE.x, TAPE.y), at(234.0, TAPE.y)], black);
    // A rim light down the seam.
    p.line_segment([at(286.0, 0.0), at(234.0, TAPE.y)], Stroke::new(3.0, Color32::from_white_alpha(70)));
    // The header.
    rr(p, Rect::from_min_size(at(0.0, 0.0), vec2(TAPE.x, 34.0)), 0.0, Color32::from_black_alpha(150));
    txt(p, at(TAPE.x / 2.0, 17.0), Align2::CENTER_CENTER, b.question.to_uppercase(), cond(19.0), white);
    // Each corner.
    for k in 0..2 {
        let cx = if k == 0 { 128.0 } else { TAPE.x - 128.0 };
        txt(p, at(cx, 52.0), Align2::CENTER_CENTER, if k == 0 { "RED CORNER" } else { "BLACK CORNER" }, font(Font::Wide, 10.0), Color32::from_white_alpha(170));
        emoji(ui, b.emblems[k], at(cx, 92.0), 52.0);
        txt(p, at(cx, 144.0), Align2::CENTER_CENTER, b.labels[k].to_uppercase(), cond(50.0), white);
    }
    // The timer in a diamond on the seam, with a ring pulsing out of it.
    let c = at(262.0, 96.0);
    let q = ((t % 1.6) / 1.6) as f32;
    let d = 30.0;
    let ring = d + 18.0 * q;
    p.add(Shape::closed_line(vec![c + vec2(0.0, -ring), c + vec2(ring, 0.0), c + vec2(0.0, ring), c + vec2(-ring, 0.0)], Stroke::new(2.0, Color32::from_white_alpha((120.0 * (1.0 - q)) as u8))));
    poly(p, vec![c + vec2(0.0, -d), c + vec2(d, 0.0), c + vec2(0.0, d), c + vec2(-d, 0.0)], white);
    txt(p, c, Align2::CENTER_CENTER, b.timer, cond(19.0), black);
    // The stat ladder: left value, the stat, right value; the side ahead in
    // full white.
    let rows: [(&str, [String; 2], usize); 3] = [
        ("SHARE", [format!("{}%", b.pct(0)), format!("{}%", b.pct(1))], usize::from(b.share(1) > b.share(0))),
        ("PREDICTORS", [b.users[0].to_string(), b.users[1].to_string()], usize::from(b.users[1] > b.users[0])),
        ("POINTS", [grouped(b.points[0]), grouped(b.points[1])], usize::from(b.points[1] > b.points[0])),
    ];
    for (i, (name, vals, lead)) in rows.iter().enumerate() {
        let y = 196.0 + i as f32 * 44.0;
        p.line_segment([at(36.0, y - 22.0), at(TAPE.x - 36.0, y - 22.0)], Stroke::new(1.0, rule.gamma_multiply(0.6)));
        let chip = txt(p, at(TAPE.x / 2.0, y), Align2::CENTER_CENTER, name, font(Font::Wide, 10.0), Color32::TRANSPARENT).expand2(vec2(10.0, 6.0));
        rr(p, chip, 3.0, white);
        txt(p, chip.center(), Align2::CENTER_CENTER, name, font(Font::Wide, 10.0), black);
        for (k, v) in vals.iter().enumerate() {
            let x = if k == 0 { 128.0 } else { TAPE.x - 128.0 };
            let ink = if k == *lead { white } else { Color32::from_white_alpha(130) };
            txt(p, at(x, y), Align2::CENTER_CENTER, v, cond(if k == *lead { 30.0 } else { 26.0 }), ink);
        }
    }
    // The footer.
    let y = TAPE.y - 24.0;
    p.line_segment([at(36.0, y - 18.0), at(TAPE.x - 36.0, y - 18.0)], Stroke::new(1.0, rule.gamma_multiply(0.6)));
    txt(p, at(TAPE.x / 2.0, y), Align2::CENTER_CENTER, format!("{} POINTS ON THE LINE", grouped(b.total())), cond(16.0), white);
}

// ---------------------------------------------------------------------------
// 3. Timing tower: two rows ordered by share, a position box and a slanted
// code tile on each, the gap to the leader, and a glass pane over P1.

pub const TOWER: Vec2 = vec2(300.0, 300.0);

pub fn tower(ui: &Ui, o: Pos2, b: &Sample, t: f64) {
    let p = ui.painter();
    let (panel, head, white, grey, gold, purple) = (hex(0x1F1F2B), hex(0x101018), Color32::WHITE, hex(0x8E8EA0), hex(0xFFD400), hex(0x8B5CF6));
    let codes = [hex(0x00A3E0), hex(0xE10600)];
    let card = Rect::from_min_size(o, TOWER);
    rr(p, card, 6.0, panel);
    // Faint hatching.
    let clip = p.with_clip_rect(card.intersect(p.clip_rect()));
    let mut x = card.left() - TOWER.y;
    while x < card.right() {
        clip.line_segment([pos2(x, card.bottom()), pos2(x + TOWER.y, card.top())], Stroke::new(1.0, Color32::from_white_alpha(7)));
        x += 9.0;
    }
    // Header: what it is and the time left, which flashes gold under ten
    // seconds (here it just shows gold).
    let hr = Rect::from_min_size(o, vec2(TOWER.x, 44.0));
    rr(p, hr, 6.0, head);
    slant(p, Rect::from_min_size(o + vec2(12.0, 12.0), vec2(48.0, 20.0)), 6.0, codes[1]);
    txt(p, o + vec2(39.0, 22.0), Align2::CENTER_CENTER, "LIVE", font(Font::Esports, 12.0), white);
    txt(p, o + vec2(74.0, 22.0), Align2::LEFT_CENTER, "PREDICTION", font(Font::Esports, 14.0), white);
    txt(p, o + vec2(TOWER.x - 14.0, 22.0), Align2::RIGHT_CENTER, b.timer, font(Font::Esports, 22.0), gold);
    txt(p, o + vec2(14.0, 62.0), Align2::LEFT_CENTER, b.question.to_uppercase(), font(Font::Esports, 13.0), grey);
    // The rows, leader first.
    let order = if b.share(0) >= b.share(1) { [0, 1] } else { [1, 0] };
    for (pos, &k) in order.iter().enumerate() {
        let y = 84.0 + pos as f32 * 70.0;
        let row = Rect::from_min_size(o + vec2(10.0, y), vec2(TOWER.x - 20.0, 54.0));
        rr(p, row, 4.0, Color32::from_white_alpha(8));
        // Position box.
        let pb = Rect::from_min_size(row.min, vec2(34.0, 54.0));
        rr(p, pb, 4.0, if pos == 0 { white } else { hex(0x2C2C3C) });
        txt(p, pb.center(), Align2::CENTER_CENTER, pos + 1, font(Font::Esports, 22.0), if pos == 0 { head } else { white });
        // Code tile, slanted, and the emblem.
        slant(p, Rect::from_min_size(row.min + vec2(44.0, 9.0), vec2(56.0, 22.0)), 7.0, codes[k]);
        txt(p, row.min + vec2(75.0, 20.0), Align2::CENTER_CENTER, b.labels[k].to_uppercase().chars().take(4).collect::<String>(), font(Font::Esports, 14.0), white);
        emoji(ui, b.emblems[k], row.min + vec2(122.0, 20.0), 22.0);
        txt(p, row.min + vec2(44.0, 43.0), Align2::LEFT_CENTER, format!("{} PRED", b.users[k]), font(Font::Esports, 11.0), grey);
        // The share, and for P2 the gap to P1.
        txt(p, pos2(row.right() - 12.0, row.top() + 20.0), Align2::RIGHT_CENTER, format!("{:.1}", b.share(k) * 100.0), font(Font::Esports, 24.0), white);
        if pos == 1 {
            let gap = (b.share(order[0]) - b.share(k)) * 100.0;
            txt(p, pos2(row.right() - 12.0, row.top() + 43.0), Align2::RIGHT_CENTER, format!("GAP +{gap:.1}"), font(Font::Esports, 11.0), gold);
        } else {
            txt(p, pos2(row.right() - 12.0, row.top() + 43.0), Align2::RIGHT_CENTER, "LEADER", font(Font::Esports, 11.0), grey);
        }
        // A rule in the side's colour as long as its share.
        let rule = Rect::from_min_size(pos2(row.left(), row.bottom() + 3.0), vec2(row.width() * b.share(k), 3.0));
        rr(p, rule, 0.0, codes[k]);
        if pos == 0 {
            // The glass pane on the leader, a shimmer running across it.
            rr(p, row.expand(2.0), 6.0, purple.gamma_multiply(0.14));
            rs(p, row.expand(2.0), 6.0, Stroke::new(2.0, purple));
            flare(p, row, t, 3.0);
        }
    }
    // Footer: points, as sector pips: one per 10% of the pot.
    let y = TOWER.y - 56.0;
    txt(p, o + vec2(14.0, y), Align2::LEFT_CENTER, "POINTS", font(Font::Esports, 11.0), grey);
    txt(p, o + vec2(TOWER.x - 14.0, y), Align2::RIGHT_CENTER, grouped(b.total()), font(Font::Esports, 18.0), white);
    let lit = (b.share(0) * 10.0).round() as usize;
    for i in 0..10 {
        let r = Rect::from_min_size(o + vec2(14.0 + i as f32 * 27.4, y + 18.0), vec2(23.0, 8.0));
        slant(p, r, 3.0, if i < lit { codes[0] } else { codes[1] });
    }
}

// ---------------------------------------------------------------------------
// 4. Tote board: amber LEDs on a black board, every cell a 5×7 grid of dots;
// what each side pays, its pool, its tickets, and the total.

pub const TOTE: Vec2 = vec2(700.0, 230.0);

/// A 5×7 glyph, top row first, as bit rows (high bit on the left).
fn glyph(c: char) -> [u8; 7] {
    let rows: &[&str; 7] = match c.to_ascii_uppercase() {
        '0' => &["01110", "10001", "10011", "10101", "11001", "10001", "01110"],
        '1' => &["00100", "01100", "00100", "00100", "00100", "00100", "01110"],
        '2' => &["01110", "10001", "00001", "00010", "00100", "01000", "11111"],
        '3' => &["11111", "00010", "00100", "00010", "00001", "10001", "01110"],
        '4' => &["00010", "00110", "01010", "10010", "11111", "00010", "00010"],
        '5' => &["11111", "10000", "11110", "00001", "00001", "10001", "01110"],
        '6' => &["00110", "01000", "10000", "11110", "10001", "10001", "01110"],
        '7' => &["11111", "00001", "00010", "00100", "01000", "01000", "01000"],
        '8' => &["01110", "10001", "10001", "01110", "10001", "10001", "01110"],
        '9' => &["01110", "10001", "10001", "01111", "00001", "00010", "01100"],
        'A' => &["01110", "10001", "10001", "11111", "10001", "10001", "10001"],
        'C' => &["01110", "10001", "10000", "10000", "10000", "10001", "01110"],
        'D' => &["11100", "10010", "10001", "10001", "10001", "10010", "11100"],
        'E' => &["11111", "10000", "10000", "11110", "10000", "10000", "11111"],
        'F' => &["11111", "10000", "10000", "11110", "10000", "10000", "10000"],
        'G' => &["01110", "10001", "10000", "10111", "10001", "10001", "01111"],
        'H' => &["10001", "10001", "10001", "11111", "10001", "10001", "10001"],
        'I' => &["01110", "00100", "00100", "00100", "00100", "00100", "01110"],
        'K' => &["10001", "10010", "10100", "11000", "10100", "10010", "10001"],
        'L' => &["10000", "10000", "10000", "10000", "10000", "10000", "11111"],
        'M' => &["10001", "11011", "10101", "10101", "10001", "10001", "10001"],
        'N' => &["10001", "10001", "11001", "10101", "10011", "10001", "10001"],
        'O' => &["01110", "10001", "10001", "10001", "10001", "10001", "01110"],
        'P' => &["11110", "10001", "10001", "11110", "10000", "10000", "10000"],
        'R' => &["11110", "10001", "10001", "11110", "10100", "10010", "10001"],
        'S' => &["01111", "10000", "10000", "01110", "00001", "00001", "11110"],
        'T' => &["11111", "00100", "00100", "00100", "00100", "00100", "00100"],
        'U' => &["10001", "10001", "10001", "10001", "10001", "10001", "01110"],
        'W' => &["10001", "10001", "10001", "10101", "10101", "10101", "01010"],
        'X' => &["00000", "00000", "10001", "01010", "00100", "01010", "10001"],
        'Y' => &["10001", "10001", "01010", "00100", "00100", "00100", "00100"],
        '.' => &["00000", "00000", "00000", "00000", "00000", "01100", "01100"],
        ':' => &["00000", "01100", "01100", "00000", "01100", "01100", "00000"],
        '-' => &["00000", "00000", "00000", "11111", "00000", "00000", "00000"],
        '%' => &["11000", "11001", "00010", "00100", "01000", "10011", "00011"],
        '#' => &["01010", "01010", "11111", "01010", "11111", "01010", "01010"],
        _ => &["00000"; 7],
    };
    rows.map(|r| u8::from_str_radix(r, 2).unwrap_or(0))
}

/// LED text: `cells` character cells from `o`, `pitch` apart dot to dot;
/// unlit dots show faintly so the grid reads as a board.
fn leds(p: &Painter, o: Pos2, text: &str, cells: usize, pitch: f32, on: Color32, off: Color32) {
    let chars: Vec<char> = text.chars().collect();
    for cell in 0..cells {
        let g = glyph(chars.get(cell).copied().unwrap_or(' '));
        for (row, bits) in g.iter().enumerate() {
            for col in 0..5 {
                let lit = bits >> (4 - col) & 1 == 1;
                let c = o + vec2((cell * 6 + col) as f32 * pitch, row as f32 * pitch);
                p.rect_filled(Rect::from_center_size(c, Vec2::splat(pitch * 0.78)), CornerRadius::same(1), if lit { on } else { off });
            }
        }
    }
}

pub fn tote(ui: &Ui, o: Pos2, b: &Sample, t: f64) {
    let p = ui.painter();
    let (board, bezel, amber, dim, red) = (hex(0x0A0A0A), hex(0x2A2A2A), hex(0xFFB000), hex(0x2A1E00), hex(0xFF3B30));
    let card = Rect::from_min_size(o, TOTE);
    rr(p, card, 10.0, bezel);
    let inner = card.shrink(10.0);
    rr(p, inner, 4.0, board);
    for c in [inner.left_top() + vec2(-5.0, -5.0), inner.right_top() + vec2(5.0, -5.0), inner.left_bottom() + vec2(-5.0, 5.0), inner.right_bottom() + vec2(5.0, 5.0)] {
        p.circle_filled(c, 2.5, hex(0x5A5A5A));
    }
    let pitch = 3.4;
    let cells = ((inner.width() - 24.0) / (6.0 * pitch)) as usize;
    let line = |i: usize| inner.left_top() + vec2(14.0, 16.0 + i as f32 * 36.0);
    // The colon blinks once a second.
    let timer = if (t % 1.0) < 0.5 { b.timer.to_string() } else { b.timer.replace(':', " ") };
    leds(p, line(0), &format!("TIME TO LOCK {timer:>7}"), cells, pitch, amber, dim);
    leds(p, line(1), "# OUTCOME   PAYS    POOL   TIX", cells, pitch, amber.gamma_multiply(0.55), dim);
    for k in 0..2 {
        let row = format!("{} {:<8}{:>5.2}X{:>9}{:>6}", k + 1, b.labels[k].to_uppercase(), b.pays(k), b.points[k], b.users[k]);
        // The row whose payout just changed flashes red for a moment.
        let flash = k == 1 && (t % 5.0) < 0.6 && ((t * 6.0) as i64 % 2 == 0);
        leds(p, line(2 + k), &row, cells, pitch, if flash { red } else { amber }, dim);
    }
    leds(p, line(4), &format!("TOTAL {:>11}  {:>4} TIX", b.total(), b.users[0] + b.users[1]), cells, pitch, amber, dim);
    // A slow scanline over the board.
    let y = inner.top() + ((t * 40.0) % inner.height() as f64) as f32;
    p.with_clip_rect(inner).rect_filled(Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 10.0)), 0.0, Color32::from_white_alpha(6));
}

// ---------------------------------------------------------------------------
// 5. Odds board: a sportsbook-style card. Each side's share as a moneyline
// on a big odds button with its own sparkline and a ▲▼ for which way it
// moved; a bar for the time until the line closes.

pub const ODDS: Vec2 = vec2(680.0, 200.0);

/// A small line chart of `v` (0..1) inside `r`.
fn sparkline(p: &Painter, r: Rect, v: &[f32], color: Color32, width: f32) {
    let (lo, hi) = v.iter().fold((f32::MAX, f32::MIN), |(a, b), &x| (a.min(x), b.max(x)));
    let span = (hi - lo).max(0.02);
    let pts: Vec<Pos2> = v.iter().enumerate().map(|(i, &x)| pos2(r.left() + r.width() * i as f32 / (v.len() - 1) as f32, r.bottom() - r.height() * (x - lo) / span)).collect();
    p.add(Shape::line(pts, Stroke::new(width, color)));
}

pub fn odds(ui: &Ui, o: Pos2, b: &Sample, t: f64) {
    let p = ui.painter();
    let (bg, line, white, grey, green, red, teal) = (hex(0x0E0F10), hex(0x23262B), Color32::WHITE, hex(0x8A9099), hex(0x22C55E), hex(0xEF4444), hex(0x2DD4BF));
    let card = Rect::from_min_size(o, ODDS);
    rr(p, card, 14.0, bg);
    rs(p, card, 14.0, Stroke::new(1.0, line));
    // Header: a live tag, the question, and when the line closes.
    let pulse = 0.5 + 0.5 * (t * 4.0).sin() as f32;
    p.circle_filled(o + vec2(22.0, 26.0), 5.0, green.gamma_multiply(0.4 + 0.6 * pulse));
    txt(p, o + vec2(34.0, 26.0), Align2::LEFT_CENTER, "LIVE LINE", cond(14.0), green);
    txt(p, o + vec2(110.0, 26.0), Align2::LEFT_CENTER, b.question, cond(20.0), white);
    txt(p, o + vec2(ODDS.x - 20.0, 22.0), Align2::RIGHT_CENTER, format!("CLOSES {}", b.timer), cond(14.0), grey);
    let bar = Rect::from_min_size(o + vec2(ODDS.x - 150.0, 34.0), vec2(130.0, 4.0));
    rr(p, bar, 2.0, line);
    rr(p, Rect::from_min_size(bar.min, vec2(bar.width() * (1.0 - b.elapsed), 4.0)), 2.0, teal);
    // The two odds buttons.
    let moved = b.moved();
    for k in 0..2 {
        let r = Rect::from_min_size(o + vec2(20.0 + k as f32 * 324.0, 54.0), vec2(316.0, 100.0));
        let fav = b.share(k) >= 0.5;
        rr(p, r, 10.0, hex(0x16181B));
        rs(p, r, 10.0, Stroke::new(1.5, if fav { teal } else { line }));
        emoji(ui, b.emblems[k], r.min + vec2(30.0, 30.0), 28.0);
        txt(p, r.min + vec2(54.0, 30.0), Align2::LEFT_CENTER, b.labels[k].to_uppercase(), cond(22.0), white);
        txt(p, r.min + vec2(18.0, 76.0), Align2::LEFT_CENTER, format!("{} · {}%", b.users[k], b.pct(k)), cond(14.0), grey);
        // The moneyline, big.
        let ml = txt(p, pos2(r.right() - 18.0, r.top() + 34.0), Align2::RIGHT_CENTER, b.moneyline(k), cond(40.0), if fav { teal } else { white });
        // Which way it moved: this side's share up is its line shortening.
        let up = if k == 0 { moved > 0.0 } else { moved < 0.0 };
        let nudge = (t * 3.0).sin() as f32 * 1.5 * if up { -1.0 } else { 1.0 };
        arrow(p, pos2(ml.left() - 14.0, ml.center().y + nudge), 6.0, up, if up { green } else { red });
        // Its share over time.
        let series: Vec<f32> = b.history.iter().map(|&x| if k == 0 { x } else { 1.0 - x }).collect();
        sparkline(p, Rect::from_min_max(pos2(r.left() + 140.0, r.top() + 62.0), pos2(r.right() - 18.0, r.bottom() - 12.0)), &series, if up { green } else { red }.gamma_multiply(0.85), 2.0);
    }
    // Footer.
    txt(p, o + vec2(20.0, ODDS.y - 22.0), Align2::LEFT_CENTER, format!("HANDLE  {} PTS", grouped(b.total())), cond(14.0), white);
    txt(p, o + vec2(ODDS.x - 20.0, ODDS.y - 22.0), Align2::RIGHT_CENTER, format!("{} PREDICTORS", b.users[0] + b.users[1]), cond(14.0), grey);
}

// ---------------------------------------------------------------------------
// 6. Momentum: a win-probability chart, centre-zero. Above the line is the
// first side, below the second; the axis runs to the lock, so the empty
// part ahead of the line is the time left.

pub const MOMENTUM: Vec2 = vec2(680.0, 230.0);

pub fn momentum(ui: &Ui, o: Pos2, b: &Sample, t: f64) {
    let p = ui.painter();
    let (bg, grid, white, grey) = (hex(0x0B1220), hex(0x1E293B), Color32::WHITE, hex(0x94A3B8));
    let sides = [hex(0x38BDF8), hex(0xF43F5E)];
    let card = Rect::from_min_size(o, MOMENTUM);
    rr(p, card, 12.0, bg);
    txt(p, o + vec2(20.0, 24.0), Align2::LEFT_CENTER, b.question, font(Font::Esports, 18.0), white);
    txt(p, o + vec2(MOMENTUM.x - 20.0, 24.0), Align2::RIGHT_CENTER, format!("LOCKS IN {}", b.timer), font(Font::Esports, 14.0), grey);
    let chart = Rect::from_min_max(o + vec2(20.0, 48.0), o + vec2(MOMENTUM.x - 120.0, MOMENTUM.y - 44.0));
    let mid = chart.center().y;
    // Grid: the even line, quarter lines, and the minutes ahead dotted.
    for f in [0.25, 0.75] {
        let y = chart.top() + chart.height() * f;
        p.line_segment([pos2(chart.left(), y), pos2(chart.right(), y)], Stroke::new(1.0, grid));
    }
    p.line_segment([pos2(chart.left(), mid), pos2(chart.right(), mid)], Stroke::new(1.5, grey.gamma_multiply(0.6)));
    let now_x = chart.left() + chart.width() * b.elapsed;
    let mut x = now_x + 8.0;
    while x < chart.right() {
        p.circle_filled(pos2(x, mid), 1.2, grey.gamma_multiply(0.6));
        x += 8.0;
    }
    // The area, coloured by which side it's on; split exactly where it
    // crosses the middle.
    let y_of = |v: f32| mid - (v - 0.5) * 2.0 * (chart.height() / 2.0) / 0.4;
    let n = b.history.len();
    let x_of = |i: usize| chart.left() + (now_x - chart.left()) * i as f32 / (n - 1) as f32;
    let mut mesh = Mesh::default();
    let mut quad = |a: Pos2, z: Pos2, color: Color32| {
        let i = mesh.vertices.len() as u32;
        for v in [a, z, pos2(z.x, mid), pos2(a.x, mid)] {
            mesh.colored_vertex(v, color);
        }
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i, i + 2, i + 3);
    };
    let fill = |v: f32| if v >= 0.5 { sides[0].gamma_multiply(0.35) } else { sides[1].gamma_multiply(0.35) };
    for i in 0..n - 1 {
        let (a, z) = (b.history[i], b.history[i + 1]);
        let (pa, pz) = (pos2(x_of(i), y_of(a)), pos2(x_of(i + 1), y_of(z)));
        if (a - 0.5) * (z - 0.5) < 0.0 {
            let f = (0.5 - a) / (z - a);
            let pm = pos2(pa.x + (pz.x - pa.x) * f, mid);
            quad(pa, pm, fill(a));
            quad(pm, pz, fill(z));
        } else {
            quad(pa, pz, fill(a));
        }
    }
    p.add(Shape::mesh(mesh));
    let pts: Vec<Pos2> = (0..n).map(|i| pos2(x_of(i), y_of(b.history[i]))).collect();
    for w in pts.windows(2) {
        let c = if (w[0].y + w[1].y) / 2.0 <= mid { sides[0] } else { sides[1] };
        p.line_segment([w[0], w[1]], Stroke::new(2.5, c));
    }
    // The head: now, glowing.
    let head = pts[n - 1];
    let lead = if head.y <= mid { 0 } else { 1 };
    let glow = 0.5 + 0.5 * (t * 3.0).sin() as f32;
    p.circle_filled(head, 10.0 + 4.0 * glow, sides[lead].gamma_multiply(0.18));
    p.circle_filled(head, 5.0, sides[lead]);
    p.line_segment([pos2(now_x, chart.top()), pos2(now_x, chart.bottom())], Stroke::new(1.0, Color32::from_white_alpha(40)));
    // Right edge: each side, its share, top and bottom.
    for k in 0..2 {
        let y = if k == 0 { chart.top() + 22.0 } else { chart.bottom() - 22.0 };
        let x = MOMENTUM.x - 20.0;
        emoji(ui, b.emblems[k], o + vec2(x - 88.0, y - o.y), 22.0);
        txt(p, pos2(o.x + x, y - 9.0), Align2::RIGHT_CENTER, format!("{}%", b.pct(k)), font(Font::Esports, 26.0), sides[k]);
        txt(p, pos2(o.x + x, y + 14.0), Align2::RIGHT_CENTER, b.labels[k].to_uppercase(), font(Font::Esports, 12.0), grey);
    }
    // Corner chips.
    let y = MOMENTUM.y - 22.0;
    for (i, s) in [format!("{} · {} PREDICTORS", b.users[0], b.users[1]), format!("🪙 {} PTS", grouped(b.total()))].iter().enumerate() {
        let x = 20.0 + i as f32 * 200.0;
        let r = txt(p, o + vec2(x + 10.0, y), Align2::LEFT_CENTER, s, font(Font::Esports, 12.0), Color32::TRANSPARENT).expand2(vec2(10.0, 5.0));
        rr(p, r, 4.0, grid);
        if let Some(rest) = s.strip_prefix("🪙 ") {
            emoji(ui, "🪙", pos2(r.left() + 16.0, r.center().y), 13.0);
            txt(p, pos2(r.left() + 26.0, r.center().y), Align2::LEFT_CENTER, rest, font(Font::Esports, 12.0), white);
        } else {
            txt(p, pos2(r.left() + 10.0, r.center().y), Align2::LEFT_CENTER, s, font(Font::Esports, 12.0), white);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every concept over a busy backdrop, saved as a PNG:
    /// `GALLERY=out.png cargo test --release gallery_concepts -- --ignored`
    #[test]
    #[ignore]
    fn gallery_concepts() {
        let out = std::env::var("GALLERY").expect("GALLERY=path.png");
        let b = Sample::open();
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default().with_inner_size([1360.0, 880.0]).with_title("concepts"),
            event_loop_builder: Some(Box::new(|e| {
                use winit::platform::windows::EventLoopBuilderExtWindows;
                e.with_any_thread(true);
            })),
            ..Default::default()
        };
        let mut frames = 0u32;
        eframe::run_ui_native("concepts", options, move |ui, _| {
            let ctx = ui.ctx().clone();
            if frames == 0 {
                ctx.set_fonts(theme::fonts());
                egui_extras::install_image_loaders(&ctx);
            }
            frames += 1;
            let t = ctx.input(|i| i.time);
            let p = ui.painter();
            let full = ui.max_rect();
            p.rect_filled(full, 0.0, Color32::from_rgb(30, 40, 34));
            for (i, (c, r)) in [((60, 120, 80), 300.0), ((150, 110, 70), 220.0), ((70, 100, 170), 260.0), ((120, 120, 60), 180.0)].iter().enumerate() {
                p.circle_filled(pos2(200.0 + i as f32 * 360.0, if i % 2 == 0 { 260.0 } else { 700.0 }), *r, Color32::from_rgb(c.0, c.1, c.2));
            }
            slab(ui, pos2(20.0, 20.0), &b, t);
            tote(ui, pos2(20.0, 164.0), &b, t);
            momentum(ui, pos2(20.0, 414.0), &b, t);
            odds(ui, pos2(20.0, 664.0), &b, t);
            tape(ui, pos2(810.0, 20.0), &b, t);
            tower(ui, pos2(860.0, 404.0), &b, t);
            ctx.request_repaint();
            if frames == 200 {
                let out = out.clone();
                ctx.request_screenshot(move |img| {
                    let file = std::fs::File::create(&out).expect("create png");
                    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), img.size[0] as u32, img.size[1] as u32);
                    enc.set_color(png::ColorType::Rgba);
                    enc.set_depth(png::BitDepth::Eight);
                    let data: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
                    enc.write_header().unwrap().write_image_data(&data).unwrap();
                });
            }
            if frames == 220 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        })
        .expect("concepts window");
    }
}
