//! Outlines and matrices as SVG writes them.

use crate::canvas::{Matrix, Outline, Step};

/// The most steps of one outline that are read.
const MAX_STEPS: usize = 500_000;
/// Numbers beyond this are no places.
const MAX_NUMBER: f64 = 1.0e9;

/// A corner of an outline, where a marker can stand, and the directions the
/// line comes from and goes to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Corner {
    pub at: (f64, f64),
    pub before: Option<(f64, f64)>,
    pub after: Option<(f64, f64)>,
}

impl Corner {
    /// The angle a marker is turned by, in degrees clockwise.
    pub fn angle(&self) -> f64 {
        let unit = |d: Option<(f64, f64)>| {
            let (x, y) = d?;
            let l = x.hypot(y);
            (l > 0.0).then(|| (x / l, y / l))
        };
        let (x, y) = match (unit(self.before), unit(self.after)) {
            (Some(a), Some(b)) => {
                let sum = (a.0 + b.0, a.1 + b.1);
                // Straight back: the middle is at a right angle.
                if sum.0.hypot(sum.1) < 1.0e-9 {
                    (-a.1, a.0)
                } else {
                    sum
                }
            }
            (Some(a), None) | (None, Some(a)) => a,
            (None, None) => (1.0, 0.0),
        };
        y.atan2(x).to_degrees()
    }
}

/// An outline with its corners.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shape {
    pub outline: Outline,
    pub corners: Vec<Corner>,
    begin: (f64, f64),
    at: (f64, f64),
    /// The direction the figure sets out in.
    first: Option<(f64, f64)>,
    closed: bool,
    /// Which of the corners the figure began at.
    origin: usize,
}

impl From<Outline> for Shape {
    /// A shape that carries no markers.
    fn from(outline: Outline) -> Self {
        Self {
            outline,
            ..Self::default()
        }
    }
}

impl Shape {
    pub fn move_to(&mut self, p: (f64, f64)) {
        self.outline.0.push(Step::Move(p.0, p.1));
        self.origin = self.corners.len();
        self.corners.push(Corner {
            at: p,
            before: None,
            after: None,
        });
        (self.begin, self.at, self.first, self.closed) = (p, p, None, false);
    }

    fn piece(&mut self, step: Step, to: (f64, f64), out: (f64, f64), into: (f64, f64)) {
        if self.closed || self.outline.0.is_empty() {
            // After a figure was closed the next starts where it did.
            let p = self.at;
            self.move_to(p);
        }
        self.outline.0.push(step);
        self.corner(to, out, into);
    }

    fn corner(&mut self, to: (f64, f64), out: (f64, f64), into: (f64, f64)) {
        if let Some(last) = self.corners.last_mut() {
            last.after = Some(out);
        }
        self.first = self.first.or(Some(out));
        self.corners.push(Corner {
            at: to,
            before: Some(into),
            after: None,
        });
        self.at = to;
    }

    pub fn line_to(&mut self, p: (f64, f64)) {
        let d = (p.0 - self.at.0, p.1 - self.at.1);
        self.piece(Step::Line(p.0, p.1), p, d, d);
    }

    pub fn cubic_to(&mut self, a: (f64, f64), b: (f64, f64), p: (f64, f64)) {
        let from = self.at;
        let way = |points: [(f64, f64); 3], from: (f64, f64)| {
            let ds = points.map(|q| (q.0 - from.0, q.1 - from.1));
            ds.into_iter()
                .find(|d| d.0.hypot(d.1) > 1.0e-9)
                .unwrap_or((0.0, 0.0))
        };
        let out = way([a, b, p], from);
        let back = way([b, a, from], p);
        self.piece(
            Step::Cubic(a.0, a.1, b.0, b.1, p.0, p.1),
            p,
            out,
            (-back.0, -back.1),
        );
    }

    fn quad_to(&mut self, c: (f64, f64), p: (f64, f64)) {
        let from = self.at;
        let near = |q: (f64, f64)| (q.0 + (c.0 - q.0) / 1.5, q.1 + (c.1 - q.1) / 1.5);
        self.cubic_to(near(from), near(p), p);
    }

