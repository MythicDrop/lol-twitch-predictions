//! The live bet, drawn like a stock ticker; shared by the main window and the
//! stream overlay. Ported from the Tauri app's ticker:
//! - the first choice's share and the points bet as display numbers whose
//!   digits roll (600 ms easeOutQuint, rippling right to left 40 ms apart);
//! - a line that scrolls one step left per new value while its head traces
//!   the change (Bostock, "Path Transitions"; 700 ms easeInOutCubic), with a
//!   vertical scale that holds while the values fit;
//! - hover the chart to read earlier values;
//! - one row per choice.
//!
//! Motion only runs while data changes; otherwise nothing is redrawn.

use crate::theme::{self, bold, body, CHART_LOSE, CHART_WIN, DIM, FAINT, TEXT};
use core_bot::bot::PredictionView;
use egui::{Align2, Color32, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};

#[derive(Debug, Clone, PartialEq)]
pub struct Side {
    pub label: String,
    pub users: u64,
    pub points: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub open: bool,
    /// "win" (first choice paid), "lose" or "refund" once it ended.
    pub result: Option<&'static str>,
    pub first: Side,
    pub second: Side,
    pub series: Vec<f32>,
}

/// Win/Lose, or Yes/No for a kills or deaths bet.
pub fn is_stat(title: Option<&str>) -> bool {
    title.is_some_and(|t| {
        let t = t.trim_start();
        (t.starts_with("Will I get ") || t.starts_with("Will I die ")) && t.contains("+")
    })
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

pub fn model(p: &PredictionView) -> Option<Model> {
    if !["open", "locked", "awaiting", "won", "lost", "refunded"].contains(&p.state) {
        return None;
    }
    if p.state != "open" && p.outcomes.is_none() {
        return None;
    }
    let [a, b] = labels(p);
    let find = |t: String| {
        let o = p.outcomes.as_ref().and_then(|o| o.iter().find(|o| o.title.eq_ignore_ascii_case(&t)));
        Side { users: o.map_or(0, |o| o.users), points: o.map_or(0, |o| o.points), label: t }
    };
    Some(Model {
        open: p.state == "open",
        result: match p.state {
            "won" => Some("win"),
            "lost" => Some("lose"),
            "refunded" => Some("refund"),
            _ => None,
        },
        first: find(a),
        second: find(b),
        series: p.series.clone().unwrap_or_default(),
    })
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

// --------------------------------------------------------------- easing ---

fn ease_in_out_cubic(t: f32) -> f32 {
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}
/// easeOutQuint, the CSS `--ease-glide` (cubic-bezier(0.22, 1, 0.36, 1)).
fn ease_out_quint(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(5)
}

// ---------------------------------------------------------- rolling digits ---

const ROLL_SECS: f64 = 0.6;
const RIPPLE_SECS: f64 = 0.04;

/// One display number whose digits roll to their new values.
#[derive(Default)]
pub struct Roll {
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
        // Where each place shows now, matched from the right, so 9% -> 10% still rolls.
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

    /// Draws the number with its top-left at `at`. Units (%, K, M, B) are 0.6x
    /// the digits' size and sit on their baseline. Returns the size drawn.
    fn paint(&self, painter: &egui::Painter, at: Pos2, size: f32, color: Color32, now: f64, align_right: bool) -> Vec2 {
        let font = bold(size);
        let unit = bold(size * 0.6);
        let line_h = size * 52.0 / 48.0;
        let digit_w = painter.layout_no_wrap("0".into(), font.clone(), color).size().x;
        let width: f32 = self
            .text
            .chars()
            .map(|c| if c.is_ascii_digit() { digit_w } else { painter.layout_no_wrap(c.to_string(), if is_unit(c) { unit.clone() } else { font.clone() }, color).size().x + if is_unit(c) { size * 0.04 } else { 0.0 } })
            .sum();
        let mut x = if align_right { at.x - width } else { at.x };
        let mut k = 0;
        for c in self.text.chars() {
            if let Some(&(a, b, t0)) = c.is_ascii_digit().then(|| self.digits.get(k)).flatten() {
                k += 1;
                let v = current(a, b, t0, now);
                let clip = Rect::from_min_size(Pos2::new(x, at.y), Vec2::new(digit_w, line_h));
                let p = painter.with_clip_rect(clip.intersect(painter.clip_rect()));
                let lo = v.floor();
                for d in [lo, lo + 1.0] {
                    if !(0.0..=9.0).contains(&d) {
                        continue;
                    }
                    let y = at.y + (d - v) * line_h;
                    if (y - at.y).abs() >= line_h {
                        continue;
                    }
                    let g = p.layout_no_wrap(format!("{}", d as u8), font.clone(), color);
                    p.galley(Pos2::new(x, y + (line_h - g.size().y) / 2.0), g, color);
                }
                x += digit_w;
            } else {
                let u = is_unit(c);
                if u {
                    x += size * 0.04;
                }
                let g = painter.layout_no_wrap(c.to_string(), if u { unit.clone() } else { font.clone() }, color);
                // Digits sit centred in the line; their baseline is ascent (0.98em,
                // measured for this font) below the galley top. Units share it.
                let digit_h = painter.layout_no_wrap("0".into(), font.clone(), color).size().y;
                let digit_top = at.y + (line_h - digit_h) / 2.0;
                let y = if u { digit_top + 0.98 * size * (1.0 - 0.6) } else { at.y + (line_h - g.size().y) / 2.0 };
                let w = g.size().x;
                painter.galley(Pos2::new(x, y), g, color);
                x += w;
            }
        }
        Vec2::new(width, line_h)
    }
}

fn is_unit(c: char) -> bool {
    matches!(c, '%' | 'K' | 'M' | 'B')
}

fn current(from: f32, to: f32, t0: f64, now: f64) -> f32 {
    let t = ((now - t0) / ROLL_SECS).clamp(0.0, 1.0) as f32;
    from + (to - from) * ease_out_quint(t)
}

// ----------------------------------------------------------------- chart ---

const VIS: usize = 24;
const DUR: f64 = 0.7;
const W: f32 = 300.0;
const H: f32 = 120.0;
const XMAX: f32 = W - 14.0;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Scale {
    top: f32,
    span: f32,
    step: f32,
}

fn step_for(m: usize) -> f32 {
    XMAX / (m.clamp(2, VIS) as f32 - 1.0)
}

/// Fit the range the line covers (like a stock ticker); hold the current
/// scale while the values still fit comfortably, so updates don't re-shape it.
fn scale_for(vals: &[f32], cur: Option<Scale>) -> (f32, f32) {
    let lo0 = vals.iter().copied().fold(f32::INFINITY, f32::min);
    let hi0 = vals.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    if let Some(c) = cur {
        let edge = c.span * 0.04;
        let lo = c.top - c.span;
        let fits = lo0 >= lo + edge && hi0 <= c.top - edge;
        if fits && (hi0 - lo0).max(6.0) * 1.2 >= c.span * 0.5 {
            return (c.top, c.span);
        }
    }
    let range = (hi0 - lo0).max(6.0);
    let pad = range * 0.1;
    ((hi0 + lo0) / 2.0 + range / 2.0 + pad, range + 2.0 * pad)
}

#[derive(Default)]
struct Chart {
    pts: Vec<f32>,
    view: Option<Scale>,
    shown: Option<Scale>,
    from: Option<Scale>,
    vals: Vec<f32>,
    shift: f32,
    head_from: f32,
    t0: f64,
    animating: bool,
    /// What is on screen: points in chart units and their values (for the scrub).
    coords: Vec<(f32, f32)>,
    shown_vals: Vec<f32>,
}

impl Chart {
    fn set(&mut self, series: &[f32], now: f64, animate: bool) {
        let next: Vec<f32> = if series.len() == 1 { vec![series[0], series[0]] } else { series.to_vec() };
        if next.is_empty() {
            *self = Chart::default();
            return;
        }
        let prev = std::mem::take(&mut self.pts);
        if next == prev && self.view.is_some() {
            self.pts = prev;
            return; // nothing new: leave a running scroll alone
        }
        let m = next.len();
        let mut shift = 0.0;
        let mut head_from = next[m - 1];
        let mut animate = animate && prev.len() >= 2;
        if animate {
            let k = prev.len().min(m - 1).min(VIS + 2);
            if k >= 1 && next[m - 1 - k..m - 1] == prev[prev.len() - k..] {
                shift = 1.0;
                head_from = prev[prev.len() - 1];
            } else if m == prev.len() && next[..m - 1] == prev[..m - 1] {
                head_from = prev[prev.len() - 1];
            } else {
                animate = false;
            }
        }
        // At the cap the oldest value was dropped: keep it until it scrolls off.
        self.vals = if shift > 0.0 && m == prev.len() { std::iter::once(prev[0]).chain(next.iter().copied()).collect() } else { next.clone() };
        let (top, span) = scale_for(&next[m.saturating_sub(VIS)..], self.view);
        let to = Scale { top, span, step: step_for(m) };
        self.from = if animate { self.shown.or(Some(to)) } else { Some(to) };
        self.view = Some(to);
        self.shift = shift;
        self.head_from = head_from;
        self.t0 = now;
        self.animating = animate;
        self.pts = next;
    }

    /// Progress of the running scroll, eased, and the scale on screen.
    fn frame(&mut self, now: f64) -> Option<(f32, Scale)> {
        let to = self.view?;
        let from = self.from.unwrap_or(to);
        let t = if self.animating { ((now - self.t0) / DUR).clamp(0.0, 1.0) as f32 } else { 1.0 };
        if t >= 1.0 {
            self.animating = false;
        }
        let e = ease_in_out_cubic(t);
        let l = |a: f32, b: f32| a + (b - a) * e;
        let s = Scale { top: l(from.top, to.top), span: l(from.span, to.span), step: l(from.step, to.step) };
        self.shown = Some(s);
        Some((e, s))
    }

    fn paint(&mut self, painter: &egui::Painter, rect: Rect, now: f64) {
        let Some((t, sc)) = self.frame(now) else { return };
        let vals = &self.vals;
        let m = vals.len();
        if m < 2 {
            return;
        }
        let sx = rect.width() / W;
        let sy = rect.height() / H;
        let y = |v: f32| 8.0 + ((sc.top - v) / sc.span) * (H - 16.0);
        let off = (1.0 - t) * self.shift * sc.step;
        let first = m.saturating_sub(3 + (XMAX / sc.step).ceil() as usize);
        let mut cs: Vec<(f32, f32)> = (first..m - 1).map(|i| (XMAX - (m - 1 - i) as f32 * sc.step + off, y(vals[i]))).collect();
        cs.push((XMAX, y(self.head_from + (vals[m - 1] - self.head_from) * t)));
        self.coords = cs.clone();
        self.shown_vals = vals[first..].to_vec();

        let to_screen = |(x, yy): (f32, f32)| Pos2::new(rect.left() + x * sx, rect.top() + yy * sy);
        let y50 = rect.top() + y(50.0) * sy;
        let bottom = rect.bottom();

        // The curve: Catmull-Rom through the points, sampled as a polyline.
        let mut curve = Vec::with_capacity(cs.len() * 12);
        for i in 0..cs.len() - 1 {
            let p0 = if i == 0 { cs[i] } else { cs[i - 1] };
            let (p1, p2) = (cs[i], cs[i + 1]);
            let p3 = *cs.get(i + 2).unwrap_or(&p2);
            let c1 = (p1.0 + (p2.0 - p0.0) / 6.0, p1.1 + (p2.1 - p0.1) / 6.0);
            let c2 = (p2.0 - (p3.0 - p1.0) / 6.0, p2.1 - (p3.1 - p1.1) / 6.0);
            for s in 0..12 {
                let u = s as f32 / 12.0;
                let v = 1.0 - u;
                let bx = v * v * v * p1.0 + 3.0 * v * v * u * c1.0 + 3.0 * v * u * u * c2.0 + u * u * u * p2.0;
                let by = v * v * v * p1.1 + 3.0 * v * v * u * c1.1 + 3.0 * v * u * u * c2.1 + u * u * u * p2.1;
                curve.push(to_screen((bx, by)));
            }
        }
        curve.push(to_screen(*cs.last().expect("two points or more")));

        let clip = Rect::from_min_max(Pos2::new(rect.left(), rect.top() - 48.0), Pos2::new(rect.right() + 48.0, rect.bottom() + 48.0));
        let p = painter.with_clip_rect(clip.intersect(painter.clip_rect()));

        // Even money: a faint dashed line, when it's in view.
        if y50 > rect.top() && y50 < rect.bottom() {
            p.extend(Shape::dashed_line(&[Pos2::new(rect.left(), y50), Pos2::new(rect.right(), y50)], Stroke::new(2.0, theme::wash(0.14)), 12.0, 10.0));
        }

        // Area under the line: blue above even money, red below, strongest at the edges.
        let fill = move |yy: f32| -> Color32 {
            let (c, a) = if yy <= y50 {
                let f = ((yy - rect.top()) / (y50 - rect.top()).max(1.0)).clamp(0.0, 1.0);
                (CHART_WIN, 0.5 + (0.06 - 0.5) * f)
            } else {
                let f = ((yy - y50) / (rect.bottom() - y50).max(1.0)).clamp(0.0, 1.0);
                (CHART_LOSE, 0.06 + (0.5 - 0.06) * f)
            };
            Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0) as u8)
        };
        let mut mesh = egui::Mesh::default();
        let col = |mesh: &mut egui::Mesh, x: f32, top: f32| -> Vec<u32> {
            let mut ys = vec![top];
            if y50 > top && y50 < bottom {
                ys.push(y50);
            }
            ys.push(bottom);
            ys.iter()
                .map(|&yy| {
                    let i = mesh.vertices.len() as u32;
                    mesh.colored_vertex(Pos2::new(x, yy), fill(yy));
                    i
                })
                .collect()
        };
        for w in curve.windows(2) {
            let a = col(&mut mesh, w[0].x, w[0].y);
            let b = col(&mut mesh, w[1].x, w[1].y);
            // Join the two columns band by band (they may differ in band count).
            let n = a.len().max(b.len());
            for k in 0..n - 1 {
                let (a0, a1) = (a[k.min(a.len() - 1)], a[(k + 1).min(a.len() - 1)]);
                let (b0, b1) = (b[k.min(b.len() - 1)], b[(k + 1).min(b.len() - 1)]);
                mesh.add_triangle(a0, b0, b1);
                mesh.add_triangle(a0, b1, a1);
            }
        }
        p.add(Shape::mesh(mesh));

        let line_color = move |_: Rect, at: Pos2| if at.y <= y50 { CHART_WIN } else { CHART_LOSE };
        p.add(Shape::line(curve, egui::epaint::PathStroke::new_uv(2.5, line_color)));
        // One dot per recorded update, then the live head.
        if cs.len() <= VIS + 2 {
            for &c in &cs[..cs.len() - 1] {
                let at = to_screen(c);
                let base = if at.y <= y50 { CHART_WIN } else { CHART_LOSE };
                p.circle_filled(at, 2.5, base.gamma_multiply(0.7));
            }
        }
        let head = to_screen(*cs.last().expect("a head"));
        p.circle_filled(head, 9.0, theme::wash(0.12));
        p.circle_filled(head, 5.5, TEXT);
    }

    fn animating(&self) -> bool {
        self.animating
    }
}

