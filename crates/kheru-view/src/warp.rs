//! Text that is bent: the forty forms of WordArt. Most of them stretch the
//! text between two lines, an upper and a lower one; a few let it run along
//! one. The lines are those of the standard (ECMA-376, the preset text
//! warps), and how text is laid between them was measured in PowerPoint.

use crate::canvas::{Outline, Step};
use crate::text::{Align, Kept, Mark, RowAt};

type Point = (f64, f64);

/// The most points bent text may come to.
const MAX_POINTS: usize = 3_000_000;
/// How many pieces a curve and a line across the whole text become.
const CURVE: usize = 8;
const LINE: f64 = 96.0;

/// A line that text follows.
struct Rail {
    points: Vec<Point>,
    /// How far each point is from the beginning, along the line.
    far: Vec<f64>,
}

impl Rail {
    fn new(points: Vec<Point>) -> Self {
        let mut sum = 0.0;
        let mut far = Vec::with_capacity(points.len());
        for (i, p) in points.iter().enumerate() {
            if i > 0 {
                let q = points[i - 1];
                sum += (p.0 - q.0).hypot(p.1 - q.1);
            }
            far.push(sum);
        }
        Self { points, far }
    }

    fn length(&self) -> f64 {
        self.far.last().copied().unwrap_or(0.0)
    }

    /// The line that runs so far to its right: below one from left to right.
    fn beside(&self, by: f64) -> Self {
        let last = self.points.len().saturating_sub(1);
        let of = |i: usize| {
            let p = self.points[i];
            let (a, b) = (
                self.points[i.saturating_sub(1)],
                self.points[(i + 1).min(last)],
            );
            let long = (b.0 - a.0).hypot(b.1 - a.1).max(1e-9);
            (p.0 - (b.1 - a.1) / long * by, p.1 + (b.0 - a.0) / long * by)
        };
        Self::new((0..=last).map(of).collect())
    }

    /// The point so far along the line, and the direction there. What lies
    /// before or behind it goes on straight.
    fn at(&self, s: f64) -> (Point, Point) {
        let last = self.points.len().saturating_sub(1);
        if last == 0 {
            return (self.points.first().copied().unwrap_or_default(), (1.0, 0.0));
        }
        let i = self.far.partition_point(|f| *f <= s).clamp(1, last);
        let (a, b) = (self.points[i - 1], self.points[i]);
        let long = self.far[i] - self.far[i - 1];
        if long <= 0.0 {
            return (a, (1.0, 0.0));
        }
        let way = ((b.0 - a.0) / long, (b.1 - a.1) / long);
        let on = s - self.far[i - 1];
        ((a.0 + way.0 * on, a.1 + way.1 * on), way)
    }
}

/// The form as it is drawn in a box from 0 to its width and height.
enum Form {
    /// Text between pairs of lines.
    Between(Vec<(Rail, Rail)>),
    /// Text along lines. With each goes which of several rows stands on it.
    Along(Vec<(Rail, Stay)>),
}

/// Which of several rows stands on the line.
#[derive(Clone, Copy)]
enum Stay {
    First,
    Middle,
    Last,
}

fn polyline(points: &[Point]) -> Rail {
    Rail::new(points.to_vec())
}

fn cubic(a: Point, b: Point, c: Point, d: Point) -> Rail {
    let n = 64;
    Rail::new(
        (0..=n)
            .map(|i| {
                let t = f64::from(i) / f64::from(n);
                let u = 1.0 - t;
                let of = |a: f64, b: f64, c: f64, d: f64| {
                    u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
                };
                (of(a.0, b.0, c.0, d.0), of(a.1, b.1, c.1, d.1))
            })
            .collect(),
    )
}

/// A part of an ellipse: from an angle as far as another one goes, both as
/// they are on the circle it was pressed from, in degrees.
fn arc(center: Point, rx: f64, ry: f64, from: f64, sweep: f64) -> Rail {
    let n = 180;
    Rail::new(
        (0..=n)
            .map(|i| {
                let t = (from + sweep * f64::from(i) / f64::from(n)).to_radians();
                (center.0 + rx * t.cos(), center.1 + ry * t.sin())
            })
            .collect(),
    )
}