    pub fn close(&mut self) {
        if self.closed || self.outline.0.is_empty() {
            return;
        }
        let (from, to) = (self.at, self.begin);
        let d = (to.0 - from.0, to.1 - from.1);
        let first = self.first;
        self.outline.0.push(Step::Close);
        if d.0.hypot(d.1) > 1.0e-9 {
            self.corner(to, d, d);
        }
        if let Some(last) = self.corners.last_mut() {
            last.after = first;
        }
        let into = self.corners.last().and_then(|c| c.before);
        if let Some(start) = self.corners.get_mut(self.origin) {
            start.before = into;
        }
        self.at = to;
        self.closed = true;
    }

    /// An arc by the rules of SVG: the radii, the turn of the ellipse, which
    /// of the four arcs, and the end.
    pub fn arc_to(&mut self, r: (f64, f64), turn: f64, large: bool, sweep: bool, p: (f64, f64)) {
        let from = self.at;
        let (mut rx, mut ry) = (r.0.abs(), r.1.abs());
        if from == p {
            return;
        }
        if rx < 1.0e-12 || ry < 1.0e-12 {
            self.line_to(p);
            return;
        }
        let (sin, cos) = turn.to_radians().sin_cos();
        let (dx, dy) = ((from.0 - p.0) / 2.0, (from.1 - p.1) / 2.0);
        let (x1, y1) = (cos * dx + sin * dy, -sin * dx + cos * dy);
        let over = (x1 / rx).powi(2) + (y1 / ry).powi(2);
        if over > 1.0 {
            rx *= over.sqrt();
            ry *= over.sqrt();
        }
        let (a, b) = ((rx * y1).powi(2), (ry * x1).powi(2));
        let mut k = (((rx * ry).powi(2) - a - b) / (a + b)).max(0.0).sqrt();
        if large == sweep {
            k = -k;
        }
        let (cx, cy) = (k * rx * y1 / ry, -k * ry * x1 / rx);
        let start = ((y1 - cy) / ry).atan2((x1 - cx) / rx);
        let end = ((-y1 - cy) / ry).atan2((-x1 - cx) / rx);
        let mut swing = end - start;
        if sweep && swing < 0.0 {
            swing += std::f64::consts::TAU;
        } else if !sweep && swing > 0.0 {
            swing -= std::f64::consts::TAU;
        }
        if !(swing.is_finite() && cx.is_finite() && cy.is_finite()) {
            self.line_to(p);
            return;
        }
        let m = Matrix([
            cos,
            sin,
            -sin,
            cos,
            (from.0 + p.0) / 2.0,
            (from.1 + p.1) / 2.0,
        ]);
        let mut o = Outline::default();
        // The corners of SVG lie at the ends only, not within the arc.
        let parts = (swing.abs() / std::f64::consts::FRAC_PI_2).ceil().max(1.0);
        let step = swing / parts;
        let h = 4.0 / 3.0 * (step / 4.0).tan();
        for i in 0..parts as usize {
            let (s0, c0) = (start + step * i as f64).sin_cos();
            let (s1, c1) = (start + step * (i + 1) as f64).sin_cos();
            let at = |x: f64, y: f64| m.apply(cx + rx * x, cy + ry * y);
            let (a, b) = (at(c0 - h * s0, s0 + h * c0), at(c1 + h * s1, s1 - h * c1));
            let e = if i + 1 == parts as usize {
                p
            } else {
                at(c1, s1)
            };
            o.0.push(Step::Cubic(a.0, a.1, b.0, b.1, e.0, e.1));
        }
        let way = |t: f64| {
            let (s, c) = t.sin_cos();
            let sign = swing.signum();
            let (x, y) = (-rx * s * sign, ry * c * sign);
            (cos * x - sin * y, sin * x + cos * y)
        };
        if self.closed || self.outline.0.is_empty() {
            self.move_to(from);
        }
        self.outline.0.extend(o.0);
        self.corner(p, way(start), way(start + swing));
    }
}

/// Reads numbers one after the other, with the liberties SVG allows.
pub struct Numbers<'a>(&'a [u8]);

impl<'a> Numbers<'a> {
    pub fn new(text: &'a str) -> Self {
        Self(text.as_bytes())
    }