// ---------------------------------------------------------------- ticker ---

#[derive(Default)]
pub struct Ticker {
    hero: Roll,
    total: Roll,
    chart: Chart,
    painted: bool,
    last: Option<Model>,
}

impl Ticker {
    /// Draws the whole ticker at the available width. `chart_h` is the
    /// chart's height; `bleed` lets the chart run past the sides (edge to edge).
    pub fn show(&mut self, ui: &mut Ui, m: &Model, chart_h: f32, bleed: f32, compact_rows: bool) {
        let now = ui.input(|i| i.time);
        let animate = self.painted;
        let total = m.first.points + m.second.points;
        let share = (total > 0).then(|| m.first.points as f32 / total as f32 * 100.0);
        let pct = |o: &Side| if total > 0 { (o.points as f32 / total as f32 * 100.0).round() as u32 } else { 0 };
        let series: Vec<f32> = if !m.series.is_empty() {
            m.series.clone()
        } else {
            share.map(|s| vec![(s * 10.0).round() / 10.0]).unwrap_or_default()
        };
        if m.open {
            self.chart.set(&series, now, animate);
        }
        self.last = Some(m.clone());

        let width = ui.available_width();

        // Head: share on the left, points bet on the right.
        let head_h = 52.0 + 24.0;
        let (head_rect, _) = ui.allocate_exact_size(Vec2::new(width, head_h), Sense::hover());
        let painter = ui.painter().clone();

        // The chart's scrub replaces the share while hovering.
        let mut scrub: Option<(f32, usize)> = None;

        let first_value = series.first().copied();
        let change = match (share, first_value) {
            (Some(s), Some(f)) => (s - f).round() as i32,
            _ => 0,
        };

        // Delta pill / note under the share.
        let delta_text = if total == 0 {
            if m.open { "No bets yet".to_string() } else { "Nobody bet".to_string() }
        } else if m.open {
            format!("{}%", change.abs())
        } else {
            String::new()
        };
        let pill = delta_text.ends_with('%');
        let delta_h = if delta_text.is_empty() { 0.0 } else { 12.0 + 28.0 };
        let (delta_rect, delta_resp) = ui.allocate_exact_size(Vec2::new(width, delta_h), Sense::hover());

        // Chart (only while betting is open).
        let mut chart_resp = None;
        if m.open {
            ui.add_space(24.0);
            let (r, resp) = ui.allocate_exact_size(Vec2::new(width, chart_h), Sense::hover());
            let r = Rect::from_min_max(Pos2::new(r.left() - bleed, r.top()), Pos2::new(r.right() + bleed, r.bottom()));
            if let Some(hp) = resp.hover_pos().filter(|_| self.chart.coords.len() >= 2) {
                let xu = (hp.x - r.left()) / r.width() * W;
                let mut i = self.chart.coords.len() - 1;
                for (j, &(cx, _)) in self.chart.coords.iter().enumerate() {
                    if cx >= 0.0 && (cx - xu).abs() < (self.chart.coords[i].0 - xu).abs() {
                        i = j;
                    }
                }
                scrub = Some((r.left() + self.chart.coords[i].0 / W * r.width(), i));
            }
            chart_resp = Some((r, resp));
        }

        // Paint head numbers.
        let (hero_text, delta_shown) = match scrub {
            Some((_, i)) => {
                let v = self.chart.shown_vals.get(i).copied().unwrap_or(0.0).round() as i32;
                let now_v = series.last().copied().unwrap_or(0.0).round() as i32;
                let back = self.chart.shown_vals.len().saturating_sub(1 + i);
                let note = if back > 0 { format!("{back} {} ago · now {now_v}%", if back == 1 { "update" } else { "updates" }) } else { "Now".into() };
                (format!("{v}%"), note)
            }
            None => (share.map_or("—".to_string(), |s| format!("{}%", s.round() as i32)), delta_text.clone()),
        };
        self.hero.set(&hero_text, now, animate && scrub.is_none());
        self.total.set(&compact(total), now, animate);
        self.hero.paint(&painter, head_rect.left_top(), theme::XL, TEXT, now, false);
        self.total.paint(&painter, head_rect.right_top(), theme::XL, TEXT, now, true);
        painter.text(Pos2::new(head_rect.left(), head_rect.top() + 52.0 + 4.0), Align2::LEFT_TOP, format!("on {}", m.first.label), body(theme::M), DIM);
        let users = m.first.users + m.second.users;
        painter.text(
            Pos2::new(head_rect.right(), head_rect.top() + 52.0 + 4.0),
            Align2::RIGHT_TOP,
            format!("points bet · {users} {}", if users == 1 { "viewer" } else { "viewers" }),
            body(theme::M),
            DIM,
        );

        if !delta_shown.is_empty() {
            let g = painter.layout_no_wrap(delta_shown.clone(), body(theme::M), if pill || scrub.is_some() { TEXT } else { DIM });
            let at = Pos2::new(delta_rect.left(), delta_rect.top() + 12.0);
            if pill && scrub.is_none() {
                // A bare chevron (Lucide chevron-right, turned) before the change.
                let icon_w = if change != 0 { 20.0 } else { 0.0 };
                let r = Rect::from_min_size(at, Vec2::new(g.size().x + 24.0 + icon_w, 28.0));
                painter.rect_filled(r, 14, theme::wash(0.04));
                painter.rect_stroke(r, 14, theme::hairline(), egui::StrokeKind::Inside);
                if change != 0 {
                    let turn = if change > 0 { -std::f32::consts::FRAC_PI_2 } else { std::f32::consts::FRAC_PI_2 };
                    let c = Rect::from_center_size(Pos2::new(r.left() + 20.0, r.center().y), Vec2::splat(16.0));
                    crate::Icon::ChevronRight.image(TEXT, 16.0).rotate(turn, Vec2::splat(0.5)).paint_at(ui, c);
                }
                painter.galley(Pos2::new(r.left() + 12.0 + icon_w, r.center().y - g.size().y / 2.0), g, TEXT);
            } else {
                painter.galley(Pos2::new(at.x, at.y + 14.0 - g.size().y / 2.0), g, DIM);
            }
        }
        if total > 0 && m.open && scrub.is_none() {
            delta_resp.on_hover_text(format!(
                "{} {}% since betting opened",
                if change > 0 { "Up" } else if change < 0 { "Down" } else { "No change," },
                change.abs()
            ));
        }

        if let Some((r, _)) = chart_resp {
            if series.is_empty() {
                // Nothing to draw until the first bet.
            } else {
                self.chart.paint(&painter, r, now);
            }
            if let Some((x, _)) = scrub {
                painter.vline(x, r.top()..=r.bottom(), Stroke::new(1.0, theme::wash(0.32)));
            }
        }

        // Rows: one per choice.
        ui.add_space(if m.open { 24.0 } else { 16.0 });
        for (k, o) in [&m.first, &m.second].into_iter().enumerate() {
            let row_h = if compact_rows { 56.0 } else { 64.0 };
            let (r, _) = ui.allocate_exact_size(Vec2::new(width, row_h), Sense::hover());
            if k > 0 {
                theme::rule(&painter, r.top(), r.left(), r.right());
            }
            let key = if k == 0 { TEXT } else { FAINT };
            painter.rect_filled(Rect::from_center_size(Pos2::new(r.left() + 1.5, r.center().y), Vec2::new(3.0, 28.0)), 2, key);
            let lx = r.left() + 19.0;
            painter.text(Pos2::new(lx, r.center().y - 1.0), Align2::LEFT_BOTTOM, &o.label, bold(theme::M), TEXT);
            painter.text(Pos2::new(lx, r.center().y + 1.0), Align2::LEFT_TOP, format!("{} viewers", o.users), body(theme::M), DIM);
            painter.text(Pos2::new(r.right(), r.center().y - 1.0), Align2::RIGHT_BOTTOM, compact(o.points), bold(theme::M), TEXT);
            painter.text(Pos2::new(r.right(), r.center().y + 1.0), Align2::RIGHT_TOP, format!("{}% of points", pct(o)), body(theme::M), DIM);
        }

        self.painted = true;
        if self.hero.moving(now) || self.total.moving(now) || self.chart.animating() {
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
    fn stat_titles_are_recognized() {
        assert!(is_stat(Some("Will I get 10+ kills?")));
        assert!(is_stat(Some("Will I die 5+ times?")));
        assert!(!is_stat(Some("Will I win this game?")));
    }

    #[test]
    fn scale_holds_while_values_fit() {
        let (top, span) = scale_for(&[50.0, 60.0], None);
        let held = scale_for(&[52.0, 58.0], Some(Scale { top, span, step: 1.0 }));
        assert_eq!(held, (top, span));
    }
}