/// Reads the form of a name. `guides` are the values it is changed by.
#[allow(clippy::too_many_lines)]
fn form(name: &str, guides: &[(String, f64)], w: f64, h: f64) -> Option<Form> {
    let guide = |names: &[&str], usual: f64, low: f64, high: f64| {
        guides
            .iter()
            .find(|(n, _)| names.contains(&n.as_str()))
            .map_or(usual, |g| g.1)
            .clamp(low, high)
    };
    let share =
        |usual: f64, low: f64, high: f64| guide(&["adj", "adj1"], usual, low, high) / 100_000.0;
    let second = |usual: f64, low: f64, high: f64| guide(&["adj2"], usual, low, high) / 100_000.0;
    let angle = |usual: f64| guide(&["adj", "adj1"], usual, 0.0, 21_599_999.0) / 60_000.0;
    let (cx, cy) = (w / 2.0, h / 2.0);
    let line = |points: &[Point]| polyline(points);
    let top = || polyline(&[(0.0, 0.0), (w, 0.0)]);
    let bottom = || polyline(&[(0.0, h), (w, h)]);
    // A curve with both controls on one height.
    let bow = |from: f64, by: f64, to: f64| {
        cubic((0.0, from), (w / 3.0, by), (w * 2.0 / 3.0, by), (w, to))
    };
    // One that starts and ends at a height and reaches another one.
    let reach = |ends: f64, middle: f64| bow(ends, ends + (middle - ends) * 4.0 / 3.0, ends);
    let one = |a: Rail, b: Rail| Some(Form::Between(vec![(a, b)]));
    // Arcs over the box and below it open by the same angle on both sides.
    let over = |a: f64| {
        let s = (180.0 - 2.0 * a).rem_euclid(360.0);
        if s == 0.0 { 360.0 } else { s }
    };
    let round = |a: f64| {
        let s = (360.0 - 2.0 * a).rem_euclid(360.0);
        if s == 0.0 { 360.0 } else { s }
    };
    let ring = |a: f64, sweep: f64, by: f64| arc((cx, cy), cx * by, cy * by, a, sweep);
    let wave = |two: bool, down: bool| {
        let (usual, most) = if two {
            (6250.0, 12_500.0)
        } else {
            (12_500.0, 20_000.0)
        };
        let y1 = h * share(usual, 0.0, most);
        let shift = w * second(0.0, -10_000.0, 10_000.0);
        let swing = y1 * 10.0 / 3.0 * if down { -1.0 } else { 1.0 };
        let (left, right) = ((-2.0 * shift).max(0.0), w - (2.0 * shift).max(0.0));
        let part = |x: f64, y: f64| {
            let wide = right - left;
            let n = if two { 2 } else { 1 };
            let each = wide / f64::from(n);
            let mut points = Vec::new();
            for i in 0..n {
                let x = x + each * f64::from(i);
                let curve = cubic(
                    (x, y),
                    (x + each / 3.0, y - swing),
                    (x + each * 2.0 / 3.0, y + swing),
                    (x + each, y),
                );
                points.extend(curve.points);
            }
            Rail::new(points)
        };
        one(part(left, y1), part((2.0 * shift).max(0.0), h - y1))
    };
    match name.strip_prefix("text")? {
        "Plain" => {
            let at = share(50_000.0, 30_000.0, 70_000.0);
            let wide = 2.0 * at.min(1.0 - at) * w;
            let (left, right) = ([0.0, wide], [w - wide, w]);
            let (up, low) = if at < 0.5 {
                (right, left)
            } else {
                (left, right)
            };
            one(
                line(&[(up[0], 0.0), (up[1], 0.0)]),
                line(&[(low[0], h), (low[1], h)]),
            )
        }
        "Stop" => {
            let y = h * share(25_000.0, 14_286.0, 50_000.0);
            let (a, b) = (w / 3.0, w * 2.0 / 3.0);
            one(
                line(&[(0.0, y), (a, 0.0), (b, 0.0), (w, y)]),
                line(&[(0.0, h - y), (a, h), (b, h), (w, h - y)]),
            )
        }
        "Triangle" => {
            let y = h * share(50_000.0, 0.0, 100_000.0);
            one(line(&[(0.0, y), (cx, 0.0), (w, y)]), bottom())
        }
        "TriangleInverted" => {
            let y = h * share(50_000.0, 0.0, 100_000.0);
            one(top(), line(&[(0.0, y), (cx, h), (w, y)]))
        }
        "Chevron" => {
            let y = h * share(25_000.0, 0.0, 50_000.0);
            one(
                line(&[(0.0, y), (cx, 0.0), (w, y)]),
                line(&[(0.0, h), (cx, h - y), (w, h)]),
            )
        }
        "ChevronInverted" => {
            let y = h * share(75_000.0, 50_000.0, 100_000.0);
            one(
                line(&[(0.0, 0.0), (cx, h - y), (w, 0.0)]),
                line(&[(0.0, y), (cx, h), (w, y)]),
            )
        }
        n @ ("RingInside" | "RingOutside") => {
            let r = h * share(60_000.0, 50_000.0, 99_000.0) / 2.0;
            let sweep = if n == "RingInside" { 360.0 } else { -360.0 };
            one(
                arc((cx, r), cx, r, 180.0, sweep),
                arc((cx, h - r), cx, r, 180.0, sweep),
            )
        }
        "ArchUp" => {
            let a = angle(10_800_000.0);
            Some(Form::Along(vec![(ring(a, over(a), 1.0), Stay::Last)]))
        }
        "ArchDown" => {
            let a = 180.0 - angle(0.0);
            Some(Form::Along(vec![(
                ring(a, -over(180.0 - a + 180.0), 1.0),
                Stay::First,
            )]))
        }
        "Circle" => {
            let a = angle(10_800_000.0);
            Some(Form::Along(vec![(ring(a, round(a), 1.0), Stay::Last)]))
        }
        "Button" => {
            let a = angle(10_800_000.0);
            Some(Form::Along(vec![
                (ring(a, over(a), 1.0), Stay::Last),
                (line(&[(0.0, cy), (w, cy)]), Stay::Middle),
                (ring(360.0 - a, -over(a), 1.0), Stay::First),
            ]))
        }
        "ArchUpPour" => {
            let a = angle(10_800_000.0);
            let by = second(50_000.0, 0.0, 100_000.0);
            one(ring(a, over(a), 1.0), ring(a, over(a), by))
        }
        "ArchDownPour" => {
            let a = angle(0.0);
            let by = second(25_000.0, 0.0, 100_000.0);
            let part = |by| ring(180.0 - a, -over(180.0 + a), by);
            one(part(by), part(1.0))
        }
        "CirclePour" => {
            let a = angle(10_800_000.0);
            let by = second(50_000.0, 0.0, 100_000.0);
            one(ring(a, round(a), 1.0), ring(a, round(a), by))
        }
        "ButtonPour" => {
            let a = angle(10_800_000.0);
            let by = second(50_000.0, 40_000.0, 100_000.0);
            // The line in the middle is as high as the ring is thick, and
            // reaches as far as the hole.
            let half = (1.0 - by) / 2.0;
            let x = cx * (by * by - half * half).max(0.0).sqrt();
            let y = cy * half;
            let across = |y: f64| line(&[(cx - x, y), (cx + x, y)]);
            let low = |by| ring(360.0 - a, -over(a), by);
            Some(Form::Between(vec![
                (ring(a, over(a), 1.0), ring(a, over(a), by)),
                (across(cy - y), across(cy + y)),
                (low(by), low(1.0)),
            ]))
        }
        n @ ("CurveUp" | "CurveDown") => {
            let dy = h * share(45_977.0, 0.0, 56_338.0);
            let (a, b) = ((w / 3.0, w * 2.0 / 3.0), (dy * 0.75, dy * 1.25));
            let upper = if n == "CurveUp" {
                cubic((0.0, dy), (a.0, b.1), (a.1, b.0), (w, 0.0))
            } else {
                cubic((0.0, 0.0), (a.0, b.0), (a.1, b.1), (w, dy))
            };
            let y = h - dy * 3.0 / 8.0;
            one(upper, bow(y, h + dy / 8.0, y))
        }
        n @ ("CanUp" | "CanDown") => {
            let up = n == "CanUp";
            let dy = if up {
                h * (1.0 - share(85_714.0, 66_667.0, 100_000.0))
            } else {
                h * share(14_286.0, 0.0, 33_333.0)
            };
            let (upper, lower, sweep) = if up {
                (dy, h, 180.0)
            } else {
                (0.0, h - dy, -180.0)
            };
            one(
                arc((cx, upper), cx, dy, 180.0, sweep),
                arc((cx, lower), cx, dy, 180.0, sweep),
            )
        }
        "Wave1" => wave(false, false),
        "Wave2" => wave(false, true),
        "DoubleWave1" => wave(true, false),
        "Wave4" => wave(true, true),
        "Inflate" => {
            let y = h * share(18_750.0, 0.0, 20_000.0);
            one(reach(y, 0.0), reach(h - y, h))
        }
        "Deflate" => {
            let y = h * share(18_750.0, 0.0, 37_500.0);
            one(reach(0.0, y), reach(h, h - y))
        }
        "InflateBottom" => {
            let y = h * share(60_000.0, 60_000.0, 100_000.0);
            one(top(), reach(y, f64::midpoint(y, h)))
        }
        "DeflateBottom" => {
            let y = h * share(50_000.0, 6_250.0, 100_000.0);
            one(top(), reach(h, y))
        }
        "InflateTop" => {
            let y = h * share(40_000.0, 0.0, 50_000.0);
            one(reach(y, y / 2.0), bottom())
        }
        "DeflateTop" => {
            let y = h * share(50_000.0, 0.0, 93_750.0);
            one(reach(0.0, y), bottom())
        }
        "DeflateInflate" => {
            let y = share(35_000.0, 5_000.0, 95_000.0);
            Some(Form::Between(vec![
                (top(), reach(h * 0.45, h * (y - 0.05))),
                (reach(h * 0.55, h * (y + 0.05)), bottom()),
            ]))
        }
        "DeflateInflateDeflate" => {
            let y = share(25_000.0, 3_000.0, 47_000.0);
            Some(Form::Between(vec![
                (top(), reach(h * 0.30, h * (y - 0.03))),
                (
                    reach(h * 0.36, h * (y + 0.03)),
                    reach(h * 0.63, h * (0.97 - y)),
                ),
                (reach(h * 0.70, h * (1.03 - y)), bottom()),
            ]))
        }
        n @ ("FadeRight" | "FadeLeft") => {
            let y = h * share(33_333.0, 0.0, 49_999.0);
            let (l, r) = if n == "FadeRight" { (0.0, y) } else { (y, 0.0) };
            one(line(&[(0.0, l), (w, r)]), line(&[(0.0, h - l), (w, h - r)]))
        }
        n @ ("FadeUp" | "FadeDown") => {
            let x = w * share(33_333.0, 0.0, 49_999.0);
            let (u, d) = if n == "FadeUp" { (x, 0.0) } else { (0.0, x) };
            one(line(&[(u, 0.0), (w - u, 0.0)]), line(&[(d, h), (w - d, h)]))
        }
        "SlantUp" => {
            let y = h * share(55_556.0, 0.0, 100_000.0);
            one(line(&[(0.0, y), (w, 0.0)]), line(&[(0.0, h), (w, h - y)]))
        }
        "SlantDown" => {
            let y = h * share(44_444.0, 0.0, 100_000.0);
            one(line(&[(0.0, 0.0), (w, h - y)]), line(&[(0.0, y), (w, h)]))
        }
        "CascadeUp" => {
            let y = h * share(44_444.0, 28_570.0, 100_000.0);
            one(
                line(&[(0.0, (h - y) / 4.0), (w, 0.0)]),
                line(&[(0.0, h), (w, y)]),
            )
        }
        "CascadeDown" => {
            let y = h * share(44_444.0, 28_570.0, 100_000.0);
            one(
                line(&[(0.0, 0.0), (w, (h - y) / 4.0)]),
                line(&[(0.0, y), (w, h)]),
            )
        }
        _ => None,
    }
}

