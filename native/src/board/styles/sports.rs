//! The broadcast styles: graphics after sports TV and sportsbooks, each its
//! own object. Structure only from the references (nothing copied):
//! - Scorebug: NBC's Super Bowl LVI package by Jacob LaPlante,
//!   behance.net/gallery/140188833 (two team slabs meeting at a clock).
//! - Tale of the tape: ProBox TV by Vadim Rzhavin, behance.net/gallery/246085399
//!   (a hard split between two corners, condensed capitals, stat lines).
//! - Timing tower: F1 graphics recreations by Patrick Lomasney,
//!   behance.net/gallery/226295085 (position, code tile, gap readout).
//! - Tote board: racetrack pool boards, pools and tickets per runner and a
//!   total (computerhistory.org/blog/racetrack-betting-mechanized/).
//! - Odds board: Outlier's sportsbook UI, behance.net/gallery/211794343
//!   (odds pills, which way they moved, a line chart).
//! - Momentum: a centre-zero win-probability chart, as NFL broadcasts show.
//! - The result wipe: Esports World Cup 2026, behance.net/gallery/254801935
//!   (a giant extended word cropped off the frame, wiping across).

use super::{compact, ease_out_cubic, grouped, mix, people, Board, Kit, Pen, Phase, Read, State, Trail, WIPE_SECS};
use crate::theme::{self, CardShape};
use core_bot::store::Icons;
use egui::epaint::Mesh;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Pos2, Rect, Shape, Stroke, Vec2};

pub const SCOREBUG: Vec2 = vec2(760.0, 124.0);
pub const TAPE: Vec2 = vec2(520.0, 360.0);
pub const TOWER: Vec2 = vec2(300.0, 300.0);
pub const TOTE: Vec2 = vec2(700.0, 262.0);
pub const ODDS: Vec2 = vec2(680.0, 200.0);
pub const MOMENTUM: Vec2 = vec2(680.0, 230.0);

/// Up and down, wherever odds move: green and red as sportsbooks use them,
/// whatever the palette.
const UP: Color32 = Color32::from_rgb(0x22, 0xC5, 0x5E);
const DOWN: Color32 = Color32::from_rgb(0xEF, 0x44, 0x44);

/// The broadcast styles: the ones that end with the result wipe.
pub fn broadcast(shape: CardShape) -> bool {
    matches!(shape, CardShape::Scorebug | CardShape::Tape | CardShape::Tower | CardShape::Tote | CardShape::Odds | CardShape::Momentum)
}

/// Words on a side's colour at `glow`: its own words while lit, plain
/// white or black on the grey when out.
fn words_on(kit: &Kit, k: usize, glow: f32) -> Color32 {
    mix(theme::ink_on(kit.off()), kit.on[k], glow)
}

/// A slanted bar (parallelogram) in screen points, leaning right by `lean`.
fn slant(pen: &Pen, r: Rect, lean: f32, fill: Color32) {
    let l = lean * pen.s;
    pen.poly(vec![pos2(r.left() + l, r.top()), pos2(r.right() + l, r.top()), pos2(r.right(), r.bottom()), pos2(r.left(), r.bottom())], fill);
}

/// A triangle pointing up or down: which way the odds moved.
fn arrow(pen: &Pen, c: Pos2, r: f32, up: bool, fill: Color32) {
    let (r, d) = (r * pen.s, if up { -1.0 } else { 1.0 });
    pen.poly(vec![c + vec2(0.0, d * r), c + vec2(r, -d * r * 0.7), c + vec2(-r, -d * r * 0.7)], fill);
}

/// A light streak sweeping across `r` once every `period` seconds.
fn flare(pen: &Pen, r: Rect, period: f64) {
    let q = ((pen.now % period) / period) as f32;
    let s = pen.s;
    let x = r.left() - 120.0 * s + q * (r.width() + 240.0 * s);
    let clip = pen.p.with_clip_rect(r.intersect(pen.p.clip_rect()));
    for (w, a) in [(70.0, 18), (26.0, 40)] {
        let (w, d) = (w * s, 40.0 * s);
        clip.add(Shape::convex_polygon(vec![pos2(x, r.top()), pos2(x + w, r.top()), pos2(x + w - d, r.bottom()), pos2(x - d, r.bottom())], Color32::from_white_alpha(a), Stroke::NONE));
    }
}

/// The points line every broadcast style ends on: in play, paid out, or
/// handed back. Every digit while it's short, "12.5B" past that.
fn pot_words(r: &Read, total: u64) -> Option<(Option<crate::emoji::Slot>, String)> {
    let (icon, n, side) = r.pot?;
    let say = if total >= 1_000_000_000 { compact(n) } else { grouped(n) };
    let what = match (icon, side) {
        (None, _) => "PTS REFUNDED",
        (_, Some(_)) => "PTS PAID OUT",
        _ => "PTS IN PLAY",
    };
    Some((icon, format!("{say} {what}")))
}

/// The points line centred on `c`, its icon before it, no wider than `max`.
#[allow(clippy::too_many_arguments)]
fn pot_line(pen: &Pen, kit: &Kit, c: Pos2, r: &Read, st: &State, icons: &Icons, size: f32, max: f32, color: Color32) -> bool {
    let Some((icon, text)) = pot_words(r, st.total) else { return false };
    let icon_w = size * 1.1;
    let w = pen.width(&text, kit.font, size, max - icon_w - 6.0) / pen.s;
    let x0 = c.x - (icon_w + 6.0 + w) * pen.s / 2.0;
    pen.icon(pos2(x0 + icon_w * pen.s / 2.0, c.y), icons, icon, icon_w);
    pen.line(pos2(x0 + (icon_w + 6.0) * pen.s, c.y), Align2::LEFT_CENTER, &text, kit.font, size, max - icon_w - 6.0, color);
    true
}

/// A side's answer in capitals, or a dash with none to show.
fn name(r: &Read, k: usize) -> String {
    r.labels.as_ref().map_or_else(|| "—".to_owned(), |l| l[k].to_uppercase())
}

// -------------------------------------------------------------- scorebug ---

/// Two team slabs meeting at a round clock, a tab above with the question,
/// a rail below with the points. Each side's share is its score.
pub(super) fn scorebug(pen: &Pen, kit: &Kit, b: &Board, st: &State, r: &Read, icons: &Icons) {
    let (f, s) = (kit.font, pen.s);
    let mid = SCOREBUG.x / 2.0;
    if let Some((text, quiet)) = &r.top {
        let w = pen.width(&text.to_uppercase(), f, 15.0, 340.0) / s + 48.0;
        let tab = Rect::from_center_size(pen.at(mid, 14.0), vec2(w, 28.0) * s);
        pen.poly(vec![tab.left_bottom(), tab.left_top() + vec2(14.0 * s, 0.0), tab.right_top() - vec2(14.0 * s, 0.0), tab.right_bottom()], kit.card);
        pen.line(tab.center(), Align2::CENTER_CENTER, &text.to_uppercase(), f, 15.0, 340.0, if *quiet { kit.dim } else { kit.ink });
    }
    let bar = pen.rect(0.0, 34.0, SCOREBUG.x, 100.0);
    for k in 0..2 {
        let g = st.glow(k);
        let col = kit.lit(k, g);
        let words = words_on(kit, k, g);
        let slab = if k == 0 { pen.rect(0.0, 34.0, mid - 40.0, 100.0) } else { pen.rect(mid + 40.0, 34.0, SCOREBUG.x, 100.0) };
        pen.p.add(theme::vertical(slab, mix(col, Color32::WHITE, 0.08), mix(col, Color32::BLACK, 0.3)));
        // The emblem on a dark tile at the outer end.
        let tile = if k == 0 { pen.rect(0.0, 34.0, 68.0, 100.0) } else { pen.rect(SCOREBUG.x - 68.0, 34.0, SCOREBUG.x, 100.0) };
        pen.fill(tile, 0.0, Color32::from_black_alpha(90));
        r.emblems[k].paint_at(pen.ui, icons, tile.center(), 40.0 * r.pop[k] * s, g < 0.5);
        let (x, al) = if k == 0 { (84.0, Align2::LEFT_CENTER) } else { (SCOREBUG.x - 84.0, Align2::RIGHT_CENTER) };
        pen.line(pen.at(x, 58.0), al, &name(r, k), f, 28.0, 150.0, words);
        if r.labels.is_some() {
            let rec = format!("{} · {}", people(st.shown_votes[k], "PREDICTOR", "PREDICTORS"), compact(r.points[k]));
            pen.line(pen.at(x, 84.0), al, &rec, f, 13.0, 160.0, words.gamma_multiply(0.8));
        }
        // The score: the share, big, at the inner end.
        if let Some(pct) = r.pct(k, st.live) {
            let num = pct.trim_end_matches('%');
            let sx = if k == 0 { mid - 92.0 } else { mid + 92.0 };
            let score = pen.line(pen.at(sx, 67.0), Align2::CENTER_CENTER, num, f, 50.0, 70.0, words);
            if num != pct {
                pen.line(pos2(score.right() + 2.0 * s, pen.at(0.0, 76.0).y), Align2::LEFT_CENTER, "%", f, 18.0, 20.0, words.gamma_multiply(0.8));
            }
        }
    }
    if r.open {
        flare(pen, bar, 4.5);
    }
    // The clock: the time left on a metal medallion; a word once it's not
    // counting down.
    let c = pen.at(mid, 67.0);
    for (rad, col) in [(42.0, kit.accent), (39.0, mix(kit.alt, Color32::WHITE, 0.1)), (35.0, kit.alt), (30.0, mix(kit.alt, Color32::BLACK, 0.35))] {
        pen.p.circle_filled(c, rad * s, col);
    }
    let face = theme::ink_on(mix(kit.alt, Color32::BLACK, 0.35));
    match b.phase {
        Phase::Open { .. } => {
            pen.line(c - vec2(0.0, 5.0 * s), Align2::CENTER_CENTER, &r.word, f, 27.0, 54.0, face);
            pen.line(c + vec2(0.0, 16.0 * s), Align2::CENTER_CENTER, "TO LOCK", f, 9.0, 50.0, kit.dim);
        }
        Phase::Idle => {
            pen.line(c, Align2::CENTER_CENTER, "VS", f, 24.0, 50.0, face);
        }
        _ => {
            pen.line_fit(c, Align2::CENTER_CENTER, &r.word, f, 18.0, 52.0, 0.5, face);
        }
    }
    // The rail: the split as a hairline, and the points.
    let rail = pen.rect(60.0, 100.0, SCOREBUG.x - 60.0, 122.0);
    pen.poly(vec![rail.left_top(), rail.right_top(), rail.right_bottom() - vec2(12.0 * s, 0.0), rail.left_bottom() + vec2(12.0 * s, 0.0)], kit.card);
    if r.shares {
        let split = rail.left() + rail.width() * r.share[0];
        pen.p.line_segment([rail.left_top(), pos2(split, rail.top())], Stroke::new(3.0 * s, kit.lit(0, st.glow(0))));
        pen.p.line_segment([pos2(split, rail.top()), rail.right_top()], Stroke::new(3.0 * s, kit.lit(1, st.glow(1))));
    }
    let row = pen.at(mid, 112.0);
    if !pot_line(pen, kit, row, r, st, icons, 14.0, 560.0, kit.ink) {
        let text = match (&r.note, b.phase == Phase::Idle) {
            (Some(n), true) => format!("{} · {}", b.word.to_uppercase(), n),
            (Some(n), false) => n.clone(),
            (None, _) => b.word.to_uppercase(),
        };
        let t = pen.line(row, Align2::CENTER_CENTER, &text, f, 14.0, 540.0, kit.ink);
        if b.phase == Phase::Idle && b.waiting {
            super::breath(pen, pos2(t.left() - 10.0 * s, row.y), kit.ink);
        }
    }
}

