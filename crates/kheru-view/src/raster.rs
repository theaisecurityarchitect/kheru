//! Works out how much of each pixel an outline covers.
//!
//! Every side of the outline adds to the pixels it passes how much of them
//! lies to its right; summed up along each row this gives how often the
//! outline goes round a place. The time grows with the length of the sides
//! and with the size of the picture, whatever the outline looks like, and
//! drawing can be stopped in between.
//!
//! Where two figures of one outline that go round in opposite directions meet
//! within a pixel, the sum cannot tell them from a hole, and a fine line may
//! be seen between them.

use zeno::Fill;

use crate::canvas::{Outline, Step};

/// The most pixels of one cover. The largest slide has fewer, also with what
/// is drawn around it.
const MAX_DOTS: usize = 160_000_000;
/// How many of them are worked out at a time.
const BAND: usize = 8_000_000;
/// How far a curve may be from the straight pieces it is drawn as, in pixels.
const FINE: f64 = 0.04;
/// After so many rows passed it is looked whether there is time left.
const PORTION: usize = 100_000;

/// How much is covered, row by row, of a box that begins at the corner.
/// Nothing, if the time is up or the box is too large. The outline is
/// measured in pixels, and what lies outside of the box is not drawn.
pub fn fill(
    outline: &Outline,
    width: usize,
    height: usize,
    rule: Fill,
    late: &dyn Fn() -> bool,
) -> Option<Vec<u8>> {
    width.checked_mul(height).filter(|n| *n <= MAX_DOTS)?;
    in_bands(outline, (width, height), rule, late, BAND)
}

/// So many pixels at a time.
fn in_bands(
    outline: &Outline,
    (width, height): (usize, usize),
    rule: Fill,
    late: &dyn Fn() -> bool,
    size: usize,
) -> Option<Vec<u8>> {
    let rows = (size / (width + 2)).max(1);
    let mut out = Vec::with_capacity(width * height);
    for top in (0..height).step_by(rows) {
        band(
            outline,
            width,
            (top, rows.min(height - top)),
            rule,
            late,
            &mut out,
        )?;
    }
    Some(out)
}

/// The same for some of the rows: the first one and how many.
fn band(
    outline: &Outline,
    width: usize,
    (first, height): (usize, usize),
    rule: Fill,
    late: &dyn Fn() -> bool,
    out: &mut Vec<u8>,
) -> Option<()> {
    let mut sheet = Sheet {
        sums: vec![0.0; (width + 2) * height],
        width,
        first: first as f64,
        height,
        passed: 0,
        late,
        stopped: false,
    };
    let (mut begin, mut at) = ((0.0, 0.0), (0.0, 0.0));
    for step in &outline.0 {
        if sheet.stopped {
            return None;
        }
        match *step {
            Step::Move(x, y) => {
                // Every figure is closed when it is filled.
                sheet.line(at, begin);
                (begin, at) = ((x, y), (x, y));
            }
            Step::Line(x, y) => {
                sheet.line(at, (x, y));
                at = (x, y);
            }
            Step::Quad(a, b, x, y) => {
                let from = at;
                let bend = bend(from, (a, b), (x, y)) / 4.0;
                at = sheet.curve(at, bend, (x, y), |t| {
                    let r = 1.0 - t;
                    let on = |p: f64, q: f64, s: f64| r * r * p + 2.0 * r * t * q + t * t * s;
                    (on(from.0, a, x), on(from.1, b, y))
                });
            }
            Step::Cubic(a, b, c, d, x, y) => {
                let from = at;
                let (p, q) = (bend(from, (a, b), (c, d)), bend((a, b), (c, d), (x, y)));
                at = sheet.curve(at, p.max(q) * 0.75, (x, y), |t| {
                    let r = 1.0 - t;
                    let on = |p: f64, q: f64, s: f64, u: f64| {
                        r * r * r * p + 3.0 * r * r * t * q + 3.0 * r * t * t * s + t * t * t * u
                    };
                    (on(from.0, a, c, x), on(from.1, b, d, y))
                });
            }
            Step::Close => {
                sheet.line(at, begin);
                at = begin;
            }
        }
    }
    sheet.line(at, begin);
    if sheet.stopped {
        return None;
    }
    sheet.alpha(rule, out);
    Some(())
}