/// Whether text of this form follows a line at its own size, so that its
/// lines end only where they are ended.
pub fn runs_along(name: &str) -> bool {
    matches!(
        name,
        "textArchUp" | "textArchDown" | "textCircle" | "textButton"
    )
}

/// Bends what was kept into a box. Returns whether the form is known; text
/// that is too much to be bent is left out, which `cut` says.
pub fn bend(kept: &mut Kept, name: &str, guides: &[(String, f64)], frame: [f64; 4]) -> bool {
    let [x, y, w, h] = frame;
    if !(w > 0.0 && h > 0.0) {
        return true;
    }
    let Some(form) = form(name, guides, w, h) else {
        return false;
    };
    let count = match &form {
        Form::Between(all) => all.len(),
        Form::Along(all) => all.len(),
    };
    // The lines of the text are dealt out, the first places get more.
    let rows = kept.rows.len();
    let mut part_of = Vec::with_capacity(rows);
    for part in 0..count {
        let many = rows / count + usize::from(part < rows % count);
        part_of.extend(std::iter::repeat_n(part, many));
    }
    let mut left = MAX_POINTS;
    let mut marks = std::mem::take(&mut kept.marks);
    let whole = match form {
        Form::Between(rails) => between(&mut marks, &kept.rows, &part_of, &rails, &mut left),
        Form::Along(rails) => along(&mut marks, &kept.rows, &part_of, &rails, &mut left),
    };
    kept.cut |= !whole;
    let shift = crate::canvas::Matrix::shift(x, y);
    for mark in &mut marks {
        mark.outline = mark.outline.moved(&shift);
    }
    // Fills go over what a line has become.
    let mut bounds: Vec<Option<[f64; 4]>> = vec![None; rows];
    for mark in marks.iter().filter(|m| m.letters) {
        if let (Some(all), Some(own)) = (bounds.get_mut(mark.row), mark.outline.bounds()) {
            *all = Some(all.map_or(own, |a| joined(a, own)));
        }
    }
    for (row, own) in kept.rows.iter_mut().zip(bounds) {
        if let Some([l, t, r, b]) = own {
            row.frame = [l, t, r - l, b - t];
            row.base = b;
        }
    }
    kept.marks = marks;
    true
}