// ------------------------------------------------------- tale of the tape ---

/// A hard split between two corners on a slant, each corner's name in big
/// capitals, and the numbers facing off down a stat ladder.
pub(super) fn tape(pen: &Pen, kit: &Kit, b: &Board, st: &State, r: &Read, icons: &Icons) {
    let (f, s) = (kit.font, pen.s);
    let mid = TAPE.x / 2.0;
    let lead = r.lead(st);
    pen.poly(vec![pen.at(0.0, 0.0), pen.at(286.0, 0.0), pen.at(234.0, TAPE.y), pen.at(0.0, TAPE.y)], kit.lit(0, st.glow(0)));
    pen.poly(vec![pen.at(286.0, 0.0), pen.at(TAPE.x, 0.0), pen.at(TAPE.x, TAPE.y), pen.at(234.0, TAPE.y)], kit.lit(1, st.glow(1)));
    // A rim light down the seam.
    pen.p.line_segment([pen.at(286.0, 0.0), pen.at(234.0, TAPE.y)], Stroke::new(3.0 * s, Color32::from_white_alpha(70)));
    // The header and the footer, on dark strips.
    let strip = kit.card.gamma_multiply(0.75);
    pen.fill(pen.rect(0.0, 0.0, TAPE.x, 34.0), 0.0, strip);
    pen.fill(pen.rect(0.0, TAPE.y - 42.0, TAPE.x, TAPE.y), 0.0, strip);
    if let Some((text, quiet)) = &r.top {
        pen.line(pen.at(mid, 17.0), Align2::CENTER_CENTER, &text.to_uppercase(), f, 19.0, TAPE.x - 40.0, if *quiet { kit.dim } else { kit.ink });
    }
    for k in 0..2 {
        let g = st.glow(k);
        let words = words_on(kit, k, g);
        let cx = if k == 0 { 128.0 } else { TAPE.x - 128.0 };
        pen.line(pen.at(cx, 52.0), Align2::CENTER_CENTER, if k == 0 { "CORNER A" } else { "CORNER B" }, f, 11.0, 150.0, words.gamma_multiply(0.7));
        r.emblems[k].paint_at(pen.ui, icons, pen.at(cx, 92.0), 52.0 * r.pop[k] * s, g < 0.5);
        let n = pen.line(pen.at(cx, 144.0), Align2::CENTER_CENTER, &name(r, k), f, 50.0, 200.0, words);
        if st.won == Some(k) {
            pen.fill(Rect::from_center_size(pos2(n.center().x, pen.at(0.0, 174.0).y), vec2(n.width().max(60.0 * s), 4.0 * s)), 0.0, kit.accent);
        }
    }
    // The clock in a diamond on the seam, a ring pulsing out while it's open.
    let c = pen.at(262.0, 96.0);
    let d = 30.0 * s;
    if r.open {
        let q = ((pen.now % 1.6) / 1.6) as f32;
        let ring = d + 18.0 * s * q;
        pen.p.add(Shape::closed_line(vec![c + vec2(0.0, -ring), c + vec2(ring, 0.0), c + vec2(0.0, ring), c + vec2(-ring, 0.0)], Stroke::new(2.0 * s, Color32::from_white_alpha((120.0 * (1.0 - q)) as u8))));
    }
    pen.poly(vec![c + vec2(0.0, -d), c + vec2(d, 0.0), c + vec2(0.0, d), c + vec2(-d, 0.0)], kit.alt);
    let word = if b.phase == Phase::Idle { "VS".to_owned() } else { r.word.clone() };
    pen.line_fit(c, Align2::CENTER_CENTER, &word, f, 19.0, 40.0, 0.5, theme::ink_on(kit.alt));
    // The stat ladder: each side's number either side of the stat's name;
    // the side ahead on each line in full.
    if r.labels.is_some() {
        let ahead = |a: u64, z: u64| if st.won.is_some() { lead } else { usize::from(z > a) };
        let pct = |k: usize| r.pct(k, st.live).unwrap_or_else(|| "–".to_owned());
        let rows: [(&str, [String; 2], usize); 3] = [
            ("SHARE", [pct(0), pct(1)], lead),
            ("PREDICTORS", [compact(st.shown_votes[0]), compact(st.shown_votes[1])], ahead(st.users[0], st.users[1])),
            ("POINTS", [compact(r.points[0]), compact(r.points[1])], ahead(r.points[0], r.points[1])),
        ];
        for (i, (stat, vals, top)) in rows.iter().enumerate() {
            let y = 204.0 + i as f32 * 36.0;
            pen.p.line_segment([pen.at(36.0, y - 18.0), pen.at(TAPE.x - 36.0, y - 18.0)], Stroke::new(1.0 * s, kit.accent.gamma_multiply(0.6)));
            let cw = pen.width(stat, f, 11.0, 96.0) / s + 20.0;
            pen.fill(Rect::from_center_size(pen.at(mid, y), vec2(cw, 20.0) * s), 3.0, kit.alt);
            pen.line(pen.at(mid, y), Align2::CENTER_CENTER, stat, f, 11.0, 96.0, theme::ink_on(kit.alt));
            for (k, v) in vals.iter().enumerate() {
                let x = if k == 0 { 128.0 } else { TAPE.x - 128.0 };
                let words = words_on(kit, k, st.glow(k));
                let (size, ink) = if k == *top { (28.0, words) } else { (24.0, words.gamma_multiply(0.55)) };
                pen.line(pen.at(x, y), Align2::CENTER_CENTER, v, f, size, 150.0, ink);
            }
        }
    } else if let Some(n) = &r.note {
        pen.line(pen.at(mid, 240.0), Align2::CENTER_CENTER, n, f, 16.0, TAPE.x - 60.0, kit.ink);
    }
    let foot = pen.at(mid, TAPE.y - 21.0);
    if !pot_line(pen, kit, foot, r, st, icons, 16.0, TAPE.x - 40.0, kit.ink) {
        let text = match (&r.note, r.labels.is_some()) {
            (Some(n), true) => n.clone(),
            _ => b.word.to_uppercase(),
        };
        pen.line(foot, Align2::CENTER_CENTER, &text, f, 16.0, TAPE.x - 40.0, kit.dim);
    }
}

// ----------------------------------------------------------- timing tower ---