    /// What was not read yet.
    pub fn rest(&self) -> &'a str {
        std::str::from_utf8(self.0).unwrap_or_default()
    }

    fn space(&mut self) {
        let n = self
            .0
            .iter()
            .take_while(|c| c.is_ascii_whitespace() || **c == b',')
            .count();
        self.0 = &self.0[n..];
    }

    pub fn number(&mut self) -> Option<f64> {
        self.space();
        let b = self.0;
        let digits = |mut i: usize| {
            while b.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
            i
        };
        let from = usize::from(matches!(b.first(), Some(b'+' | b'-')));
        let mut end = digits(from);
        let mut some = end > from;
        if b.get(end) == Some(&b'.') {
            let after = digits(end + 1);
            some |= after > end + 1;
            end = after;
        }
        if !some {
            return None;
        }
        if matches!(b.get(end), Some(b'e' | b'E')) {
            let at = end + 1 + usize::from(matches!(b.get(end + 1), Some(b'+' | b'-')));
            let after = digits(at);
            if after > at {
                end = after;
            }
        }
        let v: f64 = std::str::from_utf8(&b[..end]).ok()?.parse().ok()?;
        self.0 = &b[end..];
        (v.abs() <= MAX_NUMBER).then_some(v)
    }

    fn flag(&mut self) -> Option<bool> {
        self.space();
        let (first, rest) = self.0.split_first()?;
        self.0 = rest;
        match first {
            b'0' => Some(false),
            b'1' => Some(true),
            _ => None,
        }
    }

    fn pair(&mut self) -> Option<(f64, f64)> {
        Some((self.number()?, self.number()?))
    }
}

/// All numbers of a list, up to the first thing that is none.
pub fn numbers(text: &str) -> Vec<f64> {
    let mut n = Numbers::new(text);
    std::iter::from_fn(|| n.number())
        .take(2 * MAX_STEPS)
        .collect()
}

/// Reads the `d` of a path. What follows a mistake is left out, as the rules
/// of SVG have it.
pub fn path(d: &str) -> Shape {
    let mut out = Shape::default();
    let mut n = Numbers::new(d);
    let mut kind = 0u8;
    // The control point of the last curve, to be mirrored: of a cubic or
    // of a quadratic one.
    let mut cubic: Option<(f64, f64)> = None;
    let mut quad: Option<(f64, f64)> = None;
    while out.outline.0.len() < MAX_STEPS {
        n.space();
        let Some(c) = n.0.first().copied() else { break };
        let again = !c.is_ascii_alphabetic();
        if again {
            kind = match kind {
                b'M' => b'L',
                b'm' => b'l',
                0 | b'Z' | b'z' => break,
                k => k,
            };
        } else {
            kind = c;
            n.0 = &n.0[1..];
        }
        if out.outline.0.is_empty() && !matches!(kind, b'M' | b'm') {
            break;
        }
        let at = out.at;
        let base = if kind.is_ascii_lowercase() {
            at
        } else {
            (0.0, 0.0)
        };
        let to = |p: (f64, f64)| (base.0 + p.0, base.1 + p.1);
        let mirrored =
            |c: Option<(f64, f64)>| c.map_or(at, |c| (2.0 * at.0 - c.0, 2.0 * at.1 - c.1));
        let (mut next_cubic, mut next_quad) = (None, None);
        let done = (|| {
            match kind.to_ascii_uppercase() {
                b'M' => out.move_to(to(n.pair()?)),
                b'L' => out.line_to(to(n.pair()?)),
                b'H' => {
                    let x = n.number()? + base.0;
                    out.line_to((x, at.1));
                }
                b'V' => {
                    let y = n.number()? + base.1;
                    out.line_to((at.0, y));
                }
                b'C' => {
                    let (a, b, p) = (to(n.pair()?), to(n.pair()?), to(n.pair()?));
                    out.cubic_to(a, b, p);
                    next_cubic = Some(b);
                }
                b'S' => {
                    let (b, p) = (to(n.pair()?), to(n.pair()?));
                    out.cubic_to(mirrored(cubic), b, p);
                    next_cubic = Some(b);
                }
                b'Q' => {
                    let (c, p) = (to(n.pair()?), to(n.pair()?));
                    out.quad_to(c, p);
                    next_quad = Some(c);
                }
                b'T' => {
                    let p = to(n.pair()?);
                    let c = mirrored(quad);
                    out.quad_to(c, p);
                    next_quad = Some(c);
                }
                b'A' => {
                    let r = n.pair()?;
                    let turn = n.number()?;
                    let (large, sweep) = (n.flag()?, n.flag()?);
                    out.arc_to(r, turn, large, sweep, to(n.pair()?));
                }
                b'Z' => out.close(),
                _ => return None,
            }
            Some(())
        })();
        if done.is_none() {
            break;
        }
        (cubic, quad) = (next_cubic, next_quad);
    }
    out
}