fn joined(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

/// Every point of an outline somewhere else, with enough points between to
/// bend what was straight. `size` is how long the whole text is.
fn mapped(
    o: &Outline,
    size: f64,
    left: &mut usize,
    to: impl Fn(Point) -> Point,
) -> Option<Outline> {
    let mut out = Vec::new();
    let (mut at, mut start) = ((0.0, 0.0), (0.0, 0.0));
    let line = |out: &mut Vec<Step>, a: Point, b: Point| {
        let long = (b.0 - a.0).hypot(b.1 - a.1);
        let n = (long / size * LINE).ceil().clamp(1.0, LINE) as usize;
        for i in 1..=n {
            let t = i as f64 / n as f64;
            let p = to((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
            out.push(Step::Line(p.0, p.1));
        }
    };
    for step in &o.0 {
        let before = out.len();
        match *step {
            Step::Move(x, y) => {
                let p = to((x, y));
                out.push(Step::Move(p.0, p.1));
                (at, start) = ((x, y), (x, y));
            }
            Step::Line(x, y) => {
                line(&mut out, at, (x, y));
                at = (x, y);
            }
            Step::Quad(a, b, x, y) => {
                for i in 1..=CURVE {
                    let t = i as f64 / CURVE as f64;
                    let u = 1.0 - t;
                    let of = |p: f64, q: f64, r: f64| u * u * p + 2.0 * u * t * q + t * t * r;
                    let p = to((of(at.0, a, x), of(at.1, b, y)));
                    out.push(Step::Line(p.0, p.1));
                }
                at = (x, y);
            }
            Step::Cubic(a, b, c, d, x, y) => {
                for i in 1..=CURVE {
                    let t = i as f64 / CURVE as f64;
                    let u = 1.0 - t;
                    let of = |p: f64, q: f64, r: f64, s: f64| {
                        u * u * u * p + 3.0 * u * u * t * q + 3.0 * u * t * t * r + t * t * t * s
                    };
                    let p = to((of(at.0, a, c, x), of(at.1, b, d, y)));
                    out.push(Step::Line(p.0, p.1));
                }
                at = (x, y);
            }
            Step::Close => {
                if at != start {
                    line(&mut out, at, start);
                }
                out.push(Step::Close);
                at = start;
            }
        }
        *left = left.checked_sub(out.len() - before)?;
    }
    Some(Outline(out))
}

fn between(
    marks: &mut [Mark],
    rows: &[RowAt],
    part_of: &[usize],
    rails: &[(Rail, Rail)],
    left: &mut usize,
) -> bool {
    // The ink of each part, not its room, fills the form.
    let mut inks: Vec<Option<[f64; 4]>> = vec![None; rails.len()];
    for mark in marks.iter().filter(|m| m.letters) {
        let (Some(b), Some(part)) = (mark.outline.bounds(), part_of.get(mark.row)) else {
            continue;
        };
        let ink = &mut inks[*part];
        *ink = Some(ink.map_or(b, |i| joined(i, b)));
    }
    // A part with fewer lines than the first one leaves their room free.
    let many = |part: usize| part_of.iter().filter(|p| **p == part).count();
    let pitch = match rows {
        [first, .., last] => (last.base - first.base) / (rows.len() - 1) as f64,
        _ => 0.0,
    };
    for (i, ink) in inks.iter_mut().enumerate() {
        if let Some(ink) = ink {
            ink[3] += (many(0) - many(i)) as f64 * pitch;
        }
    }
    let Some(all) = inks.iter().flatten().copied().reduce(joined) else {
        return true;
    };
    let long = |part: usize| f64::midpoint(rails[part].0.length(), rails[part].1.length());
    // Letters are as wide in all parts, so the tightest one decides.
    let by = inks
        .iter()
        .enumerate()
        .filter_map(|(i, ink)| ink.map(|k| long(i) / (k[2] - k[0]).max(1e-6)))
        .fold(f64::INFINITY, f64::min);
    let size = (all[2] - all[0]).max(1e-6);
    let hold = match rows.first().map(|r| r.align) {
        Some(Align::Center) => 0.5,
        Some(Align::Right) => 1.0,
        _ => 0.0,
    };
    let from = all[0] + size * hold;
    for mark in marks {
        let Some(part) = part_of.get(mark.row).copied() else {
            continue;
        };
        let Some(ink) = inks[part] else { continue };
        let (upper, lower) = &rails[part];
        let (long, high) = (long(part).max(1e-6), (ink[3] - ink[1]).max(1e-6));
        let bent = mapped(&mark.outline, size, left, |(x, y)| {
            let u = hold + (x - from) * by / long;
            let v = (y - ink[1]) / high;
            let a = upper.at(u * upper.length()).0;
            let b = lower.at(u * lower.length()).0;
            (a.0 + (b.0 - a.0) * v, a.1 + (b.1 - a.1) * v)
        });
        let Some(bent) = bent else {
            mark.outline = Outline::default();
            return false;
        };
        mark.outline = bent;
    }
    true
}

/// The line on which letters are as far apart as they are by themselves lies
/// so far above the one they stand on, as a share of how far they reach
/// below it. Measured in PowerPoint.
const SPACED: f64 = 0.32;

/// How far a line of text is from the line it follows.
fn off_of(rows: &[RowAt], part_of: &[usize], i: usize, stay: Stay) -> f64 {
    let part = part_of[i];
    let first = part_of.partition_point(|p| *p < part);
    let last = part_of.partition_point(|p| *p <= part) - 1;
    let stays = match stay {
        Stay::First => rows[first].base,
        Stay::Middle => f64::midpoint(rows[first].base, rows[last].base),
        Stay::Last => rows[last].base,
    };
    rows[i].base - stays + rows[i].drop * SPACED
}

fn along(
    marks: &mut [Mark],
    rows: &[RowAt],
    part_of: &[usize],
    rails: &[(Rail, Stay)],
    left: &mut usize,
) -> bool {
    // Text that is too long becomes smaller.
    let by = (0..rows.len().min(part_of.len()))
        .filter(|i| rows[*i].frame[2] > 0.0)
        .map(|i| {
            let (rail, stay) = &rails[part_of[i]];
            rail.beside(off_of(rows, part_of, i, *stay)).length() / rows[i].frame[2]
        })
        .fold(1.0, f64::min);
    let mut beside: Option<(usize, Rail)> = None;
    for mark in marks {
        let (Some(row), Some(part)) = (rows.get(mark.row), part_of.get(mark.row)) else {
            continue;
        };
        let (rail, stay) = &rails[*part];
        let hold = match row.align {
            Align::Center => 0.5,
            Align::Right => 1.0,
            _ => 0.0,
        };
        let [x, _, w, _] = row.frame;
        // Letters hang below the line as far as the longest of them reach.
        // Each line has one of its own beside it, so that its letters stay
        // as far apart as they are.
        let off = off_of(rows, part_of, mark.row, *stay) * by;
        if beside.as_ref().is_none_or(|(r, _)| *r != mark.row) {
            beside = Some((mark.row, rail.beside(off)));
        }
        let Some((_, rail)) = &beside else { continue };
        let begin = (rail.length() - w * by) * hold;
        let place = |middle: f64| {
            let (p, way) = rail.at(begin + (middle - x) * by);
            move |(x, y): Point| {
                let (on, off) = (
                    (x - middle) * by,
                    (y - row.base + row.drop * (1.0 - SPACED)) * by,
                );
                (
                    p.0 + way.0 * on - way.1 * off,
                    p.1 + way.1 * on + way.0 * off,
                )
            }
        };
        if mark.glyphs.is_empty() {
            // Lines below the text bend with it.
            let bent = mapped(&mark.outline, w.max(1e-6), left, |(x, y)| place(x)((x, y)));
            let Some(bent) = bent else {
                mark.outline = Outline::default();
                return false;
            };
            mark.outline = bent;
            continue;
        }
        let mut out = Vec::with_capacity(mark.outline.0.len());
        for (i, (from, middle)) in mark.glyphs.iter().enumerate() {
            let end = mark.glyphs.get(i + 1).map_or(mark.outline.0.len(), |g| g.0);
            let put = place(*middle);
            for step in &mark.outline.0[(*from).min(end)..end] {
                out.push(match *step {
                    Step::Move(x, y) => {
                        let p = put((x, y));
                        Step::Move(p.0, p.1)
                    }
                    Step::Line(x, y) => {
                        let p = put((x, y));
                        Step::Line(p.0, p.1)
                    }
                    Step::Quad(a, b, x, y) => {
                        let (c, p) = (put((a, b)), put((x, y)));
                        Step::Quad(c.0, c.1, p.0, p.1)
                    }
                    Step::Cubic(a, b, c, d, x, y) => {
                        let (q, r, p) = (put((a, b)), put((c, d)), put((x, y)));
                        Step::Cubic(q.0, q.1, r.0, r.1, p.0, p.1)
                    }
                    Step::Close => Step::Close,
                });
            }
        }
        mark.outline = Outline(out);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_form_stays_in_its_box() {
        for name in [
            "Plain",
            "Stop",
            "Triangle",
            "TriangleInverted",
            "Chevron",
            "ChevronInverted",
            "RingInside",
            "RingOutside",
            "ArchUp",
            "ArchDown",
            "Circle",
            "Button",
            "ArchUpPour",
            "ArchDownPour",
            "CirclePour",
            "ButtonPour",
            "CurveUp",
            "CurveDown",
            "CanUp",
            "CanDown",
            "Wave1",
            "Wave2",
            "DoubleWave1",
            "Wave4",
            "Inflate",
            "Deflate",
            "InflateBottom",
            "DeflateBottom",
            "InflateTop",
            "DeflateTop",
            "DeflateInflate",
            "DeflateInflateDeflate",
            "FadeRight",
            "FadeLeft",
            "FadeUp",
            "FadeDown",
            "SlantUp",
            "SlantDown",
            "CascadeUp",
            "CascadeDown",
        ] {
            let rails: Vec<Rail> = match form(&format!("text{name}"), &[], 200.0, 100.0).unwrap() {
                Form::Between(all) => all.into_iter().flat_map(|(a, b)| [a, b]).collect(),
                Form::Along(all) => all.into_iter().map(|(a, _)| a).collect(),
            };
            for rail in rails {
                assert!(rail.length() > 50.0, "{name}");
                for (x, y) in rail.points {
                    assert!((-0.5..=200.5).contains(&x), "{name} {x}");
                    assert!((-0.5..=100.5).contains(&y), "{name} {y}");
                }
            }
        }
        assert!(form("textOdd", &[], 1.0, 1.0).is_none());
    }

    #[test]
    fn rails_go_on_straight() {
        let rail = polyline(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)]);
        assert_eq!(rail.at(5.0).0, (5.0, 0.0));
        assert_eq!(rail.at(15.0).0, (10.0, 5.0));
        assert_eq!(rail.at(-2.0).0, (-2.0, 0.0));
        assert_eq!(rail.at(25.0).0, (10.0, 15.0));
    }
}
