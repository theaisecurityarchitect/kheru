//! The picture being drawn: outlines, what they are painted with, and soft
//! shadows. Lengths are points of the slide, turned into pixels by a matrix.

use std::cell::Cell;
use std::time::Instant;

use zeno::{Cap, Command, Fill as Rule, Join, Stroke, Style, Vector};

use crate::pixels::Pixels;
use crate::raster;

/// What reaches further out than this, in pixels, is cut off there, where
/// nothing of it can be seen.
const OUTSIDE: f64 = 600.0;
/// The widest pen in pixels.
const MAX_PEN: f32 = 1500.0;
/// The most steps of one outline.
const MAX_STEPS: usize = 1_000_000;
/// The most straight pieces curves are made of where they are cut off.
const MAX_PIECES: usize = 1_000_000;
/// Outlines of more steps are drawn as they are.
const MAX_GENTLE: usize = 100_000;
/// The most dashes of one line.
const MAX_DASHES: usize = 200_000;
/// Up to how many points a line may have to be put together of pieces.
const MAX_TIGHT: usize = 20_000;
/// The shortest dash with ends of its own, in pixels.
const DOT: f64 = 0.05;
/// Text is drawn in portions of so many steps.
const PORTION: usize = 50_000;
/// The softest shadow in pixels.
const MAX_BLUR: usize = 300;

/// A matrix that moves, turns and scales.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix(pub [f64; 6]);

impl Matrix {
    pub const ONE: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    pub fn scale(x: f64, y: f64) -> Self {
        Self([x, 0.0, 0.0, y, 0.0, 0.0])
    }

    pub fn shift(x: f64, y: f64) -> Self {
        Self([1.0, 0.0, 0.0, 1.0, x, y])
    }

    /// Turns clockwise about a point.
    pub fn turn(degrees: f64, x: f64, y: f64) -> Self {
        let (s, c) = degrees.to_radians().sin_cos();
        Self::shift(x, y)
            .then_inner(Self([c, s, -s, c, 0.0, 0.0]))
            .then_inner(Self::shift(-x, -y))
    }

    /// This matrix after `inner`: `inner` is applied first.
    pub fn then_inner(self, inner: Self) -> Self {
        let ([a, b, c, d, e, f], [g, h, i, j, k, l]) = (self.0, inner.0);
        Self([
            a * g + c * h,
            b * g + d * h,
            a * i + c * j,
            b * i + d * j,
            a * k + c * l + e,
            b * k + d * l + f,
        ])
    }

    pub fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }

    pub fn inverse(&self) -> Option<Self> {
        let [a, b, c, d, e, f] = self.0;
        let det = a * d - b * c;
        if !det.is_finite() || det.abs() < 1.0e-12 {
            return None;
        }
        Some(Self([
            d / det,
            -b / det,
            -c / det,
            a / det,
            (c * f - d * e) / det,
            (b * e - a * f) / det,
        ]))
    }

    /// How much longer lengths become on average.
    pub fn size(&self) -> f64 {
        let [a, b, c, d, ..] = self.0;
        (a * d - b * c).abs().sqrt()
    }
}

/// A step of an outline, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    Move(f64, f64),
    Line(f64, f64),
    Quad(f64, f64, f64, f64),
    Cubic(f64, f64, f64, f64, f64, f64),
    Close,
}

/// An outline.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outline(pub Vec<Step>);