/// Two rows ordered by share (P1, P2), each with a position box, a slanted
/// code tile and its share to a tenth, P2 with its gap to P1, and a glass
/// pane gliding over the leader.
pub(super) fn tower(pen: &Pen, kit: &Kit, b: &Board, st: &State, r: &Read, icons: &Icons) {
    let (f, s) = (kit.font, pen.s);
    let card = pen.rect(0.0, 0.0, TOWER.x, TOWER.y);
    pen.fill(card, 6.0, kit.card);
    // Faint hatching.
    let clip = pen.p.with_clip_rect(card.intersect(pen.p.clip_rect()));
    let mut x = -TOWER.y;
    while x < TOWER.x {
        clip.line_segment([pen.at(x, TOWER.y), pen.at(x + TOWER.y, 0.0)], Stroke::new(1.0 * s, Color32::from_white_alpha(7)));
        x += 9.0;
    }
    // The header: what's happening on a slanted tag, and the time left.
    pen.fill(pen.rect(0.0, 0.0, TOWER.x, 44.0), 6.0, kit.alt);
    let (tag, tag_fill) = match b.phase {
        Phase::Open { .. } => ("LIVE", Color32::from_rgb(0xE1, 0x06, 0x00)),
        Phase::Locked => ("LOCK", kit.off()),
        Phase::Checking => ("CHK", kit.off()),
        Phase::Final { .. } => ("FINAL", kit.accent),
        Phase::Refunded => ("VOID", kit.off()),
        Phase::Idle => ("IDLE", kit.off()),
    };
    let t = pen.rect(12.0, 12.0, 62.0, 32.0);
    slant(pen, t, 6.0, tag_fill);
    pen.line(t.center() + vec2(3.0 * s, 0.0), Align2::CENTER_CENTER, tag, f, 12.0, 44.0, theme::ink_on(tag_fill));
    pen.line(pen.at(76.0, 22.0), Align2::LEFT_CENTER, "PREDICTION", f, 14.0, 110.0, kit.ink);
    let corner = match (&b.phase, st.won) {
        (Phase::Open { .. }, _) => Some(r.word.clone()),
        (_, Some(_)) if st.stat => Some(r.word.clone()),
        _ => None,
    };
    if let Some(c) = corner {
        pen.line(pen.at(TOWER.x - 14.0, 22.0), Align2::RIGHT_CENTER, &c, f, 22.0, 90.0, kit.accent);
    }
    let q = r.top.as_ref().map_or_else(|| b.word.clone(), |(t, _)| t.clone());
    pen.line(pen.at(14.0, 62.0), Align2::LEFT_CENTER, &q.to_uppercase(), f, 13.0, TOWER.x - 28.0, kit.dim);

    // The rows, leader first.
    let lead = r.lead(st);
    for (pos, k) in [lead, 1 - lead].into_iter().enumerate() {
        let g = st.glow(k);
        let y = 84.0 + pos as f32 * 70.0;
        let row = pen.rect(10.0, y, TOWER.x - 10.0, y + 54.0);
        pen.fill(row, 4.0, Color32::from_white_alpha(8));
        let pb = pen.rect(10.0, y, 44.0, y + 54.0);
        let first = pos == 0 && (st.live || st.won.is_some());
        let pb_fill = if first { kit.ink } else { mix(kit.card, Color32::WHITE, 0.1) };
        pen.fill(pb, 4.0, pb_fill);
        pen.line(pb.center(), Align2::CENTER_CENTER, &(pos + 1).to_string(), f, 22.0, 30.0, theme::ink_on(pb_fill));
        // The code tile: the answer's first letters.
        let tile = pen.rect(54.0, y + 9.0, 110.0, y + 31.0);
        let fill = kit.lit(k, g);
        slant(pen, tile, 7.0, fill);
        let code: String = name(r, k).chars().take(4).collect();
        pen.line(tile.center() + vec2(3.5 * s, 0.0), Align2::CENTER_CENTER, &code, f, 14.0, 50.0, words_on(kit, k, g));
        r.emblems[k].paint_at(pen.ui, icons, pen.at(132.0, y + 20.0), 22.0 * r.pop[k] * s, g < 0.5);
        if r.labels.is_some() {
            pen.line(pen.at(54.0, y + 43.0), Align2::LEFT_CENTER, &people(st.shown_votes[k], "PRED", "PRED"), f, 11.0, 110.0, kit.dim);
        }
        let share = if r.shares { format!("{:.1}", r.share[k] * 100.0) } else { "–".into() };
        pen.line(pen.at(TOWER.x - 22.0, y + 20.0), Align2::RIGHT_CENTER, &share, f, 24.0, 80.0, mix(kit.dim, kit.ink, g));
        let sub = match (pos, st.won) {
            (0, Some(_)) => Some(("WINNER".to_owned(), kit.accent)),
            (0, None) if st.live => Some(("LEADER".to_owned(), kit.dim)),
            (1, None) if r.shares && st.live => Some((format!("GAP +{:.1}", (r.share[lead] - r.share[k]).abs() * 100.0), kit.accent)),
            _ => None,
        };
        if let Some((text, color)) = sub {
            pen.line(pen.at(TOWER.x - 22.0, y + 43.0), Align2::RIGHT_CENTER, &text, f, 11.0, 110.0, color);
        }
        // A rule in the side's colour as long as its share.
        if r.shares {
            pen.fill(pen.rect(10.0, y + 57.0, 10.0 + (TOWER.x - 20.0) * r.share[k], y + 60.0), 0.0, fill);
        }
        if first {
            // The glass pane on the leader, a shimmer running across it.
            let pane = row.expand(2.0 * s);
            pen.fill(pane, 6.0, kit.sides[k].gamma_multiply(0.14));
            pen.edge(pane, 6.0, 2.0, kit.sides[k]);
            if r.open {
                flare(pen, row, 3.0);
            }
        }
    }
    // The footer: the points, and pips, one per tenth of them, in each
    // side's colour.
    let y = 244.0;
    match st.pot(b) {
        (Some((icon, n, _)), _) => {
            let what = if icon.is_none() { "REFUNDED" } else if st.won.is_some() { "PAID OUT" } else { "POINTS" };
            pen.line(pen.at(14.0, y), Align2::LEFT_CENTER, what, f, 11.0, 90.0, kit.dim);
            let say = if st.total >= 1_000_000_000 { compact(n) } else { grouped(n) };
            pen.line(pen.at(TOWER.x - 14.0, y), Align2::RIGHT_CENTER, &say, f, 18.0, 170.0, kit.ink);
        }
        (None, note) => {
            if let Some(n) = note.or_else(|| r.note.clone()) {
                pen.line(pen.at(14.0, y), Align2::LEFT_CENTER, &n, f, 12.0, TOWER.x - 28.0, kit.dim);
            }
        }
    }
    if r.shares {
        let lit = (r.share[0] * 10.0).round() as usize;
        for i in 0..10 {
            let x = 14.0 + i as f32 * 27.4;
            slant(pen, pen.rect(x, y + 18.0, x + 23.0, y + 26.0), 3.0, if i < lit { kit.lit(0, st.glow(0)) } else { kit.lit(1, st.glow(1)) });
        }
    }
}

// -------------------------------------------------------------- tote board ---

/// A 5×7 glyph, top row first, as bit rows (high bit on the left); a blank
/// for anything else.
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
        'B' => &["11110", "10001", "10001", "11110", "10001", "10001", "11110"],
        'C' => &["01110", "10001", "10000", "10000", "10000", "10001", "01110"],
        'D' => &["11100", "10010", "10001", "10001", "10001", "10010", "11100"],
        'E' => &["11111", "10000", "10000", "11110", "10000", "10000", "11111"],
        'F' => &["11111", "10000", "10000", "11110", "10000", "10000", "10000"],
        'G' => &["01110", "10001", "10000", "10111", "10001", "10001", "01111"],
        'H' => &["10001", "10001", "10001", "11111", "10001", "10001", "10001"],
        'I' => &["01110", "00100", "00100", "00100", "00100", "00100", "01110"],
        'J' => &["00111", "00010", "00010", "00010", "00010", "10010", "01100"],
        'K' => &["10001", "10010", "10100", "11000", "10100", "10010", "10001"],
        'L' => &["10000", "10000", "10000", "10000", "10000", "10000", "11111"],
        'M' => &["10001", "11011", "10101", "10101", "10001", "10001", "10001"],
        'N' => &["10001", "10001", "11001", "10101", "10011", "10001", "10001"],
        'O' => &["01110", "10001", "10001", "10001", "10001", "10001", "01110"],
        'P' => &["11110", "10001", "10001", "11110", "10000", "10000", "10000"],
        'Q' => &["01110", "10001", "10001", "10001", "10101", "10010", "01101"],
        'R' => &["11110", "10001", "10001", "11110", "10100", "10010", "10001"],
        'S' => &["01111", "10000", "10000", "01110", "00001", "00001", "11110"],
        'T' => &["11111", "00100", "00100", "00100", "00100", "00100", "00100"],
        'U' => &["10001", "10001", "10001", "10001", "10001", "10001", "01110"],
        'V' => &["10001", "10001", "10001", "10001", "10001", "01010", "00100"],
        'W' => &["10001", "10001", "10001", "10101", "10101", "10101", "01010"],
        'X' => &["10001", "10001", "01010", "00100", "01010", "10001", "10001"],
        'Y' => &["10001", "10001", "01010", "00100", "00100", "00100", "00100"],
        'Z' => &["11111", "00001", "00010", "00100", "01000", "10000", "11111"],
        '.' => &["00000", "00000", "00000", "00000", "00000", "01100", "01100"],
        ',' => &["00000", "00000", "00000", "00000", "01100", "00100", "01000"],
        ':' => &["00000", "01100", "01100", "00000", "01100", "01100", "00000"],
        '-' | '–' | '—' => &["00000", "00000", "00000", "11111", "00000", "00000", "00000"],
        '+' => &["00000", "00100", "00100", "11111", "00100", "00100", "00000"],
        '/' => &["00000", "00001", "00010", "00100", "01000", "10000", "00000"],
        '%' => &["11000", "11001", "00010", "00100", "01000", "10011", "00011"],
        '#' => &["01010", "01010", "11111", "01010", "11111", "01010", "01010"],
        '?' => &["01110", "10001", "00001", "00010", "00100", "00000", "00100"],
        '!' => &["00100", "00100", "00100", "00100", "00100", "00000", "00100"],
        '\'' | '’' => &["00100", "00100", "01000", "00000", "00000", "00000", "00000"],
        '&' => &["01100", "10010", "10100", "01000", "10101", "10010", "01101"],
        '(' => &["00010", "00100", "01000", "01000", "01000", "00100", "00010"],
        ')' => &["01000", "00100", "00010", "00010", "00010", "00100", "01000"],
        _ => &["00000"; 7],
    };
    rows.map(|r| u8::from_str_radix(r, 2).unwrap_or(0))
}

