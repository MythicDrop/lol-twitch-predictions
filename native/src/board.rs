//! The Scoreboard: the live bet as two sides facing off on one lit card,
//! after Apple Sports' game card. Shared by the main window, the setup
//! screen's sample and the stream overlay.
//!
//! Read it by colour and shape first: each side's emblem (🏆 💀, or ✅ ❌ on
//! a kills or deaths bet) glows from its corner as brightly as its share of
//! the points; the leader's number is bright, the trailer's recedes; at the
//! end the winner stays lit and the loser goes grey. Words are few: one pill
//! in the middle (time left, LOCKED, FINAL), the payout and the viewers.
//!
//! The numbers roll to new values (600 ms easeOutQuint, rippling right to
//! left 40 ms apart). Nothing animates while nothing changes.

use crate::emoji::Emoji;
use crate::theme::{self, display, Hue, DIM, FAINT, TEXT, TRAIL};
use core_bot::bot::PredictionView;
use egui::epaint::RectShape;
use egui::{pos2, vec2, Align2, Color32, ColorImage, CornerRadius, Pos2, Rect, Sense, TextureHandle, TextureOptions, Ui, Vec2};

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
const RIPPLE_SECS: f64 = 0.04;

/// easeOutQuint, the CSS `--ease-glide` (cubic-bezier(0.22, 1, 0.36, 1)).
fn ease_out_quint(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(5)
}

fn current(from: f32, to: f32, t0: f64, now: f64) -> f32 {
    let t = ((now - t0) / ROLL_SECS).clamp(0.0, 1.0) as f32;
    from + (to - from) * ease_out_quint(t)
}

/// One display number whose digits roll to their new values.
#[derive(Default)]
struct Roll {
    text: String,
    /// Per digit place (left to right): where it rolls from, to, and when.
    digits: Vec<(f32, f32, f64)>,
}

impl Roll {
    fn set(&mut self, text: &str, now: f64, animate: bool) {
        if self.text == text {
            return;
        }
        let new: Vec<f32> = text.chars().filter_map(|c| c.to_digit(10)).map(|d| d as f32).collect();
        // Where each place shows now, matched from the right, so 9 -> 10 still rolls.
        let old: Vec<f32> = self.digits.iter().map(|&(a, b, t0)| current(a, b, t0, now)).collect();
        let n = new.len();
        self.digits = new
            .iter()
            .enumerate()
            .map(|(i, &to)| {
                let from_right = n - 1 - i;
                let from = if animate { old.len().checked_sub(from_right + 1).map_or(0.0, |j| old[j]) } else { to };
                (from, to, now + from_right as f64 * RIPPLE_SECS)
            })
            .collect();
        self.text = text.to_string();
    }

    fn moving(&self, now: f64) -> bool {
        self.digits.iter().any(|&(a, b, t0)| a != b && now < t0 + ROLL_SECS)
    }

    /// Draws the number centred on `center`.
    fn paint(&self, painter: &egui::Painter, center: Pos2, size: f32, color: Color32, now: f64) {
        let font = display(size);
        let digit = painter.layout_no_wrap("0".into(), font.clone(), color);
        let (digit_w, line_h) = (digit.size().x, digit.size().y);
        let width: f32 = self.text.chars().map(|c| if c.is_ascii_digit() { digit_w } else { painter.layout_no_wrap(c.to_string(), font.clone(), color).size().x }).sum();
        let top = center.y - line_h / 2.0;
        let mut x = center.x - width / 2.0;
        let mut k = 0;
        for c in self.text.chars() {
            if let Some(&(a, b, t0)) = c.is_ascii_digit().then(|| self.digits.get(k)).flatten() {
                k += 1;
                let v = current(a, b, t0, now);
                let clip = Rect::from_min_size(pos2(x, top), vec2(digit_w, line_h));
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
                x += digit_w;
            } else {
                let r = painter.text(pos2(x, top), Align2::LEFT_TOP, c, font.clone(), color);
                x += r.width();
            }
        }
    }
}

// -------------------------------------------------------- the card's light ---

/// A soft light on the card: centre and radii as fractions of the nominal
/// card, colour and strength.
#[derive(Clone, Copy, PartialEq)]
struct Glow {
    at: (f32, f32),
    color: Color32,
    alpha: f32,
}