impl Outline {
    pub fn rect(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self::polygon(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)])
    }

    pub fn polygon(points: &[(f64, f64)]) -> Self {
        let mut out = Self::default();
        out.figure(points);
        out
    }

    /// Adds a closed figure with straight sides.
    pub fn figure(&mut self, points: &[(f64, f64)]) {
        for (i, (x, y)) in points.iter().enumerate() {
            self.0.push(if i == 0 {
                Step::Move(*x, *y)
            } else {
                Step::Line(*x, *y)
            });
        }
        self.0.push(Step::Close);
    }

    pub fn ellipse(x: f64, y: f64, w: f64, h: f64) -> Self {
        let mut out = Self::default();
        out.add_ellipse(x, y, w, h);
        out
    }

    pub fn add_ellipse(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.0.push(Step::Move(x, y + h / 2.0));
        self.arc(w / 2.0, h / 2.0, 180.0, 360.0);
        self.0.push(Step::Close);
    }

    /// The point the last step ends at.
    pub fn at(&self) -> (f64, f64) {
        let mut begin = (0.0, 0.0);
        let mut at = (0.0, 0.0);
        for s in &self.0 {
            match *s {
                Step::Move(x, y) => {
                    begin = (x, y);
                    at = begin;
                }
                Step::Line(x, y) | Step::Quad(.., x, y) | Step::Cubic(.., x, y) => at = (x, y),
                Step::Close => at = begin,
            }
        }
        at
    }

    /// An arc from where the outline is, as DrawingML has it: the radii, the
    /// angle it starts at and how far it goes, clockwise in degrees. The
    /// angles are those one sees, not those of the circle the ellipse was.
    pub fn arc(&mut self, rx: f64, ry: f64, start: f64, swing: f64) {
        let from = self.at();
        self.arc_from(from, rx, ry, start, swing);
    }

    /// The same, where the caller knows the point.
    pub fn arc_from(
        &mut self,
        from: (f64, f64),
        rx: f64,
        ry: f64,
        start: f64,
        swing: f64,
    ) -> (f64, f64) {
        let swing = swing.clamp(-360.0, 360.0);
        let inner = |deg: f64| {
            let r = deg.to_radians();
            // Never more than a quarter turn away from the angle itself.
            let t = (rx * r.sin()).atan2(ry * r.cos()) - r;
            r + t - (t / std::f64::consts::TAU).round() * std::f64::consts::TAU
        };
        let (a, b) = if rx <= 0.0 || ry <= 0.0 {
            (start.to_radians(), (start + swing).to_radians())
        } else {
            (inner(start), inner(start + swing))
        };
        let (cx, cy) = (from.0 - rx * a.cos(), from.1 - ry * a.sin());
        let parts = ((b - a).abs() / std::f64::consts::FRAC_PI_2)
            .ceil()
            .max(1.0);
        let step = (b - a) / parts;
        let k = 4.0 / 3.0 * (step / 4.0).tan();
        let mut t = a;
        let mut end = from;
        for _ in 0..parts as usize {
            let u = t + step;
            let (s0, c0) = t.sin_cos();
            let (s1, c1) = u.sin_cos();
            end = (cx + rx * c1, cy + ry * s1);
            self.0.push(Step::Cubic(
                cx + rx * (c0 - k * s0),
                cy + ry * (s0 + k * c0),
                cx + rx * (c1 + k * s1),
                cy + ry * (s1 - k * c1),
                end.0,
                end.1,
            ));
            t = u;
        }
        end
    }

    /// The outline of the line a pen draws along this one, dashes left out,
    /// all in measures `by` times as large. It covers what it goes round,
    /// however often.
    pub fn line_of(&self, pen: &Pen, by: f64) -> Option<Self> {
        if self.0.len() > MAX_STEPS {
            return None;
        }
        let seen = self.with_dots(pen.cap != Cap::Butt);
        if let Some(line) = seen.tight_line(pen, by) {
            return Some(line);
        }
        let width = (pen.width * by) as f32;
        if !width.is_finite() {
            return None;
        }
        // A hairline is still seen.
        let mut s = Stroke::new(width.clamp(0.6, MAX_PEN));
        s.cap(pen.cap).join(pen.join).miter_limit(pen.miter as f32);
        let mut out: Vec<Command> = Vec::new();
        zeno::apply(&seen.gentle().commands(), Style::Stroke(s), None, &mut out);
        let at = |v: Vector| (f64::from(v.x), f64::from(v.y));
        Some(Self(
            out.into_iter()
                .map(|c| match c {
                    Command::MoveTo(p) => Step::Move(at(p).0, at(p).1),
                    Command::LineTo(p) => Step::Line(at(p).0, at(p).1),
                    Command::QuadTo(a, p) => Step::Quad(at(a).0, at(a).1, at(p).0, at(p).1),
                    Command::CurveTo(a, b, p) => {
                        Step::Cubic(at(a).0, at(a).1, at(b).0, at(b).1, at(p).0, at(p).1)
                    }
                    Command::Close => Step::Close,
                })
                .collect(),
        ))
    }

    /// The dashes of a pen along this outline, all in measures `by` times as
    /// large. Nothing, if the line is whole: without dashes, or where they
    /// are too fine to be told apart.
    pub fn dashes(&self, pen: &Pen, by: f64, area: &[f64; 4]) -> Option<Self> {
        let mut dash: Vec<f64> = pen.dash.iter().map(|d| (d * by).max(0.0)).collect();
        if !dash.len().is_multiple_of(2) {
            dash.extend_from_within(..);
        }
        // A dash of no length is still a dot, if its ends are more than cut.
        if pen.cap != Cap::Butt {
            for pair in dash.as_chunks_mut::<2>().0 {
                let more = (DOT - pair[0]).clamp(0.0, pair[1]);
                *pair = [pair[0] + more, pair[1] - more];
            }
        }
        // Where each dash and each gap ends.
        let mut ends = Vec::with_capacity(dash.len());
        let mut round = 0.0;
        for d in &dash {
            round += d;
            ends.push(round);
        }
        // Not a number is not larger either.
        if !(round >= 1.0 && round.is_finite()) {
            return None;
        }
        // Which dash or gap comes after some way, and how much of it is left.
        let after = |far: f64| {
            let far = far.rem_euclid(round);
            let which = ends.partition_point(|e| *e <= far).min(ends.len() - 1);
            (which, (ends[which] - far).max(0.0))
        };
        let start = pen.start * by;
        if !start.is_finite() {
            return None;
        }
        let mut out = Self::default();
        for (mut points, closed) in self.flattened(area) {
            if closed && let Some(first) = points.first().copied() {
                points.push(first);
            }
            let (mut which, mut left) = after(start);
            let Some(first) = points.first().copied() else {
                continue;
            };
            if points.len() > 1 && points.iter().all(|p| *p == first) {
                // A line without length is a dot, if it begins with a dash.
                if which % 2 == 0 {
                    out.0
                        .extend([Step::Move(first.0, first.1), Step::Line(first.0, first.1)]);
                }
                continue;
            }
            // Where the last dash that is drawn ended, if the next piece may
            // go on there.
            let mut pen_at = None;
            for pair in points.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let far = |p: Point, q: Point| (q.0 - p.0).hypot(q.1 - p.1);
                // What lies outside is only passed, however long it is.
                let pass = |which: usize, left: f64, way: f64| {
                    if way < left {
                        (which, left - way)
                    } else {
                        after(ends[which] - left + way)
                    }
                };
                let Some((p, q)) = within(a, b, area) else {
                    (which, left) = pass(which, left, far(a, b));
                    pen_at = None;
                    continue;
                };
                if p != a {
                    (which, left) = pass(which, left, far(a, p));
                    pen_at = None;
                }
                let long = far(p, q);
                if long > 0.0 {
                    if which % 2 == 0 && pen_at != Some(p) {
                        out.0.push(Step::Move(p.0, p.1));
                    }
                    let mut done = 0.0;
                    while long - done > left {
                        done += left;
                        let t = done / long;
                        let (x, y) = (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t);
                        out.0.push(if which % 2 == 0 {
                            Step::Line(x, y)
                        } else {
                            Step::Move(x, y)
                        });
                        which = (which + 1) % dash.len();
                        left = dash[which];
                    }
                    left -= long - done;
                    if which % 2 == 0 {
                        out.0.push(Step::Line(q.0, q.1));
                    }
                    if out.0.len() > MAX_DASHES {
                        return None;
                    }
                }
                pen_at = Some(q);
                if q != b {
                    (which, left) = pass(which, left, far(q, b));
                    pen_at = None;
                }
            }
        }
        Some(out)
    }

    /// The same with figures of no length as very short lines, if they are
    /// `seen` as dots, and without them if not.
    fn with_dots(&self, seen: bool) -> std::borrow::Cow<'_, Self> {
        // Where the figure began, where it begins in the list, and whether
        // it has gone anywhere.
        let mut dots: Vec<(usize, usize, Point)> = Vec::new();
        let mut begin: Option<(usize, Point)> = None;
        let mut still = true;
        let mut end = |begin: Option<(usize, Point)>, still: bool, to: usize| {
            if let Some((from, p)) = begin
                && still
                && to > from + 1
            {
                dots.push((from, to, p));
            }
        };
        for (i, s) in self.0.iter().enumerate() {
            let stays = |x: f64, y: f64| begin.is_some_and(|b| b.1 == (x, y));
            match *s {
                Step::Move(x, y) => {
                    end(begin, still, i);
                    begin = Some((i, (x, y)));
                    still = true;
                }
                Step::Line(x, y) => still &= stays(x, y),
                Step::Quad(a, b, x, y) => still &= stays(a, b) && stays(x, y),
                Step::Cubic(a, b, c, d, x, y) => {
                    still &= stays(a, b) && stays(c, d) && stays(x, y);
                }
                Step::Close => {}
            }
        }
        end(begin, still, self.0.len());
        if dots.is_empty() {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut out = Vec::with_capacity(self.0.len());
        let mut at = 0;
        for (from, to, p) in dots {
            out.extend_from_slice(&self.0[at..from]);
            if seen {
                out.extend([Step::Move(p.0, p.1), Step::Line(p.0 + DOT, p.1)]);
            }
            at = to;
        }
        out.extend_from_slice(&self.0[at..]);
        std::borrow::Cow::Owned(Self(out))
    }

    /// The line of a pen that is wider than the bends it follows. Its inner
    /// edge would turn over there, so it is put together of one piece for
    /// each straight part and one for each corner. Nothing, if no bend is
    /// that tight.
    fn tight_line(&self, pen: &Pen, by: f64) -> Option<Self> {
        const ALL: [f64; 4] = [f64::MIN, f64::MIN, f64::MAX, f64::MAX];
        let half = (pen.width * by).clamp(0.6, f64::from(MAX_PEN)) / 2.0;
        if self.0.len() > MAX_TIGHT {
            return None;
        }
        // Each straight part: where it begins, its direction and its length.
        type Part = (Point, Point, f64);
        let straight = |fine: f64| -> Option<Vec<(Vec<Part>, bool)>> {
            let large = self.moved(&Matrix::scale(fine, fine));
            let figures = large.flattened(&ALL);
            if figures.iter().map(|f| f.0.len()).sum::<usize>() > MAX_TIGHT {
                return None;
            }
            let parts = figures.into_iter().map(|(mut points, closed)| {
                if closed && let Some(first) = points.first().copied() {
                    points.push(first);
                }
                let list = points.windows(2).filter_map(|p| {
                    let (x, y) = ((p[1].0 - p[0].0) / fine, (p[1].1 - p[0].1) / fine);
                    let long = x.hypot(y);
                    let from = (p[0].0 / fine, p[0].1 / fine);
                    (long > 1.0e-6 && long.is_finite()).then(|| (from, (x / long, y / long), long))
                });
                (list.collect(), closed)
            });
            Some(parts.collect())
        };
        let parts = straight(1.0)?;
        // How far a corner takes away from the parts beside it on its inner
        // side, less than zero for one side.
        let turn = |u: Point, v: Point| {
            let (cross, dot) = (u.0 * v.1 - u.1 * v.0, u.0 * v.0 + u.1 * v.1);
            cross / (1.0 + dot).max(1.0e-3)
        };
        let tight = parts.iter().any(|(list, closed)| {
            let n = list.len();
            (0..n).any(|i| {
                if !closed && (i == 0 || i + 1 == n) || n < 3 {
                    return false;
                }
                let (before, this, next) = (list[(i + n - 1) % n], list[i], list[(i + 1) % n]);
                let (a, b) = (turn(before.1, this.1), turn(this.1, next.1));
                a * b > 0.0 && (a + b).abs() * half > this.2
            })
        });
        if !tight {
            return None;
        }
        // The outer edge shows every corner of the bend larger than it is.
        let parts = straight(8.0).unwrap_or(parts);
        let mut out = Self::default();
        // All go round the same way, so that what they share is not lost.
        let mut add = |mut points: Vec<Point>| {
            let area: f64 = (0..points.len())
                .map(|i| {
                    let (a, b) = (points[i], points[(i + 1) % points.len()]);
                    (a.0 - points[0].0) * (b.1 - points[0].1)
                        - (b.0 - points[0].0) * (a.1 - points[0].1)
                })
                .sum();
            if area < 0.0 {
                points.reverse();
            }
            out.figure(&points);
        };
        let disc = |p: Point| -> Vec<Point> {
            let n = (half.sqrt() * 6.0).ceil().clamp(12.0, 240.0);
            let at = |i: f64| (i / n * std::f64::consts::TAU).sin_cos();
            (0..n as usize)
                .map(|i| at(i as f64))
                .map(|(s, c)| (p.0 + c * half, p.1 + s * half))
                .collect()
        };
        for (list, closed) in &parts {
            let n = list.len();
            for (i, (a, u, long)) in list.iter().enumerate() {
                let side = (u.1 * half, -u.0 * half);
                // Square ends go on by half the width.
                let more = |open: bool| {
                    let ends = open && !closed && pen.cap == Cap::Square;
                    if ends { half } else { 0.0 }
                };
                let (from, to) = (-more(i == 0), long + more(i + 1 == n));
                let a0 = (a.0 + u.0 * from, a.1 + u.1 * from);
                let b = (a.0 + u.0 * to, a.1 + u.1 * to);
                add(vec![
                    (a0.0 + side.0, a0.1 + side.1),
                    (b.0 + side.0, b.1 + side.1),
                    (b.0 - side.0, b.1 - side.1),
                    (a0.0 - side.0, a0.1 - side.1),
                ]);
                let end = (a.0 + u.0 * long, a.1 + u.1 * long);
                if !closed && pen.cap == Cap::Round {
                    if i == 0 {
                        add(disc(*a));
                    }
                    if i + 1 == n {
                        add(disc(end));
                    }
                }
                if i + 1 == n && !closed {
                    continue;
                }
                // The corner to the next part, on its outer side.
                let v = list[(i + 1) % n].1;
                let dot = u.0 * v.0 + u.1 * v.1;
                let cross = u.0 * v.1 - u.1 * v.0;
                let r = if cross > 0.0 { half } else { -half };
                let (p, q) = ((u.1 * r, -u.0 * r), (v.1 * r, -v.0 * r));
                let cos = ((1.0 + dot) / 2.0).max(0.0).sqrt();
                let smooth = dot > 0.9;
                if pen.join == Join::Round && !smooth {
                    add(disc(end));
                } else if smooth || pen.join == Join::Miter && cos * pen.miter >= 1.0 {
                    let by = 1.0 / (2.0 * cos * cos).max(1.0e-6);
                    add(vec![
                        end,
                        (end.0 + p.0, end.1 + p.1),
                        (end.0 + (p.0 + q.0) * by, end.1 + (p.1 + q.1) * by),
                        (end.0 + q.0, end.1 + q.1),
                    ]);
                } else {
                    add(vec![
                        end,
                        (end.0 + p.0, end.1 + p.1),
                        (end.0 + q.0, end.1 + q.1),
                    ]);
                }
            }
        }
        Some(out)
    }

    /// How long all its figures are together, measured as if it were `by`
    /// times as large.
    pub fn length(&self, by: f64) -> f64 {
        const ALL: [f64; 4] = [f64::MIN, f64::MIN, f64::MAX, f64::MAX];
        let large = self.moved(&Matrix::scale(by, by));
        let mut sum = 0.0;
        for (points, closed) in large.flattened(&ALL) {
            let pairs = points.windows(2);
            sum += pairs
                .map(|p| (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1))
                .sum::<f64>();
            if closed && let [first, .., last] = points.as_slice() {
                sum += (last.0 - first.0).hypot(last.1 - first.1);
            }
        }
        sum / by
    }

    /// The same with its curves in shorter pieces. Zeno moves the
    /// control points of a curve aside to get the edges of its line, which is
    /// true only for pieces that turn a little.
    fn gentle(&self) -> Self {
        if self.0.len() > MAX_GENTLE {
            return self.clone();
        }
        let mut out = Self(Vec::with_capacity(self.0.len()));
        let (mut begin, mut at) = ((0.0, 0.0), (0.0, 0.0));
        for s in &self.0 {
            let (b, c, d) = match *s {
                Step::Cubic(a, b, c, d, x, y) => ((a, b), (c, d), (x, y)),
                Step::Quad(a, b, x, y) => {
                    let near = |p: Point| (p.0 + (a - p.0) / 1.5, p.1 + (b - p.1) / 1.5);
                    (near(at), near((x, y)), (x, y))
                }
                Step::Move(x, y) => {
                    (begin, at) = ((x, y), (x, y));
                    out.0.push(*s);
                    continue;
                }
                Step::Line(x, y) => {
                    at = (x, y);
                    out.0.push(*s);
                    continue;
                }
                Step::Close => {
                    at = begin;
                    out.0.push(*s);
                    continue;
                }
            };
            // How far the control points turn, in pieces of 12 degrees.
            let sides = [(at, b), (b, c), (c, d)].map(|(p, q)| (q.0 - p.0, q.1 - p.1));
            let mut turn = 0.0;
            let mut last: Option<Point> = None;
            for v in sides.into_iter().filter(|v| v.0.hypot(v.1) > 1.0e-6) {
                if let Some(u) = last {
                    turn += (u.0 * v.1 - u.1 * v.0).atan2(u.0 * v.0 + u.1 * v.1).abs();
                }
                last = Some(v);
            }
            let n = (turn.to_degrees() / 12.0).ceil().clamp(1.0, 32.0);
            let mut rest = [at, b, c, d];
            for i in 0..n as usize {
                // The first part of what is left.
                let t = 1.0 / (n - i as f64);
                let on = |p: Point, q: Point| (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t);
                let [a, b, c, d] = rest;
                let (ab, bc, cd) = (on(a, b), on(b, c), on(c, d));
                let (abc, bcd) = (on(ab, bc), on(bc, cd));
                let middle = if t >= 1.0 { d } else { on(abc, bcd) };
                out.0
                    .push(Step::Cubic(ab.0, ab.1, abc.0, abc.1, middle.0, middle.1));
                rest = [middle, bcd, cd, d];
            }
            at = d;
        }
        out
    }

    /// The tips of sharp corners. The rasterizer cuts every corner of less
    /// than a right angle off, however far it may reach.
    pub fn tips(&self, width: f64, limit: f64) -> Self {
        type Way = (f64, f64);
        let way = |from: Point, to: &[Point]| -> Option<Way> {
            to.iter().find_map(|p| {
                let (x, y) = (p.0 - from.0, p.1 - from.1);
                let l = x.hypot(y);
                (l > 1.0e-6).then(|| (x / l, y / l))
            })
        };
        let r = width / 2.0;
        let mut out = Self::default();
        let mut corner = |p: Point, u: Way, v: Way| {
            let dot = u.0 * v.0 + u.1 * v.1;
            let half = ((1.0 + dot) / 2.0).max(0.0).sqrt();
            // Corners of a right angle and more have their tips.
            if dot >= 0.0 || half * limit < 1.0 || half < 1.0e-3 {
                return;
            }
            let side = if u.0 * v.1 - u.1 * v.0 > 0.0 { r } else { -r };
            let (a, b) = ((u.1 * side, -u.0 * side), (v.1 * side, -v.0 * side));
            let by = 1.0 / (2.0 * half * half);
            out.figure(&[
                p,
                (p.0 + a.0, p.1 + a.1),
                (p.0 + (a.0 + b.0) * by, p.1 + (a.1 + b.1) * by),
                (p.0 + b.0, p.1 + b.1),
            ]);
        };
        let (mut begin, mut at) = ((0.0, 0.0), (0.0, 0.0));
        let (mut first, mut last): (Option<Way>, Option<Way>) = (None, None);
        for s in &self.0 {
            let (leaves, comes, to) = match *s {
                Step::Move(x, y) => {
                    (begin, at) = ((x, y), (x, y));
                    (first, last) = (None, None);
                    continue;
                }
                Step::Line(x, y) => (way(at, &[(x, y)]), way(at, &[(x, y)]), (x, y)),
                Step::Quad(a, b, x, y) => {
                    let back = way((x, y), &[(a, b), at]);
                    (
                        way(at, &[(a, b), (x, y)]),
                        back.map(|w| (-w.0, -w.1)),
                        (x, y),
                    )
                }
                Step::Cubic(a, b, c, d, x, y) => {
                    let back = way((x, y), &[(c, d), (a, b), at]);
                    let out = way(at, &[(a, b), (c, d), (x, y)]);
                    (out, back.map(|w| (-w.0, -w.1)), (x, y))
                }
                Step::Close => (way(at, &[begin]), way(at, &[begin]), begin),
            };
            if let (Some(u), Some(v)) = (last, leaves) {
                corner(at, u, v);
            }
            first = first.or(leaves);
            last = comes.or(last);
            at = to;
            if matches!(s, Step::Close) {
                if let (Some(u), Some(v)) = (last, first) {
                    corner(at, u, v);
                }
                (first, last) = (None, None);
            }
        }
        out
    }

    /// The same outline, moved, turned and scaled.
    pub fn moved(&self, m: &Matrix) -> Self {
        Self(
            self.0
                .iter()
                .map(|s| match *s {
                    Step::Move(x, y) => {
                        let p = m.apply(x, y);
                        Step::Move(p.0, p.1)
                    }
                    Step::Line(x, y) => {
                        let p = m.apply(x, y);
                        Step::Line(p.0, p.1)
                    }
                    Step::Quad(a, b, x, y) => {
                        let (c, p) = (m.apply(a, b), m.apply(x, y));
                        Step::Quad(c.0, c.1, p.0, p.1)
                    }
                    Step::Cubic(a, b, c, d, x, y) => {
                        let (q, r, p) = (m.apply(a, b), m.apply(c, d), m.apply(x, y));
                        Step::Cubic(q.0, q.1, r.0, r.1, p.0, p.1)
                    }
                    Step::Close => Step::Close,
                })
                .collect(),
        )
    }

    /// The points the outline lies between, those of curves included: left,
    /// top, right and bottom. Nothing, if one of them is no number.
    pub fn bounds(&self) -> Option<[f64; 4]> {
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        let mut ok = true;
        let mut see = |x: f64, y: f64| {
            ok &= x.is_finite() && y.is_finite();
            b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
        };
        for s in &self.0 {
            match *s {
                Step::Move(x, y) | Step::Line(x, y) => see(x, y),
                Step::Quad(a, b, x, y) => {
                    see(a, b);
                    see(x, y);
                }
                Step::Cubic(a, b, c, d, x, y) => {
                    see(a, b);
                    see(c, d);
                    see(x, y);
                }
                Step::Close => {}
            }
        }
        (ok && b[0] <= b[2]).then_some(b)
    }

    /// The figures of the outline as points joined by straight lines, and
    /// whether each is closed. Curves are cut finely where they pass through
    /// the box and left coarse outside of it.
    fn flattened(&self, area: &[f64; 4]) -> Vec<(Vec<(f64, f64)>, bool)> {
        let mut out: Vec<(Vec<(f64, f64)>, bool)> = Vec::new();
        let mut left = MAX_PIECES;
        let mut begin = (0.0, 0.0);
        for s in &self.0 {
            if let Step::Move(x, y) = *s {
                begin = (x, y);
                out.push((vec![begin], false));
                continue;
            }
            if out.last().is_none_or(|l| l.1) {
                // After a figure was closed the next starts where it did.
                out.push((vec![begin], false));
            }
            let Some((points, closed)) = out.last_mut() else {
                continue;
            };
            let from = points.last().copied().unwrap_or(begin);
            match *s {
                Step::Line(x, y) => points.push((x, y)),
                Step::Quad(a, b, x, y) => {
                    let near = |p: (f64, f64)| (p.0 + (a - p.0) / 1.5, p.1 + (b - p.1) / 1.5);
                    let curve = [from, near(from), near((x, y)), (x, y)];
                    pieces(curve, area, 16, &mut left, points);
                }
                Step::Cubic(a, b, c, d, x, y) => {
                    pieces([from, (a, b), (c, d), (x, y)], area, 16, &mut left, points);
                }
                Step::Close => *closed = true,
                Step::Move(..) => {}
            }
        }
        out
    }

    /// What of the outline lies in a box, when it is filled.
    fn clipped(&self, area: &[f64; 4]) -> Self {
        let mut out = Self::default();
        for (mut points, _) in self.flattened(area) {
            // One side of the box after the other.
            for side in 0..4 {
                let inside = |p: &(f64, f64)| match side {
                    0 => p.0 >= area[0],
                    1 => p.1 >= area[1],
                    2 => p.0 <= area[2],
                    _ => p.1 <= area[3],
                };
                let Some(mut before) = points.last().copied() else {
                    break;
                };
                let mut kept = Vec::with_capacity(points.len());
                for p in points {
                    if inside(&p) != inside(&before) {
                        let edge = area[side];
                        kept.push(if side % 2 == 0 {
                            let t = (edge - before.0) / (p.0 - before.0);
                            (edge, before.1 + (p.1 - before.1) * t)
                        } else {
                            let t = (edge - before.1) / (p.1 - before.1);
                            (before.0 + (p.0 - before.0) * t, edge)
                        });
                    }
                    if inside(&p) {
                        kept.push(p);
                    }
                    before = p;
                }
                points = kept;
            }
            if points.len() > 2 {
                out.figure(&points);
            }
        }
        out
    }

    /// What of the outline lies in a box, when it is drawn as a line.
    fn cut(&self, area: &[f64; 4]) -> Self {
        let mut out = Self::default();
        for (mut points, closed) in self.flattened(area) {
            if closed && let Some(first) = points.first().copied() {
                points.push(first);
            }
            let mut at = None;
            for pair in points.windows(2) {
                let Some((a, b)) = within(pair[0], pair[1], area) else {
                    at = None;
                    continue;
                };
                if at != Some(a) {
                    out.0.push(Step::Move(a.0, a.1));
                }
                out.0.push(Step::Line(b.0, b.1));
                at = Some(b);
            }
        }
        out
    }

    fn commands(&self) -> Vec<Command> {
        let at = |x: f64, y: f64| Vector::new(x as f32, y as f32);
        self.0
            .iter()
            .map(|s| match *s {
                Step::Move(x, y) => Command::MoveTo(at(x, y)),
                Step::Line(x, y) => Command::LineTo(at(x, y)),
                Step::Quad(a, b, x, y) => Command::QuadTo(at(a, b), at(x, y)),
                Step::Cubic(a, b, c, d, x, y) => Command::CurveTo(at(a, b), at(c, d), at(x, y)),
                Step::Close => Command::Close,
            })
            .collect()
    }
}