/// Reads a list of transformations.
pub fn matrix(text: &str) -> Option<Matrix> {
    let mut m = Matrix::ONE;
    let mut rest = text.trim();
    if rest == "none" {
        return Some(m);
    }
    while !rest.is_empty() {
        let open = rest.find('(')?;
        let close = rest.find(')')?;
        let name = rest[..open].trim().trim_start_matches(',').trim_start();
        let inner = rest.get(open + 1..close)?;
        rest = rest[close + 1..].trim_start_matches(|c: char| c == ',' || c.is_whitespace());
        // Style sheets write units where attributes have none.
        let n: Vec<f64> = inner
            .replace("deg", " ")
            .replace("px", " ")
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|s| !s.is_empty())
            .flat_map(numbers)
            .collect();
        let one = match (name, &n[..]) {
            ("matrix", &[a, b, c, d, e, f]) => Matrix([a, b, c, d, e, f]),
            ("translate", &[x]) | ("translateX", &[x]) => Matrix::shift(x, 0.0),
            ("translate", &[x, y]) => Matrix::shift(x, y),
            ("translateY", &[y]) => Matrix::shift(0.0, y),
            ("scale", &[s]) => Matrix::scale(s, s),
            ("scale", &[x, y]) => Matrix::scale(x, y),
            ("scaleX", &[x]) => Matrix::scale(x, 1.0),
            ("scaleY", &[y]) => Matrix::scale(1.0, y),
            ("rotate", &[a]) => Matrix::turn(a, 0.0, 0.0),
            ("rotate", &[a, x, y]) => Matrix::turn(a, x, y),
            ("skewX", &[a]) => Matrix([1.0, 0.0, a.to_radians().tan(), 1.0, 0.0, 0.0]),
            ("skewY", &[a]) => Matrix([1.0, a.to_radians().tan(), 0.0, 1.0, 0.0, 0.0]),
            _ => return None,
        };
        m = m.then_inner(one);
    }
    m.0.iter().all(|v| v.is_finite()).then_some(m)
}

/// How a box of its own measures is laid into a frame: `preserveAspectRatio`.
/// Returns the matrix, and whether something may stick out.
pub fn fit(view: [f64; 4], frame: [f64; 4], how: Option<&str>) -> (Matrix, bool) {
    let [vx, vy, vw, vh] = view;
    let [x, y, w, h] = frame;
    let (sx, sy) = (w / vw, h / vh);
    let mut words = how
        .unwrap_or_default()
        .split_ascii_whitespace()
        .filter(|w| *w != "defer");
    let align = words.next().unwrap_or("xMidYMid");
    let slice = words.next() == Some("slice");
    if align == "none" {
        let m = Matrix::shift(x, y)
            .then_inner(Matrix::scale(sx, sy))
            .then_inner(Matrix::shift(-vx, -vy));
        return (m, false);
    }
    let s = if slice { sx.max(sy) } else { sx.min(sy) };
    let part = |min: &str, max: &str| {
        if align.contains(min) {
            0.0
        } else if align.contains(max) {
            1.0
        } else {
            0.5
        }
    };
    let (ax, ay) = (part("xMin", "xMax"), part("YMin", "YMax"));
    let m = Matrix::shift(x + (w - vw * s) * ax, y + (h - vh * s) * ay)
        .then_inner(Matrix::scale(s, s))
        .then_inner(Matrix::shift(-vx, -vy));
    (m, slice)
}