/// The card's fill, as a small picture egui stretches with linear filtering:
/// top-to-bottom tone, the two sides' glows, and a darker foot.
fn light(size: [usize; 2], glows: &[Glow]) -> ColorImage {
    let [w, h] = size;
    let mut px = Vec::with_capacity(w * h * 4);
    let mix = |a: [f32; 3], b: Color32, t: f32| [a[0] + (b.r() as f32 - a[0]) * t, a[1] + (b.g() as f32 - a[1]) * t, a[2] + (b.b() as f32 - a[2]) * t];
    for j in 0..h {
        let v = (j as f32 + 0.5) / h as f32;
        for i in 0..w {
            let u = (i as f32 + 0.5) / w as f32;
            let top = theme::CARD_TOP;
            let mut c = mix([top.r() as f32, top.g() as f32, top.b() as f32], theme::CARD_LOW, v);
            for g in glows {
                // An ellipse 320 x 300 on the 388 x 520 card (radial-gradient(..., transparent 70%)).
                let dx = (u - g.at.0) * NOMINAL.x / 320.0;
                let dy = (v - g.at.1) * NOMINAL.y / 300.0;
                let k = (1.0 - (dx * dx + dy * dy).sqrt() / 0.7).clamp(0.0, 1.0);
                c = mix(c, g.color, g.alpha * k * k * (3.0 - 2.0 * k));
            }
            if v > 0.5 {
                c = mix(c, theme::BG_LOW, 0.75 * (v - 0.5) / 0.5);
            }
            px.extend([c[0].round() as u8, c[1].round() as u8, c[2].round() as u8, 255]);
        }
    }
    ColorImage::from_rgba_unmultiplied(size, &px)
}

/// The size the card is laid out at; it scales to fit.
const NOMINAL: Vec2 = Vec2::new(388.0, 520.0);

// ----------------------------------------------------------------- card ---

#[derive(Default)]
pub struct Scoreboard {
    rolls: [Roll; 2],
    painted: bool,
    texture: Option<(Vec<u8>, TextureHandle)>,
}