type Point = (f64, f64);

/// Splits a curve into straight pieces, as fine as the eye needs within the
/// box, and adds their ends.
fn pieces(c: [Point; 4], area: &[f64; 4], depth: u32, left: &mut usize, out: &mut Vec<Point>) {
    let all = |f: &dyn Fn(&Point) -> bool| c.iter().all(f);
    let beside = all(&|p| p.0 < area[0])
        || all(&|p| p.1 < area[1])
        || all(&|p| p.0 > area[2])
        || all(&|p| p.1 > area[3]);
    // How far the curve is from a straight line at most.
    let bend = |a: Point, b: Point, c: Point| (a.0 - 2.0 * b.0 + c.0).hypot(a.1 - 2.0 * b.1 + c.1);
    let flat = bend(c[0], c[1], c[2]).max(bend(c[1], c[2], c[3])) < 0.15;
    if beside || flat || depth == 0 || *left == 0 {
        out.push(c[3]);
        return;
    }
    *left -= 1;
    let mid = |a: Point, b: Point| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let (p, q, r) = (mid(c[0], c[1]), mid(c[1], c[2]), mid(c[2], c[3]));
    let (s, t) = (mid(p, q), mid(q, r));
    let m = mid(s, t);
    pieces([c[0], p, s, m], area, depth - 1, left, out);
    pieces([m, t, r, c[3]], area, depth - 1, left, out);
}