/// The box around what an outline covers.
pub fn bounds(outline: &Outline) -> Option<[f64; 4]> {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let mut see = |x: f64, y: f64| {
        b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    };
    let mut at = (0.0, 0.0);
    for s in &outline.0 {
        match *s {
            Step::Move(x, y) | Step::Line(x, y) => {
                see(x, y);
                at = (x, y);
            }
            Step::Quad(a, c, x, y) => {
                see(a, c);
                see(x, y);
                at = (x, y);
            }
            Step::Cubic(a, b, c, d, x, y) => {
                see(x, y);
                // Where the curve turns round, across and down.
                let turns = |p: [f64; 4]| {
                    let (u, v, w) = (
                        p[3] - 3.0 * p[2] + 3.0 * p[1] - p[0],
                        2.0 * (p[2] - 2.0 * p[1] + p[0]),
                        p[1] - p[0],
                    );
                    if u.abs() < 1.0e-12 {
                        return [-w / v, f64::NAN];
                    }
                    let root = (v * v - 4.0 * u * w).sqrt();
                    [(-v + root) / (2.0 * u), (-v - root) / (2.0 * u)]
                };
                let (xs, ys) = ([at.0, a, c, x], [at.1, b, d, y]);
                for t in turns(xs).into_iter().chain(turns(ys)) {
                    if t > 0.0 && t < 1.0 {
                        let r = 1.0 - t;
                        let on = |p: [f64; 4]| {
                            r * r * r * p[0]
                                + 3.0 * r * r * t * p[1]
                                + 3.0 * r * t * t * p[2]
                                + t * t * t * p[3]
                        };
                        see(on(xs), on(ys));
                    }
                }
                at = (x, y);
            }
            Step::Close => {}
        }
    }
    (b[0] <= b[2] && b.iter().all(|v| v.is_finite())).then_some(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn around(d: &str) -> [f64; 4] {
        bounds(&path(d).outline)
            .unwrap()
            .map(|v| (v * 1000.0).round() / 1000.0)
    }

    #[test]
    fn paths_are_read_as_svg_has_them() {
        assert_eq!(around("M1 2h3v4z"), [1.0, 2.0, 4.0, 6.0]);
        assert_eq!(around("m1,2 3,0 0,4z m10 10 l1 1"), [1.0, 2.0, 12.0, 13.0]);
        // A circle of two arcs, the flags not set apart.
        assert_eq!(
            around("M0 5a5 5 0 1110 0 5 5 0 11-10 0z"),
            [0.0, 0.0, 10.0, 10.0]
        );
        // Numbers that follow each other without space.
        assert_eq!(around("M.5.5-1-1L1e1 0"), [-1.0, -1.0, 10.0, 0.5]);
        // Up to the mistake.
        assert_eq!(around("M0 0L5 5L7 x9 9"), [0.0, 0.0, 5.0, 5.0]);
        assert_eq!(path("L5 5"), Shape::default());
        assert_eq!(around("M0 0Q5 10 10 0T20 0"), [0.0, -5.0, 20.0, 5.0]);
    }

    #[test]
    fn corners_know_their_directions() {
        let angles =
            |d: &str| -> Vec<f64> { path(d).corners.iter().map(|c| c.angle().round()).collect() };
        assert_eq!(angles("M0 0H10V10"), [0.0, 45.0, 90.0]);
        assert_eq!(angles("M0 0H10V10H0Z"), [-45.0, 45.0, 135.0, -135.0, -45.0]);
        // An arc has no corners within.
        assert_eq!(angles("M0 0A5 5 0 0 1 10 0"), [-90.0, 90.0]);
    }

    #[test]
    fn matrices_are_read() {
        let at = |t: &str| {
            let p = matrix(t).unwrap().apply(1.0, 0.0);
            (p.0.round(), p.1.round())
        };
        assert_eq!(at("translate(3,4) scale(2)"), (5.0, 4.0));
        assert_eq!(at("rotate(90)translate(2)"), (0.0, 3.0));
        assert_eq!(at("translate(3px, 4px) rotate(90deg)"), (3.0, 5.0));
        assert_eq!(matrix("turn(3)"), None);
        assert_eq!(matrix("scale(2"), None);
    }
}