/// LED text over `cells` character cells from `o` (screen points), `pitch`
/// apart dot to dot; unlit dots show faintly so the grid reads as a board.
fn leds(pen: &Pen, o: Pos2, text: &str, cells: usize, pitch: f32, on: Color32, off: Color32) {
    let chars: Vec<char> = text.chars().collect();
    // Too small for dots to show (a small sample, like Settings' style
    // tiles): the same words in plain type, so the board still reads.
    if pitch < 1.0 {
        let line: String = chars.iter().take(cells).collect();
        pen.p.text(o + vec2(0.0, -pitch * 0.5), egui::Align2::LEFT_TOP, line, egui::FontId::monospace(pitch * 8.0), on);
        return;
    }
    let dot = Vec2::splat(pitch * 0.78);
    for cell in 0..cells {
        let g = glyph(chars.get(cell).copied().unwrap_or(' '));
        for (row, bits) in g.iter().enumerate() {
            for col in 0..5 {
                let lit = (bits >> (4 - col)) & 1 == 1;
                let c = o + vec2((cell * 6 + col) as f32 * pitch, row as f32 * pitch);
                pen.p.rect_filled(Rect::from_center_size(c, dot), CornerRadius::same(1), if lit { on } else { off });
            }
        }
    }
}

/// `text` scrolled through `cells` cells, like a sign, when it doesn't fit.
fn marquee(text: &str, cells: usize, now: f64) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= cells {
        return text.to_owned();
    }
    let loop_: Vec<char> = chars.iter().copied().chain("     ".chars()).collect();
    let start = (now * 6.0) as usize % loop_.len();
    (0..cells).map(|i| loop_[(start + i) % loop_.len()]).collect()
}

/// A number in at most `width` LED cells: every digit, else "12.5B".
fn fits(n: u64, width: usize) -> String {
    let all = n.to_string();
    if all.len() <= width { all } else { compact(n) }
}

/// Amber LEDs on a black board: the question running across the top, the
/// time to lock, what each side pays (Twitch's own ratio: the pool over
/// that side's points), each side's pool and tickets, and the total.
pub(super) fn tote(pen: &Pen, kit: &Kit, b: &Board, st: &State, r: &Read) {
    let s = pen.s;
    let card = pen.rect(0.0, 0.0, TOTE.x, TOTE.y);
    pen.fill(card, 10.0, kit.alt);
    let inner = card.shrink(10.0 * s);
    pen.fill(inner, 4.0, kit.card);
    for c in [inner.left_top() + vec2(-5.0, -5.0) * s, inner.right_top() + vec2(5.0, -5.0) * s, inner.left_bottom() + vec2(-5.0, 5.0) * s, inner.right_bottom() + vec2(5.0, 5.0) * s] {
        pen.p.circle_filled(c, 2.5 * s, mix(kit.alt, Color32::WHITE, 0.25));
    }
    let pitch = 3.4 * s;
    let cells = 32;
    let line = |i: usize| inner.left_top() + vec2(14.0, 16.0 + i as f32 * 36.0) * s;
    let (amber, unlit) = (kit.ink, kit.dim);
    let blink = (pen.now % 1.0) < 0.5;

    let top = r.top.as_ref().map_or_else(|| b.word.clone(), |(t, _)| t.clone()).to_uppercase();
    leds(pen, line(0), &marquee(&top, cells, pen.now), cells, pitch, amber, unlit);
    let status = match b.phase {
        // The colon blinks once a second.
        Phase::Open { .. } => format!("TIME TO LOCK {:>7}", if blink { r.word.clone() } else { r.word.replace(':', " ") }),
        Phase::Locked => "LOCKED  AWAITING RESULT".into(),
        Phase::Checking => "CHECKING RESULT".into(),
        Phase::Final { .. } => {
            let w = st.won.unwrap_or(0) + 1;
            // OFFICIAL flashes for a few seconds once it's in.
            if st.since < 3.0 && !blink { format!("          WINNER  #{w}") } else { format!("OFFICIAL  WINNER  #{w}") }
        }
        Phase::Refunded => "ALL TICKETS REFUNDED".into(),
        Phase::Idle => r.note.clone().unwrap_or_default().to_uppercase(),
    };
    leds(pen, line(1), &marquee(&status, cells, pen.now), cells, pitch, amber, unlit);
    leds(pen, line(2), "# OUTCOME   PAYS    POOL    TIX", cells, pitch, mix(unlit, amber, 0.55), unlit);
    for k in 0..2 {
        let row = match &r.labels {
            Some(l) => {
                let label: String = l[k].to_uppercase().chars().take(8).collect();
                let pays = match r.points[k] {
                    0 => "--".to_owned(),
                    p => {
                        let x = (r.points[0] + r.points[1]) as f64 / p as f64;
                        if x >= 100.0 { format!("{x:.0}X") } else { format!("{x:.2}X") }
                    }
                };
                format!("{} {:<8}{:>6}{:>9}{:>7}", k + 1, label, pays, fits(r.points[k], 9), fits(st.shown_votes[k], 6))
            }
            None => format!("{} {:<8}{:>6}{:>9}{:>7}", k + 1, "---", "--", "--", "--"),
        };
        // The winner's row flashes in the accent for a few seconds.
        let flash = st.won == Some(k) && st.since < 3.0 && blink;
        let color = if flash { kit.accent } else { mix(mix(unlit, amber, 0.35), kit.lit(k, 1.0), st.glow(k)) };
        leds(pen, line(3 + k), &row, cells, pitch, color, unlit);
    }
    let total = r.points[0] + r.points[1];
    let foot = if r.labels.is_some() { format!("TOTAL {:>11}  {:>6} TIX", fits(total, 11), fits(st.users[0] + st.users[1], 6)) } else { "TOTAL          --      -- TIX".into() };
    leds(pen, line(5), &foot, cells, pitch, amber, unlit);
    // A slow scanline over the board.
    let y = inner.top() + ((pen.now * 40.0 * s as f64) % inner.height() as f64) as f32;
    pen.p.with_clip_rect(inner.intersect(pen.p.clip_rect())).rect_filled(Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 10.0 * s)), 0.0, Color32::from_white_alpha(6));
}

// -------------------------------------------------------------- odds board ---

/// A side's share as American odds with no margin: -223 for a 69%
/// favourite, +223 for the other side.
fn moneyline(p: f32) -> String {
    let p = p.clamp(0.01, 0.99);
    if p >= 0.5 { format!("-{}", (100.0 * p / (1.0 - p)).round()) } else { format!("+{}", (100.0 * (1.0 - p) / p).round()) }
}

/// A small line chart of `v` inside `r` (screen points), scaled to its own range.
fn sparkline(pen: &Pen, r: Rect, v: &[f32], color: Color32) {
    if v.len() < 2 {
        return;
    }
    let (lo, hi) = v.iter().fold((f32::MAX, f32::MIN), |(a, b), &x| (a.min(x), b.max(x)));
    let span = (hi - lo).max(0.02);
    let mid = (hi + lo) / 2.0;
    let pts: Vec<Pos2> = v.iter().enumerate().map(|(i, &x)| pos2(r.left() + r.width() * i as f32 / (v.len() - 1) as f32, r.center().y - r.height() * (x - mid) / span)).collect();
    pen.p.add(Shape::line(pts, Stroke::new(2.0 * pen.s, color)));
}