/// The part of a straight line that lies in a box.
fn within(a: Point, b: Point, area: &[f64; 4]) -> Option<(Point, Point)> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut from, mut to) = (0.0_f64, 1.0_f64);
    for (d, room) in [
        (-dx, a.0 - area[0]),
        (dx, area[2] - a.0),
        (-dy, a.1 - area[1]),
        (dy, area[3] - a.1),
    ] {
        if d == 0.0 {
            if room < 0.0 {
                return None;
            }
        } else if d < 0.0 {
            from = from.max(room / d);
        } else {
            to = to.min(room / d);
        }
    }
    let at = |t: f64| match t {
        0.0 => a,
        1.0 => b,
        t => (a.0 + dx * t, a.1 + dy * t),
    };
    (from <= to).then(|| (at(from), at(to)))
}

/// Red, green, blue and how opaque, the colours not multiplied.
pub type Rgba = [u8; 4];

/// What an outline is filled with. Places are in the points of the shape.
#[derive(Debug, Clone)]
pub enum Paint<'a> {
    Solid(Rgba),
    /// Along a line from one point to another.
    Linear {
        stops: Vec<(f64, Rgba)>,
        from: (f64, f64),
        to: (f64, f64),
    },
    /// Outwards from a point to an ellipse or a rectangle of this size.
    Radial {
        stops: Vec<(f64, Rgba)>,
        center: (f64, f64),
        reach: (f64, f64),
        square: bool,
    },
    /// Two colours by turns: a tile of 8 by 8, a bit for each place.
    Pattern {
        tile: [u8; 8],
        /// The size of a place in whole dots.
        cell: i64,
        fore: Rgba,
        back: Rgba,
    },
    /// A picture laid into a frame: x, y, width and height, where the part
    /// that is cut off may lie outside.
    Picture {
        pixels: &'a Pixels,
        frame: (f64, f64, f64, f64),
        opacity: f64,
        /// Whether it is laid side by side over everything, and whether
        /// every second one is mirrored across and down.
        tiles: Option<(bool, bool)>,
    },
}

/// A change to the colours of a picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Change {
    /// From one colour where it is dark to another where it is bright.
    Two(Rgba, Rgba),
    /// Brighter and with more contrast, from -1 to 1.
    Light { bright: f64, contrast: f64 },
    /// Without colour.
    Grey,
    /// White from this brightness on, black below.
    BlackWhite(f64),
    /// One colour for another one, where it is exactly that.
    Swap(Rgba, Rgba),
    /// One colour everywhere, as opaque as the picture is.
    All(Rgba),
    /// The hue turned by this share of the circle; saturation and lightness
    /// times a factor.
    Hsl(f64, f64, f64),
    /// The hue moved towards another one by a share of the way.
    Tint(f64, f64),
    /// How opaque it is.
    Alpha(Alpha),
    /// A colour laid over it.
    Over(Rgba, crate::style::Blend),
}

/// A change to how opaque a picture is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Alpha {
    /// The other way round.
    Inverse,
    /// Opaque from here on, clear below.
    Step(f64),
    /// This everywhere.
    All(f64),
    /// What is not fully opaque becomes clear.
    Floor,
    /// What is not fully clear becomes opaque.
    Ceiling,
}

impl Change {
    /// What becomes of a colour.
    pub fn of(self, c: Rgba) -> Rgba {
        let light = |c: Rgba| {
            (0.2126 * f64::from(c[0]) + 0.7152 * f64::from(c[1]) + 0.0722 * f64::from(c[2])) / 255.0
        };
        let with = |f: &dyn Fn(usize) -> f64| -> Rgba {
            let v = |i| (f(i) * 255.0).round().clamp(0.0, 255.0) as u8;
            [v(0), v(1), v(2), c[3]]
        };
        match self {
            Self::Two(a, b) => {
                let t = light(c);
                with(&|i| (f64::from(a[i]) * (1.0 - t) + f64::from(b[i]) * t) / 255.0)
            }
            Self::Light { bright, contrast } => {
                let by = if contrast > 0.0 {
                    1.0 / (1.0 - contrast).max(0.01)
                } else {
                    1.0 + contrast
                };
                // Half of the brightness comes before the contrast, and half
                // after it. Measured in PowerPoint.
                let more = bright * f64::midpoint(1.0, by);
                with(&|i| (f64::from(c[i]) / 255.0 - 0.5) * by + 0.5 + more)
            }
            Self::Grey => with(&|_| light(c)),
            Self::BlackWhite(from) => with(&|_| f64::from(u8::from(light(c) >= from))),
            Self::Swap(from, to) => {
                if c[..3] == from[..3] {
                    [to[0], to[1], to[2], times(c[3], to[3])]
                } else {
                    c
                }
            }
            Self::All(to) => [to[0], to[1], to[2], times(c[3], to[3])],
            Self::Hsl(hue, sat, lum) => {
                let [h, s, l] = crate::style::to_hsl([0, 1, 2].map(|i| f64::from(c[i]) / 255.0));
                let rgb = crate::style::from_hsl([
                    h + hue,
                    (s * sat).clamp(0.0, 1.0),
                    (l * lum).clamp(0.0, 1.0),
                ]);
                with(&|i| rgb[i])
            }
            Self::Tint(hue, by) => {
                let [h, s, l] = crate::style::to_hsl([0, 1, 2].map(|i| f64::from(c[i]) / 255.0));
                // The shorter way around the circle.
                let way = (hue - h + 0.5).rem_euclid(1.0) - 0.5;
                let rgb = crate::style::from_hsl([h + way * by.clamp(0.0, 1.0), s, l]);
                with(&|i| rgb[i])
            }
            Self::Alpha(how) => {
                let a = f64::from(c[3]) / 255.0;
                let a = match how {
                    Alpha::Inverse => 1.0 - a,
                    Alpha::Step(from) => f64::from(u8::from(a >= from)),
                    Alpha::All(a) => a,
                    Alpha::Floor => f64::from(u8::from(c[3] == 255)),
                    Alpha::Ceiling => f64::from(u8::from(c[3] > 0)),
                };
                // Turned around, PowerPoint leaves nothing but black.
                let black = matches!(how, Alpha::Inverse);
                let [r, g, b] = [0, 1, 2].map(|i| if black { 0 } else { c[i] });
                [r, g, b, (a * 255.0).round().clamp(0.0, 255.0) as u8]
            }
            Self::Over(over, how) => {
                let [r, g, b] = [0, 1, 2].map(|i| how.tint(c[i], over[i], over[3]));
                [r, g, b, c[3]]
            }
        }
    }
}

fn times(a: u8, b: u8) -> u8 {
    (u32::from(a) * u32::from(b) / 255) as u8
}

/// Mixes two colours as light mixes, which is how PowerPoint does it.
fn mix(a: Rgba, b: Rgba, t: f64) -> Rgba {
    let light = |v: u8| {
        let v = f64::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let back = |v: f64| {
        let v = if v <= 0.003_130_8 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        };
        (v * 255.0).round() as u8
    };
    let between = |a: f64, b: f64| a * (1.0 - t) + b * t;
    std::array::from_fn(|i| {
        if i == 3 {
            between(f64::from(a[3]), f64::from(b[3])).round() as u8
        } else if a[i] == b[i] {
            a[i]
        } else {
            back(between(light(a[i]), light(b[i])))
        }
    })
}

/// The colours of a gradient in equal steps.
fn ramp(stops: &[(f64, Rgba)], steps: usize) -> Vec<Rgba> {
    (0..=steps)
        .map(|i| along(stops, i as f64 / steps as f64))
        .collect()
}

fn step(ramp: &[Rgba], t: f64) -> Rgba {
    let last = ramp.len().saturating_sub(1);
    let i = (t.clamp(0.0, 1.0) * last as f64).round() as usize;
    ramp.get(i).copied().unwrap_or([0; 4])
}

fn along(stops: &[(f64, Rgba)], t: f64) -> Rgba {
    let Some(first) = stops.first() else {
        return [0; 4];
    };
    if t <= first.0 {
        return first.1;
    }
    for pair in stops.windows(2) {
        let ((a, ca), (b, cb)) = (pair[0], pair[1]);
        if t <= b {
            return mix(ca, cb, if b > a { (t - a) / (b - a) } else { 1.0 });
        }
    }
    stops.last().map_or([0; 4], |s| s.1)
}