/// How far the middle of three points lies beside the other two.
fn bend(a: (f64, f64), b: (f64, f64), c: (f64, f64)) -> f64 {
    (a.0 - 2.0 * b.0 + c.0).hypot(a.1 - 2.0 * b.1 + c.1)
}

struct Sheet<'a> {
    /// What changes from pixel to pixel. Each row has two more, for what
    /// lies at its end.
    sums: Vec<f64>,
    width: usize,
    /// The row it begins with.
    first: f64,
    height: usize,
    passed: usize,
    late: &'a dyn Fn() -> bool,
    stopped: bool,
}

impl Sheet<'_> {
    fn curve(
        &mut self,
        from: (f64, f64),
        far: f64,
        to: (f64, f64),
        on: impl Fn(f64) -> (f64, f64),
    ) -> (f64, f64) {
        // The distance goes down with the square of the number of pieces.
        let pieces = (far / FINE).sqrt().ceil().clamp(1.0, 2000.0) as usize;
        let mut at = from;
        for i in 1..pieces {
            let next = on(i as f64 / pieces as f64);
            self.line(at, next);
            at = next;
        }
        self.line(at, to);
        to
    }

    fn line(&mut self, from: (f64, f64), to: (f64, f64)) {
        if from.1 == to.1 || self.stopped {
            return;
        }
        let (from, to) = ((from.0, from.1 - self.first), (to.0, to.1 - self.first));
        let sign = if from.1 < to.1 { 1.0 } else { -1.0 };
        let (a, b) = if from.1 < to.1 {
            (from, to)
        } else {
            (to, from)
        };
        let slope = (b.0 - a.0) / (b.1 - a.1);
        let most = self.height as f64;
        let (top, end) = (a.1.max(0.0), b.1.min(most));
        // Numbers that are none end here too.
        if !(top < end && slope.is_finite()) {
            return;
        }
        let (first, last) = (top as usize, (end.ceil() as usize).min(self.height));
        self.passed += last - first + 1;
        if self.passed >= PORTION {
            self.passed = 0;
            self.stopped = (self.late)();
        }
        for row in first..last {
            let y0 = top.max(row as f64);
            let y1 = end.min(row as f64 + 1.0);
            let at = |y: f64| {
                let x = if y >= b.1 {
                    b.0
                } else {
                    a.0 + (y - a.1) * slope
                };
                // Beyond the sides only the height counts.
                x.clamp(0.0, self.width as f64)
            };
            let (x0, x1) = (at(y0), at(y1));
            let high = (y1 - y0) * sign;
            let (l, r) = (x0.min(x1), x0.max(x1));
            let begin = row * (self.width + 2);
            let sums = &mut self.sums[begin..begin + self.width + 2];
            let left = l as usize;
            let right = (r.ceil() as usize).max(left + 1);
            self.passed += (right - left) / 16;
            if right == left + 1 {
                // All in one pixel: what lies to the right of its middle.
                let share = (l + r) / 2.0 - left as f64;
                sums[left] += high * (1.0 - share);
                sums[left + 1] += high * share;
                continue;
            }
            // How much of the pixels up to a place is covered: nothing
            // before the line, all behind it, and a triangle between.
            let by = high / (r - l);
            let until = |x: f64| {
                let x = x.clamp(l, r) - l;
                by * x * x / 2.0
            };
            let (mut sum, mut before) = (0.0, 0.0);
            for (i, to) in sums[left..=right].iter_mut().enumerate() {
                let edge = (left + i + 1) as f64;
                let over = (edge - r).max(0.0) * high;
                let next = until(edge) + over;
                let covered = next - sum;
                *to += covered - before;
                (sum, before) = (next, covered);
            }
        }
    }

    fn alpha(&self, rule: Fill, out: &mut Vec<u8>) {
        for row in self.sums.chunks_exact(self.width + 2) {
            let mut sum = 0.0f64;
            out.extend(row[..self.width].iter().map(|v| {
                sum += v;
                let times = sum.abs();
                let share = match rule {
                    Fill::NonZero => times.min(1.0),
                    Fill::EvenOdd => {
                        let rest = times % 2.0;
                        if rest > 1.0 { 2.0 - rest } else { rest }
                    }
                };
                (share * 255.0).round() as u8
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(o: &Outline, w: usize, h: usize, rule: Fill) -> Vec<u8> {
        fill(o, w, h, rule, &|| false).unwrap()
    }

    #[test]
    fn each_pixel_is_covered_as_much_as_it_lies_inside() {
        let o = Outline::rect(0.5, 0.25, 2.0, 1.5);
        let row = |share: f64| [0.5, 1.0, 0.5].map(|v| (v * share * 255.0).round() as u8);
        assert_eq!(
            drawn(&o, 3, 2, Fill::NonZero),
            [row(0.75), row(0.75)].concat()
        );
        // A triangle: half of the pixels on its long side.
        let o = Outline::polygon(&[(0.0, 0.0), (4.0, 4.0), (0.0, 4.0)]);
        let d = drawn(&o, 4, 4, Fill::EvenOdd);
        for (i, v) in d.iter().enumerate() {
            let (x, y) = (i % 4, i / 4);
            let want = [0, 128, 255][if x > y {
                0
            } else if x == y {
                1
            } else {
                2
            }];
            assert!(v.abs_diff(want) <= 1, "{x} {y} {v}");
        }
        // A flat one passes many pixels of a row.
        let o = Outline::polygon(&[(0.0, 0.0), (8.0, 1.0), (0.0, 1.0)]);
        let d = drawn(&o, 8, 1, Fill::NonZero);
        for (x, v) in d.iter().enumerate() {
            let want = (1.0 - (x as f64 + 0.5) / 8.0) * 255.0;
            assert!((f64::from(*v) - want).abs() < 1.0, "{x} {v} {want}");
        }
    }

    #[test]
    fn bands_leave_no_seams() {
        let mut o = Outline::polygon(&[(-3.0, 1.3), (31.7, 8.9), (12.2, 39.6), (5.5, -4.0)]);
        o.0.extend(Outline::rect(6.3, 4.2, 9.9, 21.1).0);
        for rule in [Fill::NonZero, Fill::EvenOdd] {
            let whole = drawn(&o, 30, 37, rule);
            assert!(whole.iter().any(|v| *v > 0 && *v < 255));
            for size in [1, 64, 200, 900] {
                let some = in_bands(&o, (30, 37), rule, &|| false, size).unwrap();
                assert!(some.len() == whole.len());
                assert!(some.iter().zip(&whole).all(|(a, b)| a.abs_diff(*b) <= 1));
            }
        }
    }

    #[test]
    fn the_rules_and_the_sides_hold() {
        let mut o = Outline::rect(1.0, 1.0, 8.0, 8.0);
        o.0.extend(Outline::rect(3.0, 3.0, 4.0, 4.0).0);
        let at = |d: &[u8], x: usize, y: usize| d[y * 10 + x];
        let (a, b) = (
            drawn(&o, 10, 10, Fill::NonZero),
            drawn(&o, 10, 10, Fill::EvenOdd),
        );
        assert_eq!((at(&a, 5, 5), at(&b, 5, 5)), (255, 0));
        assert_eq!((at(&a, 1, 1), at(&b, 1, 1), at(&b, 0, 5)), (255, 255, 0));
        // What begins left of it or above, or goes on, is as it would be.
        let all = drawn(
            &Outline::rect(-50.0, -9.0, 99.0, 99.0),
            10,
            10,
            Fill::NonZero,
        );
        assert!(all.iter().all(|v| *v == 255));
        let none = drawn(&Outline::rect(20.0, 0.0, 9.0, 9.0), 10, 10, Fill::NonZero);
        assert!(none.iter().all(|v| *v == 0));
    }

    #[test]
    fn circles_have_their_size_and_time_is_kept() {
        let o = Outline::ellipse(1.0, 1.0, 98.0, 98.0);
        let sum: u64 = drawn(&o, 100, 100, Fill::NonZero)
            .iter()
            .map(|v| u64::from(*v))
            .sum();
        let want = std::f64::consts::PI * 49.0 * 49.0;
        assert!((sum as f64 / 255.0 - want).abs() < want * 1.0e-3);
        let long = Outline(
            (0..200_000)
                .map(|i| Step::Line(f64::from(i % 97), f64::from(i % 2) * 99.0))
                .collect(),
        );
        assert!(fill(&long, 100, 100, Fill::NonZero, &|| true).is_none());
        assert!(fill(&o, 1 << 20, 1 << 20, Fill::NonZero, &|| false).is_none());
    }
}