/// A sportsbook card: each side as an odds button with its line, which way
/// it moved, and its share over time; a bar for the time until it closes.
#[allow(clippy::too_many_arguments)]
pub(super) fn odds(pen: &Pen, kit: &Kit, b: &Board, st: &State, r: &Read, icons: &Icons, trail: &Trail) {
    let (f, s) = (kit.font, pen.s);
    let card = pen.rect(0.0, 0.0, ODDS.x, ODDS.y);
    pen.fill(card, 14.0, kit.card);
    pen.edge(card, 14.0, 1.0, kit.accent);
    // Header: what's happening, the question, and when the line closes.
    let (tag, tag_ink) = match b.phase {
        Phase::Open { .. } => ("LIVE LINE".to_owned(), UP),
        Phase::Locked => ("LINE LOCKED".into(), kit.dim),
        Phase::Checking => ("SETTLING".into(), kit.dim),
        Phase::Final { .. } => ("FINAL".into(), kit.ink),
        Phase::Refunded => ("VOID".into(), kit.dim),
        Phase::Idle => (b.word.to_uppercase(), kit.dim),
    };
    let dot = pen.at(22.0, 26.0);
    if r.open {
        let a = 0.4 + 0.6 * (0.5 + 0.5 * (pen.now * 4.0).sin()) as f32;
        pen.p.circle_filled(dot, 5.0 * s, UP.gamma_multiply(a));
    } else if b.phase == Phase::Idle && b.waiting {
        super::breath(pen, dot, kit.dim);
    } else {
        pen.p.circle_filled(dot, 5.0 * s, kit.dim.gamma_multiply(0.5));
    }
    let t = pen.line(pen.at(34.0, 26.0), Align2::LEFT_CENTER, &tag, f, 14.0, 170.0, tag_ink);
    let qx = (t.right() - pen.o.x) / s + 14.0;
    let right = if r.open { 170.0 } else { 20.0 };
    if let Some((text, quiet)) = &r.top {
        pen.line(pen.at(qx, 26.0), Align2::LEFT_CENTER, text, f, 20.0, ODDS.x - qx - right, if *quiet { kit.dim } else { kit.ink });
    }
    if r.open {
        pen.line(pen.at(ODDS.x - 20.0, 22.0), Align2::RIGHT_CENTER, &format!("CLOSES {}", r.word), f, 14.0, 140.0, kit.dim);
        let bar = pen.rect(ODDS.x - 150.0, 34.0, ODDS.x - 20.0, 38.0);
        pen.fill(bar, 2.0, kit.accent.gamma_multiply(0.6));
        let left = 1.0 - trail.elapsed(pen.now).unwrap_or(0.0);
        pen.fill(Rect::from_min_size(bar.min, vec2(bar.width() * left, bar.height())), 2.0, kit.sides[0]);
    }
    // The two odds buttons.
    let lead = r.lead(st);
    let moved = trail.moved(10.0);
    for k in 0..2 {
        let g = st.glow(k);
        let x = 20.0 + k as f32 * 324.0;
        let btn = pen.rect(x, 54.0, x + 316.0, 154.0);
        let fav = r.shares && k == lead && !st.grey;
        pen.fill(btn, 10.0, kit.alt);
        pen.edge(btn, 10.0, 1.5, if fav { kit.deep[k] } else { kit.accent });
        r.emblems[k].paint_at(pen.ui, icons, pen.at(x + 30.0, 84.0), 28.0 * r.pop[k] * s, g < 0.5);
        pen.line(pen.at(x + 54.0, 84.0), Align2::LEFT_CENTER, &name(r, k), f, 22.0, 110.0, mix(kit.dim, kit.ink, g));
        if r.labels.is_some() {
            let sub = match r.pct(k, st.live) {
                Some(pct) => format!("{} · {pct}", compact(st.shown_votes[k])),
                None => compact(st.shown_votes[k]),
            };
            pen.line(pen.at(x + 18.0, 130.0), Align2::LEFT_CENTER, &sub, f, 14.0, 110.0, kit.dim);
        }
        // The line, big; at the end, how it went.
        let (big, ink) = match (st.won, &b.phase) {
            (Some(w), _) if w == k => ("WON".to_owned(), kit.deep[k]),
            (Some(_), _) => ("LOST".to_owned(), kit.dim),
            (None, Phase::Refunded) => ("VOID".to_owned(), kit.dim),
            _ if r.shares => (moneyline(r.share[k]), if fav { kit.deep[k] } else { kit.ink }),
            _ => ("—".to_owned(), kit.dim),
        };
        let ml = pen.line(pen.at(x + 298.0, 88.0), Align2::RIGHT_CENTER, &big, f, 40.0, 150.0, ink);
        // Which way it moved in the last ten seconds: this side's share up
        // is its line shortening.
        if st.live && moved.abs() > 0.002 {
            let up = if k == 0 { moved > 0.0 } else { moved < 0.0 };
            let nudge = (pen.now * 3.0).sin() as f32 * 1.5 * s * if up { -1.0 } else { 1.0 };
            arrow(pen, pos2(ml.left() - 14.0 * s, ml.center().y + nudge), 6.0, up, if up { UP } else { DOWN });
        }
        // Its share over time.
        let series: Vec<f32> = trail.pts.iter().map(|&(_, v)| if k == 0 { v } else { 1.0 - v }).collect();
        if series.len() >= 2 {
            let trend = series[series.len() - 1] - series[0];
            let color = if trend > 0.002 { UP } else if trend < -0.002 { DOWN } else { kit.dim };
            sparkline(pen, pen.rect(x + 140.0, 118.0, x + 298.0, 142.0), &series, color.gamma_multiply(0.85 * g.max(0.4)));
        }
    }
    // Footer: the points in play, and how many picked.
    let foot = pen.at(0.0, ODDS.y - 22.0).y;
    let shown = match pot_words(r, st.total) {
        Some((icon, text)) => {
            pen.icon(pos2(pen.at(28.0, 0.0).x, foot), icons, icon, 15.0);
            pen.line(pos2(pen.at(42.0, 0.0).x, foot), Align2::LEFT_CENTER, &text, f, 14.0, 380.0, kit.ink);
            true
        }
        None => false,
    };
    if let (false, Some(n)) = (shown, &r.note) {
        pen.line(pos2(pen.at(20.0, 0.0).x, foot), Align2::LEFT_CENTER, n, f, 14.0, 420.0, kit.dim);
    }
    if r.labels.is_some() {
        let all = people(st.shown_votes[0] + st.shown_votes[1], "PREDICTOR", "PREDICTORS");
        pen.line(pos2(pen.at(ODDS.x - 20.0, 0.0).x, foot), Align2::RIGHT_CENTER, &all, f, 14.0, 200.0, kit.dim);
    }
}

// -------------------------------------------------------------- momentum ---