impl Paint<'_> {
    /// The colour of a place. Those of a gradient are worked out before.
    fn at(&self, x: f64, y: f64, px: i64, py: i64, ramp: &[Rgba]) -> Rgba {
        match self {
            Self::Solid(c) => *c,
            Self::Linear { from, to, .. } => {
                let (dx, dy) = (to.0 - from.0, to.1 - from.1);
                let len = dx * dx + dy * dy;
                let t = if len > 0.0 {
                    ((x - from.0) * dx + (y - from.1) * dy) / len
                } else {
                    0.0
                };
                step(ramp, t)
            }
            Self::Radial {
                center,
                reach,
                square,
                ..
            } => {
                let dx = (x - center.0) / reach.0.max(1.0e-9);
                let dy = (y - center.1) / reach.1.max(1.0e-9);
                let t = if *square {
                    dx.abs().max(dy.abs())
                } else {
                    dx.hypot(dy)
                };
                step(ramp, t)
            }
            Self::Pattern {
                tile,
                cell,
                fore,
                back,
            } => {
                let place = |at: i64| at.div_euclid((*cell).max(1)).rem_euclid(8) as usize;
                let (x, y) = (place(px), place(py));
                if tile[y] >> (7 - x) & 1 == 1 {
                    *fore
                } else {
                    *back
                }
            }
            Self::Picture {
                pixels,
                frame,
                opacity,
                tiles,
            } => {
                let mut u = (x - frame.0) / frame.2.max(1.0e-9);
                let mut v = (y - frame.1) / frame.3.max(1.0e-9);
                if let Some((across, down)) = tiles {
                    let one = |at: f64, mirrored: bool| {
                        let rest = at.rem_euclid(1.0);
                        if mirrored && at.floor().rem_euclid(2.0) >= 1.0 {
                            1.0 - rest
                        } else {
                            rest
                        }
                    };
                    (u, v) = (one(u, *across), one(v, *down));
                }
                let mut c = pixels.sample(u * pixels.width as f64, v * pixels.height as f64);
                c[3] = (f64::from(c[3]) * opacity).round() as u8;
                c
            }
        }
    }
}

/// How a line is drawn, in points.
#[derive(Debug, Clone, PartialEq)]
pub struct Pen {
    pub width: f64,
    pub dash: Vec<f64>,
    pub cap: Cap,
    pub join: Join,
    /// How far a corner may reach out, in widths of the line.
    pub miter: f64,
    /// Where in the dashes the line begins.
    pub start: f64,
    /// The strips a line consists of that is more than one, as shares of
    /// its width, counted from its left side. None for a single line.
    pub bands: Vec<(f64, f64)>,
}

impl Default for Pen {
    fn default() -> Self {
        Self {
            width: 1.0,
            dash: Vec::new(),
            cap: Cap::Butt,
            join: Join::Miter,
            miter: 4.0,
            start: 0.0,
            bands: Vec::new(),
        }
    }
}

/// A line that runs beside another one, to its right by a distance.
fn shifted(points: &[(f64, f64)], closed: bool, by: f64, sharp: bool) -> Vec<Step> {
    let mut p: Vec<(f64, f64)> = Vec::with_capacity(points.len());
    for q in points {
        if p.last()
            .is_none_or(|l| (l.0 - q.0).hypot(l.1 - q.1) > 1.0e-6)
        {
            p.push(*q);
        }
    }
    if closed && p.len() > 2 && (p[0].0 - p[p.len() - 1].0).hypot(p[0].1 - p[p.len() - 1].1) < 1e-6
    {
        p.pop();
    }
    let n = p.len();
    if n < 2 {
        return Vec::new();
    }
    let sides = if closed && n > 2 { n } else { n - 1 };
    // The direction and length of each side.
    let way: Vec<(f64, f64, f64)> = (0..sides)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            let long = (b.0 - a.0).hypot(b.1 - a.1);
            ((b.0 - a.0) / long, (b.1 - a.1) / long, long)
        })
        .collect();
    let beside = |q: (f64, f64), w: (f64, f64, f64)| (q.0 - w.1 * by, q.1 + w.0 * by);
    let mut out = Vec::with_capacity(n + 8);
    let corner = |out: &mut Vec<(f64, f64)>, i: usize| {
        let (Some(before), Some(after)) = (
            if i > 0 || sides == n {
                way.get((i + sides - 1) % sides)
            } else {
                None
            },
            way.get(i),
        ) else {
            let w = way[i.min(sides - 1)];
            out.push(beside(p[i], w));
            return;
        };
        let turn = before.0 * after.1 - before.1 * after.0;
        let along = before.0 * after.0 + before.1 * after.1;
        let (a, b) = (beside(p[i], *before), beside(p[i], *after));
        // Where both meet when they are made longer or shorter.
        let reach = by * turn / (1.0 + along).max(1.0e-9);
        let outer = turn * by < 0.0;
        if !outer {
            if reach.abs() < before.2.min(after.2) {
                out.push((a.0 - before.0 * reach.abs(), a.1 - before.1 * reach.abs()));
            } else {
                out.extend([a, b]);
            }
        } else if sharp && along > -0.95 {
            out.push((a.0 + before.0 * reach.abs(), a.1 + before.1 * reach.abs()));
        } else {
            // Round about the corner.
            let angle = turn.atan2(along);
            let steps = (angle.abs() / 0.2).ceil().max(1.0) as usize;
            let (x, y) = (a.0 - p[i].0, a.1 - p[i].1);
            for k in 0..=steps {
                let (s, c) = (angle * k as f64 / steps as f64).sin_cos();
                out.push((p[i].0 + x * c - y * s, p[i].1 + x * s + y * c));
            }
        }
    };
    for i in 0..n {
        corner(&mut out, i);
    }
    let mut steps: Vec<Step> = out
        .iter()
        .enumerate()
        .map(|(i, q)| {
            if i == 0 {
                Step::Move(q.0, q.1)
            } else {
                Step::Line(q.0, q.1)
            }
        })
        .collect();
    if sides == n {
        steps.push(Step::Close);
    }
    steps
}

/// How much of each pixel something covers, and where.
#[derive(Clone)]
pub struct Cover {
    pub alpha: Vec<u8>,
    pub left: i64,
    pub top: i64,
    pub width: usize,
    pub height: usize,
}

impl Cover {
    /// Room around it, so that it can become softer.
    fn padded(&self, by: usize) -> Self {
        let (w, h) = (self.width + 2 * by, self.height + 2 * by);
        let mut alpha = vec![0; w * h];
        for (y, row) in self.alpha.chunks_exact(self.width).enumerate() {
            let at = (y + by) * w + by;
            alpha[at..at + self.width].copy_from_slice(row);
        }
        Self {
            alpha,
            left: self.left - by as i64,
            top: self.top - by as i64,
            width: w,
            height: h,
        }
    }

    /// Blurred three times with a box, which comes close to a soft edge of
    /// the eye's kind.
    pub fn blurred(&self, radius: f64) -> Self {
        let r = ((radius / 2.0).round() as usize).min(MAX_BLUR);
        if r == 0 {
            return self.padded(0);
        }
        let mut out = self.padded(r * 2);
        let side = r.div_ceil(2).max(1);
        let mut spare = vec![0u8; out.alpha.len()];
        for _ in 0..3 {
            blur(&out.alpha, &mut spare, out.width, out.height, side);
            // Once more across: the result is turned by that.
            blur(&spare, &mut out.alpha, out.height, out.width, side);
        }
        out
    }

    /// What any of these covers.
    pub fn joined(covers: &[Self]) -> Option<Self> {
        let left = covers.iter().map(|c| c.left).min()?;
        let top = covers.iter().map(|c| c.top).min()?;
        let right = covers.iter().map(|c| c.left + c.width as i64).max()?;
        let bottom = covers.iter().map(|c| c.top + c.height as i64).max()?;
        let (width, height) = ((right - left) as usize, (bottom - top) as usize);
        let mut alpha = vec![0u8; width * height];
        for c in covers {
            let (x, y) = ((c.left - left) as usize, (c.top - top) as usize);
            for (i, row) in c.alpha.chunks_exact(c.width).take(c.height).enumerate() {
                let at = (y + i) * width + x;
                for (to, a) in alpha[at..at + c.width].iter_mut().zip(row) {
                    *to = (*to).max(*a);
                }
            }
        }
        Some(Self {
            alpha,
            left,
            top,
            width,
            height,
        })
    }

    /// What of this another one leaves free.
    pub fn without(&self, other: &Self) -> Self {
        let mut alpha = self.alpha.clone();
        for (i, a) in alpha.iter_mut().enumerate().filter(|(_, a)| **a > 0) {
            let x = self.left + (i % self.width) as i64 - other.left;
            let y = self.top + (i / self.width) as i64 - other.top;
            if (0..other.width as i64).contains(&x) && (0..other.height as i64).contains(&y) {
                let o = other.alpha[y as usize * other.width + x as usize];
                *a = (u32::from(*a) * (255 - u32::from(o)) / 255) as u8;
            }
        }
        Self { alpha, ..*self }
    }

    /// The edges moved inwards by a distance and softened around there, as
    /// PowerPoint does it.
    pub fn softened(&self, radius: f64) -> Self {
        let r = radius.round().clamp(0.0, MAX_BLUR as f64) as u32;
        let mut out = self.padded(0);
        let (w, h) = (out.width, out.height);
        // How far it is upwards or downwards to where nothing is covered;
        // what lies beyond the edge is not.
        let far = r + 1;
        let mut up = vec![far; w * h];
        for x in 0..w {
            for way in [false, true] {
                let mut from = 0;
                for i in 0..h {
                    let at = if way { h - 1 - i } else { i } * w + x;
                    from = if out.alpha[at] >= 128 {
                        (from + 1).min(far)
                    } else {
                        0
                    };
                    up[at] = up[at].min(from);
                }
            }
        }
        // Then a pixel stays if no column comes nearer than the distance.
        let square = |v: i64| v * v;
        let reach = i64::from(r);
        let mut row = vec![0i64; w + 2];
        let mut gone = vec![0i32; w + 3];
        for y in 0..h {
            for (to, v) in row[1..].iter_mut().zip(&up[y * w..(y + 1) * w]) {
                *to = i64::from(*v);
            }
            // How far each column makes its neighbours go away, as ranges.
            gone.fill(0);
            for (x, v) in row.iter().enumerate() {
                let left = square(reach) - square(*v);
                if left >= 0 {
                    let wide = left.isqrt() as usize;
                    gone[x.saturating_sub(wide)] += 1;
                    gone[(x + wide).min(w + 1) + 1] -= 1;
                }
            }
            let alpha = &mut out.alpha[y * w..(y + 1) * w];

            let mut over = gone[0];
            for (a, by) in alpha.iter_mut().zip(&gone[1..]) {
                over += by;
                *a = if over > 0 { 0 } else { 255 };
            }
        }
        out.blurred(radius)
    }
}

/// Blurs the rows and writes them as columns.
fn blur(from: &[u8], to: &mut [u8], w: usize, h: usize, r: usize) {
    let n = (2 * r + 1) as u32;
    for y in 0..h {
        let row = &from[y * w..(y + 1) * w];
        let mut sum: u32 = row.iter().take(r).map(|v| u32::from(*v)).sum();
        for x in 0..w {
            if let Some(v) = row.get(x + r) {
                sum += u32::from(*v);
            }
            to[x * h + y] = (sum / n) as u8;
            if x >= r {
                sum -= u32::from(row[x - r]);
            }
        }
    }
}