impl Scoreboard {
    /// Draws `b` filling `rect`.
    pub fn show(&mut self, ui: &mut Ui, rect: Rect, b: &Board) {
        let now = ui.input(|i| i.time);
        let animate = self.painted;
        self.painted = true;
        let s = (rect.width() / NOMINAL.x).min(rect.height() / NOMINAL.y);
        let frame = Rect::from_center_size(rect.center(), NOMINAL * s);
        let at = |x: f32, y: f32| pos2(frame.left() + x * s, frame.top() + y * s);
        let painter = ui.painter_at(rect);

        let hues: [Hue; 2] = if b.kind == Kind::Win { [theme::GOLD, theme::VIOLET] } else { [theme::GREEN, theme::RED] };
        let emblems = if b.kind == Kind::Win { [Emoji::Trophy, Emoji::Skull] } else { [Emoji::Check, Emoji::Cross] };
        let total = b.sides.as_ref().map_or(0, |s| s[0].points + s[1].points);
        let share = |k: usize| b.sides.as_ref().filter(|_| total > 0).map(|s| s[k].points as f32 / total as f32);

        // Which side is lit, how bright its glow is, and whether its number leads.
        let (lit, glow, lead): ([bool; 2], [f32; 2], [bool; 2]) = match b.phase {
            Phase::Idle => ([false; 2], [0.10; 2], [false; 2]),
            Phase::Open { .. } | Phase::Locked | Phase::Checking => {
                let g = |k| 0.15 + 0.7 * share(k).unwrap_or(0.5);
                let dim = if matches!(b.phase, Phase::Open { .. }) { 1.0 } else { 0.4 };
                let leads = |k: usize| share(k).is_some_and(|x| x >= share(1 - k).unwrap_or(0.0));
                ([true; 2], [g(0) * dim, g(1) * dim], [leads(0), leads(1)])
            }
            Phase::Final { first_won } => ([first_won, !first_won], if first_won { [0.85, 0.0] } else { [0.0, 0.8] }, [first_won, !first_won]),
            Phase::Refunded => ([false; 2], [0.0; 2], [false; 2]),
        };

        // The card: its light as a texture, made again only when it changes.
        let q = |a: f32| (a * 20.0).round() / 20.0;
        let glows = [
            Glow { at: (0.24, 0.16), color: hues[0].glow, alpha: q(glow[0]) },
            Glow { at: (0.76, 0.16), color: hues[1].glow, alpha: q(glow[1]) },
        ];
        let key: Vec<u8> = glows.iter().flat_map(|g| [g.color.r(), g.color.g(), g.color.b(), (g.alpha * 20.0) as u8]).collect();
        if self.texture.as_ref().is_none_or(|(k, _)| *k != key) {
            let image = light([97, 130], &glows);
            match &mut self.texture {
                Some((k, t)) => {
                    t.set(image, TextureOptions::LINEAR);
                    *k = key;
                }
                None => self.texture = Some((key, ui.ctx().load_texture("scoreboard", image, TextureOptions::LINEAR))),
            }
        }
        let radius = CornerRadius::same((32.0 * s).min(255.0) as u8);
        if let Some((_, tex)) = &self.texture {
            painter.add(RectShape::filled(rect, radius, Color32::WHITE).with_texture(tex.id(), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0))));
        }
        painter.rect_stroke(rect, radius, egui::Stroke::new(1.0, theme::wash(0.07)), egui::StrokeKind::Inside);

        // The two sides: emblem, then the number.
        let stat_final = b.kind != Kind::Win && matches!(b.phase, Phase::Final { .. });
        for k in 0..2 {
            let x = if k == 0 { 101.0 } else { NOMINAL.x - 101.0 };
            emblems[k].paint_at(ui, at(x, 92.0), 96.0 * s, !lit[k]);
            if b.phase == Phase::Idle || stat_final {
                continue;
            }
            let text = share(k).map_or("–".to_string(), |x| format!("{}", (x * 100.0).round() as u32));
            self.rolls[k].set(&text, now, animate);
            self.rolls[k].paint(&painter, at(x, 222.0), 132.0 * s, if lead[k] { TEXT } else { TRAIL }, now);
        }

        // Kills or deaths: what's counted, between the emblems; at the end, the count.
        if b.kind != Kind::Win {
            let icon = if b.kind == Kind::Kills { Emoji::Swords } else { Emoji::Headstone };
            icon.paint_at(ui, at(NOMINAL.x / 2.0, 74.0), 40.0 * s, false);
            if let (Some(n), false) = (b.n, stat_final) {
                painter.text(at(NOMINAL.x / 2.0, 116.0), Align2::CENTER_CENTER, format!("{n}+"), display(26.0 * s), DIM);
            }
            if let (true, Some([v, n])) = (stat_final, b.stat) {
                let font = display(120.0 * s);
                let a = painter.layout_no_wrap(v.to_string(), font.clone(), TEXT);
                let c = painter.layout_no_wrap(format!("/{n}"), font, TRAIL);
                let w = a.size().x + c.size().x;
                let top = at(0.0, 222.0).y - a.size().y / 2.0;
                let x0 = frame.center().x - w / 2.0;
                let aw = a.size().x;
                painter.galley(pos2(x0, top), a, TEXT);
                painter.galley(pos2(x0 + aw, top), c, TRAIL);
            }
        }

        // The pill in the middle, and the line under it.
        let word = match &b.phase {
            Phase::Idle => b.word.to_uppercase(),
            Phase::Open { secs_left } => format!("{}:{:02} left", secs_left / 60, secs_left % 60),
            Phase::Locked => "LOCKED".into(),
            Phase::Checking => "CHECKING".into(),
            Phase::Final { .. } => "FINAL".into(),
            Phase::Refunded => "REFUNDED".into(),
        };
        let font = display(26.0 * s);
        let g = painter.layout_no_wrap(word.clone(), font, TEXT);
        let pill = Rect::from_center_size(at(NOMINAL.x / 2.0, 318.0), vec2(g.size().x + 44.0 * s, 48.0 * s));
        theme::glass(&painter, pill, 1.4);
        painter.galley(pill.center() - g.size() / 2.0, g, TEXT);

        // Below it: the payout, the points handed back, or a quiet line.
        let mut note = b.note.clone();
        let payout = match (&b.phase, &b.sides) {
            (Phase::Final { first_won }, Some(sd)) => {
                let w = usize::from(!*first_won);
                if sd[w].users == 0 {
                    note = Some(format!("Nobody picked {}", sd[w].label));
                    None
                } else {
                    Some((Emoji::Coin, total, Some(hues[w].glow)))
                }
            }
            (Phase::Refunded, Some(_)) if total > 0 => Some((Emoji::Refund, total, None)),
            _ => None,
        };
        if let Some((icon, n, hue)) = payout {
            let font = display(54.0 * s);
            let g = painter.layout_no_wrap(grouped(n), font, TEXT);
            let w = g.size().x + 46.0 * s + 14.0 * s + 56.0 * s;
            let r = Rect::from_center_size(at(NOMINAL.x / 2.0, 392.0), vec2(w, 76.0 * s));
            let round = CornerRadius::same((r.height() / 2.0) as u8);
            if let Some(c) = hue {
                painter.rect_filled(r, round, c.gamma_multiply(0.22));
            }
            theme::glass(&painter, r, 1.2);
            icon.paint_at(ui, pos2(r.left() + 28.0 * s + 23.0 * s, r.center().y), 46.0 * s, false);
            painter.galley(pos2(r.left() + 28.0 * s + 46.0 * s + 14.0 * s, r.center().y - g.size().y / 2.0), g, TEXT);
        } else if let Some(n) = &note {
            let wrap = painter.layout(n.clone(), theme::body(18.0 * s), DIM, 300.0 * s);
            painter.galley(at(NOMINAL.x / 2.0, 362.0) - vec2(wrap.size().x / 2.0, 0.0), wrap, DIM);
        }
        if payout.is_some()
            && let Some(n) = &note
        {
            let g = painter.layout_no_wrap(n.clone(), theme::body(16.0 * s), FAINT);
            painter.galley(at(NOMINAL.x / 2.0, 440.0) - vec2(g.size().x / 2.0, 0.0), g, FAINT);
        }

        // The viewers on each side, along the foot.
        if let (Some(sd), false) = (&b.sides, b.phase == Phase::Idle) {
            for k in 0..2 {
                let ink = if lit[k] { hues[k].ink } else { FAINT };
                let g = painter.layout_no_wrap(sd[k].users.to_string(), display(30.0 * s), ink);
                let y = NOMINAL.y - 38.0;
                let icon = 30.0 * s;
                let gap = 10.0 * s;
                let (icon_x, text_x) = if k == 0 {
                    let x = frame.left() + 32.0 * s;
                    (x + icon / 2.0, x + icon + gap)
                } else {
                    let x = frame.right() - 32.0 * s;
                    (x - icon / 2.0, x - icon - gap - g.size().x)
                };
                Emoji::Busts.paint_at(ui, pos2(icon_x, at(0.0, y).y), icon, !lit[k]);
                painter.galley(pos2(text_x, at(0.0, y).y - g.size().y / 2.0), g, ink);
            }
        }

        // For screen readers: the card as one sentence.
        let resp = ui.interact(rect, ui.scope_id().with("scoreboard"), Sense::hover());
        let summary = match &b.sides {
            Some(sd) if b.phase != Phase::Idle => {
                let pct = |k: usize| share(k).map_or(0, |x| (x * 100.0).round() as u32);
                format!("{} {}%, {} {}%. {word}", sd[0].label, pct(0), sd[1].label, pct(1))
            }
            _ => word.clone(),
        };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &summary));

        if self.rolls.iter().any(|r| r.moving(now)) {
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_matches_intl() {
        assert_eq!(compact(950), "950");
        assert_eq!(compact(1000), "1K");
        assert_eq!(compact(14_200), "14.2K");
        assert_eq!(compact(999_960), "1M");
        assert_eq!(compact(2_500_000), "2.5M");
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
    fn the_light_is_a_whole_picture() {
        let img = light([8, 10], &[Glow { at: (0.24, 0.16), color: theme::GOLD.glow, alpha: 0.6 }]);
        assert_eq!(img.size, [8, 10]);
        // Brighter where the glow sits than at the far corner.
        let lum = |x: usize, y: usize| img.pixels[y * 8 + x].r() as u32 + img.pixels[y * 8 + x].g() as u32;
        assert!(lum(2, 1) > lum(7, 9));
    }
}