/// A win-probability chart, centre-zero: above the line is the first side,
/// below the second. The time axis runs to the lock, so the dotted part
/// ahead of the line is the time left.
#[allow(clippy::too_many_arguments)]
pub(super) fn momentum(pen: &Pen, kit: &Kit, b: &Board, st: &State, r: &Read, icons: &Icons, trail: &Trail) {
    let (f, s) = (kit.font, pen.s);
    let card = pen.rect(0.0, 0.0, MOMENTUM.x, MOMENTUM.y);
    pen.fill(card, 12.0, kit.card);
    if let Some((text, quiet)) = &r.top {
        pen.line(pen.at(20.0, 24.0), Align2::LEFT_CENTER, text, f, 18.0, 440.0, if *quiet { kit.dim } else { kit.ink });
    }
    let corner = match b.phase {
        Phase::Open { .. } => format!("LOCKS IN {}", r.word),
        _ => r.word.to_uppercase(),
    };
    let c = pen.line(pen.at(MOMENTUM.x - 20.0, 24.0), Align2::RIGHT_CENTER, &corner, f, 14.0, 180.0, kit.dim);
    if b.phase == Phase::Idle && b.waiting {
        super::breath(pen, pos2(c.left() - 10.0 * s, c.center().y), kit.dim);
    }
    let chart = pen.rect(20.0, 52.0, MOMENTUM.x - 130.0, MOMENTUM.y - 48.0);
    let mid = chart.center().y;
    for q in [0.0, 1.0] {
        let y = chart.top() + chart.height() * q;
        pen.p.line_segment([pos2(chart.left(), y), pos2(chart.right(), y)], Stroke::new(1.0 * s, kit.accent));
    }
    pen.p.line_segment([pos2(chart.left(), mid), pos2(chart.right(), mid)], Stroke::new(1.5 * s, kit.dim.gamma_multiply(0.6)));
    let elapsed = trail.elapsed(pen.now).unwrap_or(1.0);
    let now_x = chart.left() + chart.width() * elapsed;
    let mut x = now_x + 8.0 * s;
    while x < chart.right() {
        pen.p.circle_filled(pos2(x, mid), 1.2 * s, kit.dim.gamma_multiply(0.6));
        x += 8.0 * s;
    }

    // The line: each sample at its time, scaled so the biggest swing
    // nearly fills the chart; held level from the last sample to now.
    let (Some(start), Some(lock)) = (trail.start, trail.lock) else {
        // Nothing seen while it was open (shown first after it locked): no
        // history to draw, so just where it stands, at the right edge.
        if let Some(n) = &r.note {
            pen.line(pos2(chart.center().x, mid - 16.0 * s), Align2::CENTER_CENTER, n, f, 15.0, 500.0, kit.dim);
        } else if r.shares {
            let swing = (r.share[0] - 0.5).abs().max(0.1);
            let head = pos2(chart.right(), mid - (r.share[0] - 0.5) / swing * chart.height() * 0.45);
            let k = usize::from(r.share[0] < 0.5);
            pen.p.circle_filled(head, 5.0 * s, kit.lit(k, st.glow(k)));
        }
        sides(pen, kit, st, r, icons);
        chips(pen, kit, st, r, icons);
        return;
    };
    let span = (lock - start).max(1.0);
    let x_of = |t: f64| chart.left() + chart.width() * (((t - start) / span).clamp(0.0, 1.0)) as f32;
    let swing = trail.pts.iter().fold(0.1f32, |m, &(_, v)| m.max((v - 0.5).abs())).min(0.5);
    let y_of = |v: f32| mid - (v - 0.5) / swing * chart.height() * 0.45;
    let mut pts: Vec<(Pos2, f32)> = trail.pts.iter().map(|&(t, v)| (pos2(x_of(t), y_of(v)), v)).collect();
    if let Some(&(p, v)) = pts.last() {
        let end = if st.live { now_x } else { p.x };
        if end > p.x {
            pts.push((pos2(end, p.y), v));
        }
    }
    if pts.len() >= 2 {
        let fill = |_v: f32, k: usize| kit.lit(k, st.glow(k)).gamma_multiply(0.35);
        let mut mesh = Mesh::default();
        let mut quad = |a: Pos2, z: Pos2, color: Color32| {
            let i = mesh.vertices.len() as u32;
            for v in [a, z, pos2(z.x, mid), pos2(a.x, mid)] {
                mesh.colored_vertex(v, color);
            }
            mesh.add_triangle(i, i + 1, i + 2);
            mesh.add_triangle(i, i + 2, i + 3);
        };
        let side = |v: f32| usize::from(v < 0.5);
        for w in pts.windows(2) {
            let ((pa, a), (pz, z)) = (w[0], w[1]);
            if (a - 0.5) * (z - 0.5) < 0.0 {
                // Split exactly where it crosses the middle.
                let q = (0.5 - a) / (z - a);
                let pm = pos2(pa.x + (pz.x - pa.x) * q, mid);
                quad(pa, pm, fill(a, side(a)));
                quad(pm, pz, fill(z, side(z)));
            } else {
                quad(pa, pz, fill(a, side(a)));
            }
        }
        pen.p.add(Shape::mesh(mesh));
        for w in pts.windows(2) {
            let k = usize::from((w[0].0.y + w[1].0.y) / 2.0 > mid);
            pen.p.line_segment([w[0].0, w[1].0], Stroke::new(2.5 * s, kit.lit(k, st.glow(k))));
        }
    }
    // The head: now, glowing while it's live.
    if let Some(&(head, v)) = pts.last() {
        let k = usize::from(v < 0.5);
        let color = kit.lit(k, st.glow(k));
        if st.live {
            let glow = 0.5 + 0.5 * (pen.now * 3.0).sin() as f32;
            pen.p.circle_filled(head, (10.0 + 4.0 * glow) * s, color.gamma_multiply(0.18));
        }
        pen.p.circle_filled(head, 5.0 * s, color);
        pen.p.line_segment([pos2(head.x, chart.top()), pos2(head.x, chart.bottom())], Stroke::new(1.0 * s, Color32::from_white_alpha(40)));
    }
    sides(pen, kit, st, r, icons);
    chips(pen, kit, st, r, icons);
}

/// Momentum's right edge: each side, its share, top and bottom.
fn sides(pen: &Pen, kit: &Kit, st: &State, r: &Read, icons: &Icons) {
    let (f, s) = (kit.font, pen.s);
    if r.labels.is_some() {
        for k in 0..2 {
            let y = if k == 0 { 78.0 } else { MOMENTUM.y - 74.0 };
            let x = MOMENTUM.x - 20.0;
            r.emblems[k].paint_at(pen.ui, icons, pen.at(x - 92.0, y), 22.0 * r.pop[k] * s, st.glow(k) < 0.5);
            let pct = r.pct(k, st.live).unwrap_or_default();
            pen.line(pen.at(x, y - 9.0), Align2::RIGHT_CENTER, &pct, f, 26.0, 70.0, mix(kit.dim, kit.deep[k], st.glow(k)));
            pen.line(pen.at(x, y + 14.0), Align2::RIGHT_CENTER, &name(r, k), f, 12.0, 100.0, kit.dim);
        }
    }
}

/// Momentum's corner chips: how many picked each side, and the points.
fn chips(pen: &Pen, kit: &Kit, st: &State, r: &Read, icons: &Icons) {
    let (f, s) = (kit.font, pen.s);
    let y = MOMENTUM.y - 22.0;
    let mut x = 20.0;
    if r.labels.is_some() {
        let text = format!("{} · {} PREDICTORS", compact(st.shown_votes[0]), compact(st.shown_votes[1]));
        let w = pen.width(&text, f, 12.0, 220.0) / s + 20.0;
        pen.fill(pen.rect(x, y - 12.0, x + w, y + 12.0), 4.0, kit.alt);
        pen.line(pen.at(x + 10.0, y), Align2::LEFT_CENTER, &text, f, 12.0, 220.0, kit.ink);
        x += w + 10.0;
    }
    if let Some((icon, n, _)) = r.pot {
        let w = pen.points_width(n, st.total, f, 12.0, 240.0);
        pen.points(pen.at(x + w / 2.0, y), icons, icon, n, st.total, f, 12.0, 240.0, kit.alt, kit.ink);
    }
}

// ------------------------------------------------------ coming and going ---
//
// Each style comes and goes in its own way, after the Esports World Cup
// 2026 package (behance.net/gallery/254801935), where every graphic moves
// by its shape: a top bar opens out from a square in the middle, a callout
// unfolds out of a small tile and folds back or squashes to a line, a
// result card's panel sweeps in with its lines one after another.

/// One copy of the card drawn while it comes or goes: clipped to `clip` and
/// moved by `shift`, both in the card's own points, at `alpha`.
pub(super) struct Piece {
    pub clip: Rect,
    pub shift: Vec2,
    pub alpha: f32,
}

/// Drawn over the pieces: a bar (the line a card squashes to) or a dot.
pub(super) enum Mark {
    Bar(Rect, Color32),
    Dot(Pos2, f32, Color32),
}

pub(super) struct Motion {
    pub pieces: Vec<Piece>,
    pub marks: Vec<Mark>,
}

/// 0 at `a` seconds, 1 at `b`, eased out.
fn seg(t: f64, a: f64, b: f64) -> f32 {
    ease_out_cubic((t - a) / (b - a))
}

fn piece(x0: f32, y0: f32, x1: f32, y1: f32) -> Piece {
    Piece { clip: Rect::from_min_max(pos2(x0, y0), pos2(x1.max(x0), y1.max(y0))), shift: Vec2::ZERO, alpha: 1.0 }
}

/// `p` moved `dx` sideways as a whole panel, its clip with it, at `alpha`.
fn panel(p: Piece, dx: f32, alpha: f32) -> Piece {
    Piece { clip: p.clip.translate(vec2(dx, 0.0)), shift: vec2(dx, 0.0), alpha }
}

/// `r` scaled by `k` about its centre.
fn scaled(r: Rect, k: f32) -> Rect {
    Rect::from_center_size(r.center(), r.size() * k)
}