/// Something drawn by itself: the colour of each pixel, already weakened by
/// how much it covers, and that. It is only as large as what it shows.
#[derive(Clone)]
pub struct Layer {
    color: Vec<[u8; 3]>,
    /// How much it covers, and where.
    cover: Cover,
}

impl Layer {
    /// From the same thing drawn on black and on white: where the two
    /// differ, what was there before shines through. Nothing if there is
    /// nothing to see.
    pub fn between(black: &[u8], white: &[u8], width: usize) -> Option<Self> {
        let width = width.max(1);
        let (black, white) = (black.as_chunks::<4>().0, white.as_chunks::<4>().0);
        // Where the paper is as it was, there is nothing.
        let empty = |b: &[u8; 4], w: &[u8; 4]| b[..3] == [0; 3] && w[..3] == [255; 3];
        let (mut left, mut right, mut top, mut bottom) = (width, 0, usize::MAX, 0);
        let rows = black.chunks_exact(width).zip(white.chunks_exact(width));
        for (y, (b, w)) in rows.enumerate() {
            let mut pairs = b.iter().zip(w);
            let Some(first) = pairs.position(|(b, w)| !empty(b, w)) else {
                continue;
            };
            let after = pairs.rev().position(|(b, w)| !empty(b, w));
            // Counted from the end of the row.
            let last = after.map_or(first, |n| width - 1 - n);
            (left, right) = (left.min(first), right.max(last + 1));
            (top, bottom) = (top.min(y), y + 1);
        }
        if bottom == 0 {
            return None;
        }
        let (wide, high) = (right - left, bottom - top);
        let mut color = Vec::with_capacity(wide * high);
        let mut alpha = Vec::with_capacity(wide * high);
        for y in top..bottom {
            let row = y * width + left..y * width + right;
            for (b, w) in black[row.clone()].iter().zip(&white[row]) {
                let through = (0..3).map(|i| w[i].saturating_sub(b[i])).max().unwrap_or(0);
                alpha.push(255 - through);
                color.push([b[0], b[1], b[2]]);
            }
        }
        Some(Self {
            color,
            cover: Cover {
                alpha,
                left: left as i64,
                top: top as i64,
                width: wide,
                height: high,
            },
        })
    }

    /// From colours that are already weakened by how much they cover.
    pub fn new(color: Vec<[u8; 3]>, cover: Cover) -> Self {
        Self { color, cover }
    }

    /// The colour at a place of the picture, at full strength, and how much
    /// is covered there, from 0 to 1.
    pub fn at(&self, x: f64, y: f64) -> ([f64; 3], f64) {
        let c = &self.cover;
        let (x, y) = (x.floor() as i64 - c.left, y.floor() as i64 - c.top);
        if !(0..c.width as i64).contains(&x) || !(0..c.height as i64).contains(&y) {
            return ([0.0; 3], 0.0);
        }
        let i = y as usize * c.width + x as usize;
        let alpha = f64::from(c.alpha[i]) / 255.0;
        if alpha == 0.0 {
            return ([0.0; 3], 0.0);
        }
        let full = self.color[i].map(|v| (f64::from(v) / alpha).min(255.0));
        (full, alpha)
    }

    /// The same between the middles of the pixels around.
    pub fn between_pixels(&self, x: f64, y: f64) -> ([f64; 3], f64) {
        let (x, y) = (x - 0.5, y - 0.5);
        let (u, v) = (x - x.floor(), y - y.floor());
        let (mut color, mut alpha) = ([0.0; 3], 0.0);
        for (dx, dy, part) in [
            (0.5, 0.5, (1.0 - u) * (1.0 - v)),
            (1.5, 0.5, u * (1.0 - v)),
            (0.5, 1.5, (1.0 - u) * v),
            (1.5, 1.5, u * v),
        ] {
            let (c, a) = self.at(x.floor() + dx, y.floor() + dy);
            for i in 0..3 {
                color[i] += c[i] * a * part;
            }
            alpha += a * part;
        }
        if alpha < 1e-3 {
            return ([0.0; 3], 0.0);
        }
        (color.map(|c| c / alpha), alpha)
    }

    /// What it covers.
    pub fn cover(&self) -> &Cover {
        &self.cover
    }

    /// The same with the alpha of something that covers less, such as
    /// softened edges.
    pub fn within(mut self, other: &Cover) -> Self {
        let Cover {
            left, top, width, ..
        } = self.cover;
        for (i, (alpha, color)) in self.cover.alpha.iter_mut().zip(&mut self.color).enumerate() {
            let x = left + (i % width) as i64 - other.left;
            let y = top + (i / width) as i64 - other.top;
            let new =
                if (0..other.width as i64).contains(&x) && (0..other.height as i64).contains(&y) {
                    other.alpha[y as usize * other.width + x as usize].min(*alpha)
                } else {
                    0
                };
            let old = u32::from(*alpha).max(1);
            for c in color {
                *c = (u32::from(*c) * u32::from(new) / old).min(255) as u8;
            }
            *alpha = new;
        }
        self
    }

    /// The mirror image below a line, as far as a picture of this height
    /// shows it: `share` says how much is left so many rows below it.
    pub fn mirrored(
        &self,
        bottom: f64,
        gap: f64,
        height: usize,
        share: impl Fn(f64) -> f64,
    ) -> Option<Self> {
        // The rows that show something of it.
        let end = (2.0 * bottom + gap - self.cover.top as f64 + 1.0).min(height as f64);
        let first = (bottom + gap - 1.0).max(0.0);
        if !(bottom + gap).is_finite() || end <= first {
            return None;
        }
        let (first, end) = (first as usize, end as usize);
        let wide = self.cover.width;
        let mut color = vec![[0; 3]; wide * (end - first)];
        let mut alpha = vec![0; wide * (end - first)];
        for y in first..end {
            let below = y as f64 + 0.5 - bottom - gap;
            let from = (bottom - below).floor() - self.cover.top as f64;
            if below <= 0.0 || from < 0.0 || from >= self.cover.height as f64 {
                continue;
            }
            let part = (share(below).clamp(0.0, 1.0) * 256.0) as u32;
            if part == 0 {
                continue;
            }
            let (to, from) = ((y - first) * wide, from as usize * wide);
            for x in 0..wide {
                alpha[to + x] = (u32::from(self.cover.alpha[from + x]) * part / 256) as u8;
                color[to + x] = self.color[from + x].map(|c| (u32::from(c) * part / 256) as u8);
            }
        }
        Some(Self {
            color,
            cover: Cover {
                alpha,
                left: self.cover.left,
                top: first as i64,
                width: wide,
                height: end - first,
            },
        })
    }

    /// Weakened: `share` says how much is left at a place of the picture.
    pub fn faded(mut self, share: impl Fn(f64, f64) -> f64) -> Self {
        let Cover {
            left, top, width, ..
        } = self.cover;
        for (i, (a, c)) in self.cover.alpha.iter_mut().zip(&mut self.color).enumerate() {
            if *a == 0 {
                continue;
            }
            let x = (left + (i % width) as i64) as f64 + 0.5;
            let y = (top + (i / width) as i64) as f64 + 0.5;
            let part = (share(x, y).clamp(0.0, 1.0) * 256.0) as u32;
            *a = (u32::from(*a) * part / 256) as u8;
            *c = c.map(|c| (u32::from(c) * part / 256) as u8);
        }
        self
    }

    /// Moved, pressed, turned or leaning: as far as a picture of this size,
    /// with some room around it, shows it.
    pub fn put(&self, m: &Matrix, size: (usize, usize), room: f64) -> Option<Self> {
        let back = m.inverse()?;
        let c = &self.cover;
        let (l, t) = (c.left as f64, c.top as f64);
        let (r, b) = (l + c.width as f64, t + c.height as f64);
        let ends = [(l, t), (r, t), (l, b), (r, b)].map(|(x, y)| m.apply(x, y));
        let room = room.clamp(0.0, 1000.0) + 1.0;
        let low = |v: f64| v.max(-room).floor();
        let x = ends.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
        let y = ends.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
        let (x, y) = (low(x), low(y));
        let right = ends.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
        let bottom = ends.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
        let right = right.min(size.0 as f64 + room).ceil();
        let bottom = bottom.min(size.1 as f64 + room).ceil();
        if !(right > x && bottom > y) {
            return None;
        }
        let (width, height) = ((right - x) as usize, (bottom - y) as usize);
        let mut color = Vec::with_capacity(width * height);
        let mut alpha = Vec::with_capacity(width * height);
        for row in 0..height {
            for col in 0..width {
                let (u, v) = back.apply(x + col as f64 + 0.5, y + row as f64 + 0.5);
                let (c, a) = self.between_pixels(u, v);
                color.push(c.map(|c| (c * a) as u8));
                alpha.push((a * 255.0).round() as u8);
            }
        }
        Some(Self {
            color,
            cover: Cover {
                alpha,
                left: x as i64,
                top: y as i64,
                width,
                height,
            },
        })
    }

    /// The same at another place.
    pub fn moved(mut self, x: i64, y: i64) -> Self {
        self.cover.left += x;
        self.cover.top += y;
        self
    }

    /// Painted over with a colour where a cover is, but only on itself.
    pub fn stained(mut self, with: &Cover, color: Rgba) -> Self {
        let Cover {
            left, top, width, ..
        } = self.cover;
        for (i, (a, c)) in self.cover.alpha.iter().zip(&mut self.color).enumerate() {
            let x = left + (i % width) as i64 - with.left;
            let y = top + (i / width) as i64 - with.top;
            if (0..with.width as i64).contains(&x) && (0..with.height as i64).contains(&y) {
                let on = u32::from(with.alpha[y as usize * with.width + x as usize]);
                let on = on * u32::from(color[3]);
                for (c, new) in c.iter_mut().zip(color) {
                    let new = u32::from(new) * u32::from(*a) / 255;
                    *c = ((u32::from(*c) * (65_025 - on) + new * on) / 65_025) as u8;
                }
            }
        }
        self
    }

    /// With a colour over all of it, as far as it covers anything itself.
    pub fn tinted(self, color: Rgba, blend: crate::style::Blend) -> Self {
        self.recolored(|c| Change::Over(color, blend).of(c))
    }