/// The card `t` seconds into coming in (`shown`) or going.
pub(super) fn motion(shape: CardShape, kit: &Kit, full: Vec2, shown: bool, t: f64) -> Motion {
    let (w, h) = (full.x, full.y);
    let mut marks = Vec::new();
    let pieces = match (shape, shown) {
        // Scorebug: the clock first, the slabs opening out from it (the top
        // bar's square in the middle). Out: squashed to a line, which pulls
        // in to the clock.
        (CardShape::Scorebug, true) => {
            let r = 46.0 * seg(t, 0.0, 0.2) + (w / 2.0 - 46.0) * seg(t, 0.15, 0.6);
            vec![piece(w / 2.0 - r, 0.0, w / 2.0 + r, h)]
        }
        (CardShape::Scorebug, false) => {
            let cy = 67.0;
            let hh = 60.0 * (1.0 - seg(t, 0.0, 0.28));
            let lw = w * (1.0 - seg(t, 0.22, 0.6));
            if lw > 1.0 {
                marks.push(Mark::Bar(Rect::from_center_size(pos2(w / 2.0, cy), vec2(lw, 3.0)), kit.ink));
            }
            vec![piece(0.0, cy - hh, w, cy + hh)]
        }
        // Tale of the tape: the two corners slide in from each side and
        // meet at the seam (the round-win panels). Out: pushed apart.
        (CardShape::Tape, true) => {
            let seam = w / 2.0;
            vec![
                panel(piece(0.0, 0.0, seam, h), -(seam + 40.0) * (1.0 - seg(t, 0.0, 0.5)), 1.0),
                panel(piece(seam, 0.0, w, h), (seam + 40.0) * (1.0 - seg(t, 0.08, 0.58)), 1.0),
            ]
        }
        (CardShape::Tape, false) => {
            let seam = w / 2.0;
            vec![
                panel(piece(0.0, 0.0, seam, h), -(seam + 40.0) * seg(t, 0.0, 0.5), 1.0 - seg(t, 0.2, 0.55)),
                panel(piece(seam, 0.0, w, h), (seam + 40.0) * seg(t, 0.06, 0.56), 1.0 - seg(t, 0.26, 0.6)),
            ]
        }
        // Timing tower: the status tag pops first, then each band unfolds
        // from the left, top to bottom (the player card). Out: folded back,
        // bottom first.
        (CardShape::Tower, true) => {
            let mut v = vec![Piece { clip: scaled(Rect::from_min_max(pos2(12.0, 12.0), pos2(68.0, 32.0)), seg(t, 0.0, 0.18)), shift: Vec2::ZERO, alpha: 1.0 }];
            for (i, (y0, y1)) in TOWER_BANDS.iter().enumerate() {
                let a = 0.12 + 0.09 * i as f64;
                v.push(piece(0.0, *y0, w * seg(t, a, a + 0.3), *y1));
            }
            v
        }
        (CardShape::Tower, false) => TOWER_BANDS
            .iter()
            .enumerate()
            .map(|(i, (y0, y1))| {
                let a = 0.08 * (TOWER_BANDS.len() - 1 - i) as f64;
                piece(0.0, *y0, w * (1.0 - seg(t, a, a + 0.3)), *y1)
            })
            .collect(),
        // Tote board: a lit line across the middle, then the board opens
        // from it, like a sign powering on. Out: shut to the line, the line
        // to a dot, the dot out.
        (CardShape::Tote, true) => {
            let lw = w * seg(t, 0.0, 0.25);
            let fade = 1.0 - seg(t, 0.35, 0.55);
            if fade > 0.0 {
                marks.push(Mark::Bar(Rect::from_center_size(pos2(w / 2.0, h / 2.0), vec2(lw, 3.0)), kit.ink.gamma_multiply(fade)));
            }
            let hh = h / 2.0 * seg(t, 0.2, 0.6);
            vec![piece(0.0, h / 2.0 - hh, w, h / 2.0 + hh)]
        }
        (CardShape::Tote, false) => {
            let hh = h / 2.0 * (1.0 - seg(t, 0.0, 0.28));
            let lw = 6.0 + (w - 6.0) * (1.0 - seg(t, 0.22, 0.5));
            let dot = 1.0 - seg(t, 0.5, 0.68);
            if t < 0.5 {
                marks.push(Mark::Bar(Rect::from_center_size(pos2(w / 2.0, h / 2.0), vec2(lw, 3.0)), kit.ink));
            } else if dot > 0.0 {
                marks.push(Mark::Dot(pos2(w / 2.0, h / 2.0), 5.0 * dot, kit.ink));
            }
            vec![piece(0.0, h / 2.0 - hh, w, h / 2.0 + hh)]
        }
        // Odds board: the live tile pops, the header runs out of it, then
        // each button drops in (the check-in tag). Out: folded back into
        // the tile, and the tile gone.
        (CardShape::Odds, true) => {
            let tile = Rect::from_min_max(pos2(0.0, 0.0), pos2(52.0, 52.0));
            let mut v = vec![Piece { clip: scaled(tile, seg(t, 0.0, 0.18)), shift: Vec2::ZERO, alpha: 1.0 }];
            v.push(piece(0.0, 0.0, 52.0 + (w - 52.0) * seg(t, 0.12, 0.45), 52.0));
            for (k, a) in [(0, 0.3), (1, 0.4)] {
                let s = seg(t, a, a + 0.32);
                let x0 = if k == 0 { 0.0 } else { w / 2.0 };
                let mut p = piece(x0, 52.0, x0 + w / 2.0, h);
                p.shift.y = -28.0 * (1.0 - s);
                p.alpha = s;
                v.push(p);
            }
            v
        }
        (CardShape::Odds, false) => {
            let cw = 52.0 + (w - 52.0) * (1.0 - seg(t, 0.0, 0.35));
            let ch = 52.0 + (h - 52.0) * (1.0 - seg(t, 0.12, 0.4));
            let k = 1.0 - seg(t, 0.4, 0.62);
            let clip = if t < 0.4 { Rect::from_min_size(Pos2::ZERO, vec2(cw, ch)) } else { scaled(Rect::from_min_size(Pos2::ZERO, Vec2::splat(52.0)), k) };
            vec![Piece { clip, shift: Vec2::ZERO, alpha: 1.0 }]
        }
        // Momentum: drawn on from the left behind a lit edge, like the line
        // it charts. Out: smeared off to the right (the replay sting).
        (CardShape::Momentum, true) => {
            let x = w * seg(t, 0.0, 0.6);
            let edge = 1.0 - seg(t, 0.55, 0.7);
            if edge > 0.0 {
                marks.push(Mark::Bar(Rect::from_min_max(pos2(x - 3.0, 0.0), pos2(x, h)), kit.sides[0].gamma_multiply(edge)));
            }
            vec![piece(0.0, 0.0, x, h)]
        }
        (CardShape::Momentum, false) => smear(w, h, seg(t, 0.0, 0.5), 1.0 - seg(t, 0.1, 0.5)),
        // Tug of war, Keycaps, Chat bubbles: whole, each part popping in
        // and out on its own as the style draws it (`Pen::part`); here only
        // a quick fade at the very start and end.
        // Room around it for a part that bounces past the edge.
        (_, true) => {
            let mut p = piece(-24.0, -24.0, w + 24.0, h + 24.0);
            p.alpha = seg(t, 0.0, 0.1);
            vec![p]
        }
        (_, false) => {
            let mut p = piece(-24.0, -24.0, w + 24.0, h + 24.0);
            p.alpha = 1.0 - seg(t, 0.6, 0.7);
            vec![p]
        }
    };
    Motion { pieces, marks }
}

/// The timing tower's bands, top to bottom: header, question, the rows,
/// and the points.
const TOWER_BANDS: [(f32, f32); 5] = [(0.0, 44.0), (44.0, 74.0), (74.0, 144.0), (144.0, 214.0), (214.0, 300.0)];

/// The card moved `q` of the way off to the right with fainter copies
/// trailing it, at `alpha`.
fn smear(w: f32, h: f32, q: f32, alpha: f32) -> Vec<Piece> {
    [(0.0, 1.0), (0.12, 0.35), (0.24, 0.15)]
        .iter()
        .map(|&(lag, a)| Piece { clip: Rect::from_min_size(Pos2::ZERO, vec2(w, h)), shift: vec2(w * 0.45 * (q - lag * q).max(0.0), 0.0), alpha: alpha * a })
        .collect()
}

// ------------------------------------------------------------ result wipe ---

/// The result, once, as it lands, a different way for each style: who won
/// takes over the card in their colour with their answer in giant
/// capitals cropped off its edges, holds, and gives the card back. On a
/// refund, in grey. `t` is seconds into it.
#[allow(clippy::too_many_arguments)]
pub(super) fn wipe(shape: CardShape, pen: &Pen, kit: &Kit, full: Vec2, b: &Board, st: &State, r: &Read, t: f64) {
    if !(0.0..WIPE_SECS).contains(&t) || !matches!(b.phase, Phase::Final { .. } | Phase::Refunded) {
        return;
    }
    let (fill, ink, word, caption) = match st.won {
        Some(w) => (kit.sides[w], kit.on[w], name(r, w), "WINNER"),
        None => (kit.off(), theme::ink_on(kit.off()), "REFUNDED".to_owned(), "NO CONTEST"),
    };
    let ends = Ends { fill, ink, word, caption };
    match shape {
        // The winner's slab runs across the clock to the far end, and back.
        CardShape::Scorebug => {
            let from = match st.won {
                Some(0) => Rect::from_min_max(pos2(0.0, 34.0), pos2(full.x / 2.0 - 40.0, 100.0)),
                Some(_) => Rect::from_min_max(pos2(full.x / 2.0 + 40.0, 34.0), pos2(full.x, 100.0)),
                None => Rect::from_center_size(pos2(full.x / 2.0, 67.0), vec2(80.0, 66.0)),
            };
            grow(pen, kit, full, t, from, &ends, st.won == Some(1));
        }
        // A panel across, its two lines after it one at a time, pushed off
        // one at a time (the result card).
        CardShape::Tape => lines(pen, kit, full, t, &ends),
        // The winning row grows over the tower, and back into its place.
        CardShape::Tower => {
            let from = if st.won.is_some() { Rect::from_min_max(pos2(10.0, 84.0), pos2(full.x - 10.0, 138.0)) } else { Rect::from_min_max(pos2(0.0, 0.0), pos2(full.x, 44.0)) };
            grow(pen, kit, full, t, from, &ends, false);
        }
        // The board clears and runs the answer across in giant lights.
        CardShape::Tote => lights(pen, kit, full, t, &ends, st.won),
        // The winning button opens over the card, and closes back.
        CardShape::Odds => {
            let from = match st.won {
                Some(k) => Rect::from_min_max(pos2(20.0 + k as f32 * 324.0, 54.0), pos2(336.0 + k as f32 * 324.0, 154.0)),
                None => Rect::from_min_max(pos2(0.0, 0.0), pos2(full.x, 52.0)),
            };
            grow(pen, kit, full, t, from, &ends, st.won == Some(1));
        }
        // The answer smears in from the left and off to the right.
        CardShape::Momentum => smeared(pen, kit, full, t, &ends),
        _ => {}
    }
}