    /// One colour wherever something is covered.
    pub fn plain(mut cover: Cover, color: Rgba) -> Self {
        let times = |a: u8, b: u8| ((u32::from(a) * u32::from(b) + 127) / 255) as u8;
        let dots = cover.alpha.iter_mut().map(|a| {
            *a = times(*a, color[3]);
            [0, 1, 2].map(|i| times(color[i], *a))
        });
        Self {
            color: dots.collect(),
            cover,
        }
    }

    /// With other colours, which are handed over at full strength.
    pub fn recolored(mut self, change: impl Fn(Rgba) -> Rgba) -> Self {
        for (a, c) in self.cover.alpha.iter_mut().zip(&mut self.color) {
            let own = u32::from(*a).max(1);
            let full = c.map(|v| (u32::from(v) * 255 / own).min(255) as u8);
            let new = change([full[0], full[1], full[2], *a]);
            *a = new[3];
            *c = [0, 1, 2].map(|i| (u32::from(new[i]) * u32::from(*a) / 255) as u8);
        }
        self
    }

    /// Only what lies between left, top, right and bottom.
    pub fn cropped(self, [l, t, r, b]: [i64; 4]) -> Option<Self> {
        let c = &self.cover;
        let right = c.left.saturating_add(c.width as i64);
        let bottom = c.top.saturating_add(c.height as i64);
        if c.left >= l && c.top >= t && right <= r && bottom <= b {
            return Some(self);
        }
        let (l, t, r, b) = (l.max(c.left), t.max(c.top), r.min(right), b.min(bottom));
        if r <= l || b <= t {
            return None;
        }
        let columns = (l - c.left) as usize..(r - c.left) as usize;
        let rows = (t - c.top) as usize..(b - c.top) as usize;
        let of = |y: usize| y * c.width + columns.start..y * c.width + columns.end;
        let mut color = Vec::with_capacity(columns.len() * rows.len());
        let mut alpha = Vec::with_capacity(columns.len() * rows.len());
        for y in rows.clone() {
            color.extend_from_slice(&self.color[of(y)]);
            alpha.extend_from_slice(&c.alpha[of(y)]);
        }
        Some(Self {
            color,
            cover: Cover {
                alpha,
                left: l,
                top: t,
                width: columns.len(),
                height: rows.len(),
            },
        })
    }

    /// With another one on top, which mixes with it where both are. Neither
    /// may lie far away.
    pub fn below(self, top: &Self, blend: crate::style::Blend) -> Self {
        let (a, b) = (&self.cover, &top.cover);
        let (left, up) = (a.left.min(b.left), a.top.min(b.top));
        let right = (a.left + a.width as i64).max(b.left + b.width as i64);
        let bottom = (a.top + a.height as i64).max(b.top + b.height as i64);
        let (width, height) = ((right - left) as usize, (bottom - up) as usize);
        let mut color = vec![[0u8; 3]; width * height];
        let mut alpha = vec![0u8; width * height];
        for (at, one, first) in [(a, &self, true), (b, top, false)] {
            let (x, y) = ((at.left - left) as usize, (at.top - up) as usize);
            for row in 0..at.height {
                let from = row * at.width..(row + 1) * at.width;
                let to = (y + row) * width + x;
                let to = to..to + at.width;
                if first {
                    color[to.clone()].copy_from_slice(&one.color[from.clone()]);
                    alpha[to].copy_from_slice(&at.alpha[from]);
                    continue;
                }
                let below = color[to.clone()].iter_mut().zip(&mut alpha[to]);
                let above = one.color[from.clone()].iter().zip(&at.alpha[from]);
                for ((c, a), (new, on)) in below.zip(above) {
                    let (old, on) = (u32::from(*a), u32::from(*on));
                    for (c, new) in c.iter_mut().zip(new) {
                        // Where both are, they mix; elsewhere each is itself.
                        let full = |v: u8, a: u32| (u32::from(v) * 255 / a.max(1)).min(255) as u8;
                        let both = u32::from(blend.mix(full(*c, old), full(*new, on)));
                        let v = u32::from(*c) * (255 - on)
                            + u32::from(*new) * (255 - old)
                            + both * on * old / 255;
                        *c = ((v + 127) / 255).min(255) as u8;
                    }
                    *a = (old + on - (old * on + 127) / 255) as u8;
                }
            }
        }
        Self {
            color,
            cover: Cover {
                alpha,
                left,
                top: up,
                width,
                height,
            },
        }
    }

    /// Larger by so many pixels on every side, in the colours of what is
    /// near; or smaller.
    pub fn grown(&self, by: f64) -> Self {
        let wide = by.abs();
        if wide < 0.5 {
            return self.clone();
        }
        let strong = |a: &mut u8| *a = a.saturating_mul(16);
        if by < 0.0 {
            let room = (wide.min(MAX_BLUR as f64) as usize + 1) * 3;
            let mut around = self.cover.padded(room);
            for a in &mut around.alpha {
                *a = 255 - *a;
            }
            let mut hole = around.blurred(wide * 1.5);
            hole.alpha.iter_mut().for_each(strong);
            return self.clone().within(&self.cover.without(&hole));
        }
        let mut out = self.clone().blurred(wide * 1.5);
        for (a, c) in out.cover.alpha.iter_mut().zip(&mut out.color) {
            let own = u32::from(*a).max(1);
            strong(a);
            *c = c.map(|v| (u32::from(v) * u32::from(*a) / own).min(255) as u8);
        }
        out
    }

    /// Blurred as a whole.
    pub fn blurred(self, radius: f64) -> Self {
        if radius < 1.0 {
            return self;
        }
        let soft = |alpha: Vec<u8>| {
            Cover {
                alpha,
                ..self.cover
            }
            .blurred(radius)
            .alpha
        };
        let one = |i: usize| soft(self.color.iter().map(|c| c[i]).collect());
        let (r, g, b) = (one(0), one(1), one(2));
        Self {
            color: r
                .into_iter()
                .zip(g)
                .zip(b)
                .map(|((r, g), b)| [r, g, b])
                .collect(),
            cover: self.cover.blurred(radius),
        }
    }
}

/// The picture being drawn. It is opaque from the beginning.
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
    /// When drawing ends, wherever it is.
    pub deadline: Option<Instant>,
    late: Cell<bool>,
    dropped: Cell<bool>,
}