/// What a result wipe shows: its colour, its words' colour, the answer, and
/// the small line above it.
struct Ends {
    fill: Color32,
    ink: Color32,
    word: String,
    caption: &'static str,
}

/// The giant word inside `clip` (screen points), its left edge at `x` (the
/// card's points from its left), with the caption over the card's corner.
fn giant(pen: &Pen, kit: &Kit, full: Vec2, clip: Rect, x: f32, ends: &Ends, alpha: f32) {
    let p = pen.p.with_clip_rect(clip.intersect(pen.p.clip_rect()));
    let ink = ends.ink.gamma_multiply(alpha);
    let size = (full.y * 0.8).min(170.0) * pen.s;
    let font = theme::card_font(kit.wipe, size);
    let g = p.layout_no_wrap(ends.word.clone(), font.clone(), ink);
    let y = theme::cap_top(&p, &font, pen.at(0.0, full.y / 2.0).y);
    p.galley(pos2(pen.at(x, 0.0).x, y), g, ink);
    if !ends.caption.is_empty() {
        let small = theme::card_font(kit.font, 12.0 * pen.s);
        p.text(pen.at(12.0, 10.0), Align2::LEFT_TOP, ends.caption, small, ink.gamma_multiply(0.8));
    }
}

/// `from` (the card's points) opening to the whole card over 0.4 s, the
/// word drifting in from the side it opened from, then closing back into
/// `from` and fading.
fn grow(pen: &Pen, kit: &Kit, full: Vec2, t: f64, from: Rect, ends: &Ends, from_right: bool) {
    let open = seg(t, 0.0, 0.4) * (1.0 - seg(t, 1.05, 1.45));
    let card = Rect::from_min_size(Pos2::ZERO, full);
    let r = Rect::from_min_max(from.min.lerp(card.min, open), from.max.lerp(card.max, open));
    let alpha = 1.0 - seg(t, 1.35, 1.6);
    let screen = Rect::from_min_max(pen.at(r.min.x, r.min.y), pen.at(r.max.x, r.max.y));
    pen.p.rect_filled(screen, 0.0, ends.fill.gamma_multiply(alpha));
    // A lit rim while it moves.
    let rim = (1.0 - seg(t, 0.3, 0.55)).max(seg(t, 1.05, 1.2) * (1.0 - seg(t, 1.3, 1.45)));
    if rim > 0.0 {
        pen.p.rect_stroke(screen, 0.0, Stroke::new(3.0 * pen.s, mix(ends.fill, Color32::WHITE, 0.6).gamma_multiply(rim * alpha)), egui::StrokeKind::Inside);
    }
    let travel = (1.0 - seg(t, 0.05, 0.6)) * 160.0;
    let drift = 30.0 - 60.0 * (t / WIPE_SECS) as f32;
    let x = 12.0 + drift + if from_right { travel } else { -travel };
    giant(pen, kit, full, screen, x, ends, alpha);
}

/// A panel sweeping in from the left, the caption and then the word sliding
/// in after it, then pushed off to the right one at a time, the panel last.
fn lines(pen: &Pen, kit: &Kit, full: Vec2, t: f64, ends: &Ends) {
    let (w, h) = (full.x, full.y);
    let lead = w * seg(t, 0.0, 0.3);
    let tail = w * seg(t, 1.2, 1.6);
    let band = Rect::from_min_max(pen.at(tail, 0.0), pen.at(lead, h));
    if band.width() <= 0.0 {
        return;
    }
    let p = pen.p.with_clip_rect(band.intersect(pen.p.clip_rect()));
    p.rect_filled(band, 0.0, ends.fill);
    p.rect_filled(Rect::from_x_y_ranges(band.right() - 6.0 * pen.s..=band.right(), band.y_range()), 0.0, mix(ends.fill, Color32::WHITE, 0.6));
    // Each line: in from the left, out to the right.
    let line_x = |a: f64, z: f64| -w * (1.0 - seg(t, a, a + 0.35)) + w * seg(t, z, z + 0.3);
    let cx = line_x(0.1, 1.0);
    let small = theme::card_font(kit.font, 16.0 * pen.s);
    p.text(pen.at(20.0 + cx, h * 0.2), Align2::LEFT_CENTER, ends.caption, small, ends.ink.gamma_multiply(0.85));
    let word = Ends { fill: ends.fill, ink: ends.ink, word: ends.word.clone(), caption: "" };
    giant(pen, kit, full, band, 12.0 + line_x(0.2, 1.1) - 40.0 * (t / WIPE_SECS) as f32, &word, 1.0);
}

/// The tote board cleared to its dots, the answer run across it in giant
/// lights (each dot a block of the board's), the winner's colour flashing
/// on the way in.
fn lights(pen: &Pen, kit: &Kit, full: Vec2, t: f64, ends: &Ends, won: Option<usize>) {
    let inner = Rect::from_min_max(pen.at(10.0, 10.0), pen.at(full.x - 10.0, full.y - 10.0));
    let p = pen.p.with_clip_rect(inner.intersect(pen.p.clip_rect()));
    let clear = seg(t, 0.0, 0.15) * (1.0 - seg(t, 1.45, 1.6));
    p.rect_filled(inner, 4.0 * pen.s, kit.card.gamma_multiply(clear));
    if clear < 0.99 {
        return;
    }
    let pitch = inner.height() / 9.0;
    let dot = Vec2::splat(pitch * 0.72);
    let top = inner.center().y - 3.0 * pitch;
    // The board's dots, unlit.
    let cols = (inner.width() / pitch) as usize + 1;
    for gy in 0..7 {
        for gx in 0..cols {
            p.rect_filled(Rect::from_center_size(pos2(inner.left() + (gx as f32 + 0.5) * pitch, top + gy as f32 * pitch), dot), CornerRadius::same(2), kit.dim);
        }
    }
    let on = match (won, ((t * 6.0) as u32).is_multiple_of(2) && t < 0.6) {
        (_, true) => kit.accent,
        (Some(k), false) => mix(kit.ink, kit.sides[k], 0.5),
        (None, false) => kit.ink,
    };
    let text: Vec<char> = format!("{} ", ends.word).chars().collect();
    let width = text.len() as f32 * 6.0 * pitch;
    let run = (inner.width() + width) as f64;
    let x0 = inner.right() - (run * ((t - 0.15) / 1.3).clamp(0.0, 1.0)) as f32;
    for (i, c) in text.iter().enumerate() {
        let g = glyph(*c);
        for (row, bits) in g.iter().enumerate() {
            for col in 0..5 {
                if (bits >> (4 - col)) & 1 == 1 {
                    let gx = ((x0 - inner.left()) / pitch).round() + (i * 6 + col) as f32;
                    let c = pos2(inner.left() + (gx + 0.5) * pitch, top + row as f32 * pitch);
                    if inner.contains(c) {
                        p.rect_filled(Rect::from_center_size(c, dot), CornerRadius::same(2), on);
                    }
                }
            }
        }
    }
}

/// A panel wiped in from the left, the word smearing in after it with
/// fainter copies trailing, then smearing off to the right as the panel
/// wipes away.
fn smeared(pen: &Pen, kit: &Kit, full: Vec2, t: f64, ends: &Ends) {
    let (w, h) = (full.x, full.y);
    let band = Rect::from_min_max(pen.at(w * seg(t, 1.25, 1.6), 0.0), pen.at(w * seg(t, 0.0, 0.3), h));
    if band.width() <= 0.0 {
        return;
    }
    pen.p.with_clip_rect(band.intersect(pen.p.clip_rect())).rect_filled(band, 0.0, ends.fill);
    let enter = seg(t, 0.08, 0.45);
    let leave = ((t - 1.0) / 0.45).clamp(0.0, 1.0) as f32;
    let leave = leave * leave;
    let x = -w * (1.0 - enter) + w * 1.2 * leave + 12.0;
    let speed = (1.0 - enter) + leave;
    for (i, a) in [(2, 0.15), (1, 0.35), (0, 1.0)] {
        let lag = i as f32 * 40.0 * speed * if leave > 0.0 { -1.0 } else { 1.0 };
        giant(pen, kit, full, band, x - lag, &Ends { fill: ends.fill, ink: ends.ink, word: ends.word.clone(), caption: if i == 0 { ends.caption } else { "" } }, a);
    }
}