impl Canvas {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            data: vec![255; width * height * 4],
            deadline: None,
            late: Cell::new(false),
            dropped: Cell::new(false),
        }
    }

    /// Measures only: covers are worked out for it, and nothing is painted.
    pub fn measures(width: usize, height: usize, deadline: Option<Instant>) -> Self {
        Self {
            data: Vec::new(),
            deadline,
            width,
            height,
            late: Cell::new(false),
            dropped: Cell::new(false),
        }
    }

    /// Whether the time is up. From then on nothing is drawn.
    pub fn late(&self) -> bool {
        if !self.late.get() && self.deadline.is_some_and(|d| Instant::now() > d) {
            self.late.set(true);
        }
        self.late.get()
    }

    /// Whether an outline was too large to be drawn.
    pub fn dropped(&self) -> bool {
        self.dropped.get()
    }

    /// What an outline covers when it is filled, or drawn with a pen.
    pub fn cover(&self, outline: &Outline, m: &Matrix, pen: Option<&Pen>) -> Option<Cover> {
        self.cover_by(outline, m, pen, Rule::EvenOdd)
    }

    /// The same by one of the two rules of what is inside.
    pub fn cover_by(
        &self,
        outline: &Outline,
        m: &Matrix,
        pen: Option<&Pen>,
        rule: Rule,
    ) -> Option<Cover> {
        if outline.0.is_empty() || self.late() {
            return None;
        }
        if outline.0.len() > MAX_STEPS {
            self.dropped.set(true);
            return None;
        }
        let mut outline = outline.moved(m);
        let b = outline.bounds()?;
        let scale = m.size();
        let width = pen.map_or(0.0, |p| p.width * scale).min(f64::from(MAX_PEN));
        if !width.is_finite() {
            return None;
        }
        // What lies further out is cut off, so that the slopes of what is
        // seen stay as they are.
        let room = OUTSIDE + width.max(0.0);
        let area = [
            -room,
            -room,
            self.width as f64 + room,
            self.height as f64 + room,
        ];
        let outside =
            |b: &[f64; 4]| b[0] < area[0] || b[1] < area[1] || b[2] > area[2] || b[3] > area[3];
        // Dashes count from where the line begins, wherever that is.
        if let Some(dashes) = pen.and_then(|p| outline.dashes(p, scale, &area)) {
            outline = dashes;
        }
        if outside(&b) {
            outline = match pen {
                Some(_) => outline.cut(&area),
                None => outline.clipped(&area),
            };
        }
        if let Some(p) = pen.filter(|p| !p.bands.is_empty() && width > 1.5) {
            let lines = outline.flattened(&area);
            let mut covers = Vec::new();
            for (from, to) in &p.bands {
                let off = (f64::midpoint(*from, *to) - 0.5) * width;
                let mut beside = Outline::default();
                for (points, closed) in &lines {
                    beside
                        .0
                        .extend(shifted(points, *closed, off, p.join == Join::Miter));
                }
                let own = Pen {
                    width: (to - from) * width,
                    dash: Vec::new(),
                    bands: Vec::new(),
                    ..p.clone()
                };
                covers.extend(self.cover_by(&beside, &Matrix::ONE, Some(&own), rule));
            }
            return Cover::joined(&covers);
        }
        if let Some(p) = pen {
            let tips = (p.join == Join::Miter).then(|| outline.tips(width.max(0.6), p.miter));
            if self.late() {
                return None;
            }
            let line = outline.line_of(p, scale)?;
            let covers = [Some(line), tips.filter(|t| !t.0.is_empty())];
            let covers = covers.into_iter().flatten();
            let covers: Vec<Cover> = covers
                .filter_map(|o| self.filled(&o, Rule::NonZero))
                .collect();
            return Cover::joined(&covers);
        }
        self.filled(&outline, rule)
    }

    /// What an outline in pixels covers.
    fn filled(&self, outline: &Outline, rule: Rule) -> Option<Cover> {
        // Drawn on a sheet of its own size, moved by whole pixels.
        let b = outline.bounds()?;
        let (left, top) = (b[0].floor(), b[1].floor());
        let side = |from: f64, to: f64| (to.ceil() - from).clamp(1.0, 1.0e6) as usize;
        let (width, height) = (side(left, b[2]), side(top, b[3]));
        let outline = outline.moved(&Matrix::shift(-left, -top));
        let late = || self.late();
        let alpha = raster::fill(&outline, width, height, rule, &late);
        if alpha.is_none() && !late() {
            self.dropped.set(true);
        }
        Some(Cover {
            alpha: alpha?,
            left: left as i64,
            top: top as i64,
            width,
            height,
        })
    }

    /// Paints what is covered.
    pub fn paint(&mut self, cover: &Cover, paint: &Paint, m: &Matrix) {
        let Some(back) = m.inverse() else { return };
        let solid = match paint {
            Paint::Solid(c) => Some(*c),
            _ => None,
        };
        let colors = match paint {
            Paint::Linear { stops, .. } | Paint::Radial { stops, .. } => {
                ramp(stops, (cover.width + cover.height).clamp(16, 4096))
            }
            _ => Vec::new(),
        };
        for row in 0..cover.height {
            let y = cover.top + row as i64;
            if y < 0 || y >= self.height as i64 {
                continue;
            }
            let line = &cover.alpha[row * cover.width..(row + 1) * cover.width];
            for (col, a) in line.iter().enumerate() {
                let x = cover.left + col as i64;
                if *a == 0 || x < 0 || x >= self.width as i64 {
                    continue;
                }
                let c = solid.unwrap_or_else(|| {
                    let (u, v) = back.apply(x as f64 + 0.5, y as f64 + 0.5);
                    paint.at(u, v, x, y, &colors)
                });
                let alpha = u32::from(*a) * u32::from(c[3]);
                if alpha == 0 {
                    continue;
                }
                let i = (y as usize * self.width + x as usize) * 4;
                for (to, from) in self.data[i..i + 3].iter_mut().zip(c) {
                    let mixed =
                        u32::from(from) * alpha + u32::from(*to) * (65_025 - alpha) + 32_512;
                    *to = (mixed / 65_025) as u8;
                }
            }
        }
    }

    /// Lays something drawn by itself over the picture.
    pub fn lay(&mut self, layer: &Layer) {
        let at = &layer.cover;
        let rows = layer
            .color
            .chunks_exact(at.width.max(1))
            .zip(at.alpha.chunks_exact(at.width.max(1)));
        for (row, (colors, alphas)) in rows.enumerate() {
            let y = at.top + row as i64;
            if y < 0 || y >= self.height as i64 {
                continue;
            }
            for (col, (color, alpha)) in colors.iter().zip(alphas).enumerate() {
                let x = at.left + col as i64;
                if x < 0 || x >= self.width as i64 {
                    continue;
                }
                let i = (y as usize * self.width + x as usize) * 4;
                for (to, c) in self.data[i..i + 3].iter_mut().zip(color) {
                    let rest = u32::from(*to) * (255 - u32::from(*alpha)) / 255;
                    *to = (rest + u32::from(*c)).min(255) as u8;
                }
            }
        }
    }

    pub fn fill(&mut self, outline: &Outline, m: &Matrix, paint: &Paint) {
        if let Some(c) = self.cover(outline, m, None) {
            self.paint(&c, paint, m);
        }
    }

    /// Letters may lie over themselves.
    pub fn fill_text(&mut self, outline: &Outline, m: &Matrix, paint: &Paint) {
        let mut rest = outline.0.as_slice();
        while !rest.is_empty() {
            // A long text is drawn in portions that end between figures.
            let end = rest
                .iter()
                .enumerate()
                .skip(PORTION)
                .find(|(_, s)| matches!(s, Step::Move(..)))
                .map_or(rest.len(), |(i, _)| i);
            let (head, tail) = rest.split_at(end);
            let all;
            let portion = if tail.is_empty() && head.len() == outline.0.len() {
                outline
            } else {
                all = Outline(head.to_vec());
                &all
            };
            if let Some(c) = self.cover_by(portion, m, None, Rule::NonZero) {
                self.paint(&c, paint, m);
            }
            rest = tail;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrices_undo_themselves() {
        let m = Matrix::shift(3.0, 4.0)
            .then_inner(Matrix::turn(30.0, 5.0, 5.0))
            .then_inner(Matrix::scale(2.0, 3.0));
        let (x, y) = m.apply(7.0, -2.0);
        let (u, v) = m.inverse().unwrap().apply(x, y);
        assert!((u - 7.0).abs() < 1.0e-9 && (v + 2.0).abs() < 1.0e-9);
        assert!(Matrix::scale(0.0, 1.0).inverse().is_none());
    }

    #[test]
    fn arcs_end_where_they_should() {
        let mut o = Outline(vec![Step::Move(0.0, 10.0)]);
        o.arc(20.0, 10.0, 180.0, 90.0);
        let (x, y) = o.at();
        assert!((x - 20.0).abs() < 1.0e-9 && y.abs() < 1.0e-9, "{x} {y}");
        let mut o = Outline(vec![Step::Move(20.0, 0.0)]);
        o.arc(20.0, 10.0, 270.0, -90.0);
        let (x, y) = o.at();
        // A quarter at the end of the full turn goes the short way.
        let mut q = Outline(vec![Step::Move(0.0, 0.0)]);
        q.arc(5.0, 5.0, 270.0, 90.0);
        assert_eq!(q.0.len(), 2);
        assert!(x.abs() < 1.0e-9 && (y - 10.0).abs() < 1.0e-9, "{x} {y}");
    }

    #[test]
    fn paint_covers_what_is_inside() {
        let mut c = Canvas::new(20, 20);
        let m = Matrix::scale(2.0, 2.0);
        c.fill(
            &Outline::rect(1.0, 1.0, 5.0, 5.0),
            &m,
            &Paint::Solid([200, 0, 0, 255]),
        );
        let at = |x: usize, y: usize| c.data[(y * 20 + x) * 4];
        assert_eq!((at(0, 0), at(5, 5), at(15, 15)), (255, 200, 255));
        assert_eq!(c.data[(5 * 20 + 5) * 4 + 1], 0);
    }

    #[test]
    fn what_reaches_far_out_keeps_its_slope() {
        // A line from a corner that leaves the picture in the middle of its
        // right side, however far it goes on.
        for far in [1.0, 10.0, 1000.0, 1.0e6] {
            let mut c = Canvas::new(400, 200);
            let o = Outline(vec![
                Step::Move(0.0, 0.0),
                Step::Line(400.0 * far, 100.0 * far),
            ]);
            let pen = Pen {
                width: 4.0,
                dash: Vec::new(),
                cap: Cap::Butt,
                join: Join::Miter,
                ..Pen::default()
            };
            let cover = c.cover(&o, &Matrix::ONE, Some(&pen)).unwrap();
            c.paint(&cover, &Paint::Solid([0, 0, 0, 255]), &Matrix::ONE);
            let dark = |x: usize, y: usize| c.data[(y * 400 + x) * 4] < 60;
            assert!(dark(200, 50) && dark(396, 99) && !dark(200, 60), "{far}");
            // A circle so large that its edge is almost straight.
            let r = 1.0e4 * far;
            let mut c = Canvas::new(400, 200);
            let o = Outline::ellipse(200.0 - r, 100.0, 2.0 * r, 2.0 * r);
            c.fill(&o, &Matrix::ONE, &Paint::Solid([0, 0, 0, 255]));
            let dark = |x: usize, y: usize| c.data[(y * 400 + x) * 4] < 60;
            for x in [2, 200, 397] {
                assert!(!dark(x, 96) && dark(x, 104) && dark(x, 199), "{far} {x}");
            }
        }
    }

    #[test]
    fn layers_are_as_large_as_what_they_show() {
        let drawn = |ground: u8| {
            let mut c = Canvas::new(40, 30);
            c.data.fill(ground);
            let o = Outline::rect(10.0, 5.0, 8.0, 4.0);
            c.fill(&o, &Matrix::ONE, &Paint::Solid([200, 0, 0, 128]));
            c.data
        };
        let layer = Layer::between(&drawn(0), &drawn(255), 40).unwrap();
        let at = layer.cover();
        assert_eq!((at.left, at.top, at.width, at.height), (10, 5, 8, 4));
        // Laid on white it looks as if it had been drawn there.
        let mut c = Canvas::new(40, 30);
        c.lay(&layer);
        for (a, b) in c.data.iter().zip(drawn(255)) {
            assert!(a.abs_diff(b) <= 2 || b == 0, "{a} {b}");
        }
        // The mirror image begins below the line and the gap.
        let image = layer.mirrored(9.0, 2.0, 30, |_| 1.0).unwrap();
        let mut c = Canvas::new(40, 30);
        c.lay(&image);
        let red = |y: usize| c.data[(y * 40 + 12) * 4 + 1] < 200;
        assert_eq!(
            (0..30).filter(|y| red(*y)).collect::<Vec<_>>(),
            [11, 12, 13, 14]
        );
        // What lies beyond the picture is not drawn, and takes no room.
        assert!(layer.mirrored(9.0, 1.0e12, 30, |_| 1.0).is_none());
        assert!(layer.mirrored(f64::NAN, 0.0, 30, |_| 1.0).is_none());
        assert!(Layer::between(&[0; 16], &[255; 16], 2).is_none());
    }

    #[test]
    fn nothing_is_drawn_when_the_time_is_up() {
        let mut c = Canvas::new(10, 10);
        c.deadline = Some(Instant::now() - std::time::Duration::from_millis(5));
        c.fill(
            &Outline::rect(0.0, 0.0, 9.0, 9.0),
            &Matrix::ONE,
            &Paint::Solid([0; 4]),
        );
        assert!(c.late() && c.data.iter().all(|v| *v == 255));
    }

    #[test]
    fn wild_numbers_do_no_harm() {
        let mut c = Canvas::new(10, 10);
        for v in [f64::NAN, f64::INFINITY, 1.0e300, -1.0e300] {
            let o = Outline(vec![
                Step::Move(0.0, 0.0),
                Step::Line(v, v),
                Step::Line(v, 0.0),
            ]);
            c.fill(&o, &Matrix::ONE, &Paint::Solid([0, 0, 0, 255]));
            let pen = Pen {
                width: v,
                dash: vec![1.0, v],
                cap: Cap::Butt,
                join: Join::Miter,
                ..Pen::default()
            };
            if let Some(cover) = c.cover(&o, &Matrix::ONE, Some(&pen)) {
                c.paint(&cover, &Paint::Solid([0, 0, 0, 255]), &Matrix::ONE);
            }
        }
    }
}
