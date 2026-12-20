//! What lies inside an outline that crosses itself.
//!
//! PowerPoint knows one rule: what an outline goes around twice is open
//! again. SVG and most drawing programs fill it, as long as the turns do not
//! cancel each other. For that rule the edge of all that is filled is
//! worked out here; PowerPoint fills that, whichever way it counts.

use std::collections::BTreeMap;

use crate::curve::{PathItem, Point};

/// The most straight pieces an outline is looked at with.
const MOST: usize = 2500;
/// The most pieces they may cut each other into.
const MOST_CUT: usize = 3 * MOST;
/// What all outlines of a deck may cost together: the work grows with the
/// square of the pieces.
pub(crate) const WORK: usize = 16 * MOST * MOST;
/// Places per side of the outline: what is nearer than one is the same.
const GRID: f64 = 4.0e6;

type Spot = (i64, i64);

/// What came out.
#[derive(Debug, PartialEq)]
pub(crate) enum Filled {
    /// Both rules fill the same.
    Same,
    /// The edge of what is filled, as closed outlines with straight sides.
    Edge(Vec<PathItem>),
    /// The outline has too many pieces to be looked at.
    TooMuch,
}

/// The straight pieces of an outline, every part of it closed, on the grid.
fn pieces(items: &[PathItem], to: &dyn Fn(Point) -> Spot) -> Option<Vec<(Spot, Spot)>> {
    const STEPS: u32 = 24;
    let mut out: Vec<(Spot, Spot)> = Vec::new();
    let (mut start, mut last) = (Point::ZERO, Point::ZERO);
    let add = |a: Point, b: Point, out: &mut Vec<(Spot, Spot)>| {
        let (a, b) = (to(a), to(b));
        if a != b {
            out.push((a, b));
        }
        out.len() <= MOST
    };
    for item in items {
        let fits = match *item {
            PathItem::Move(p) => {
                let fits = add(last, start, &mut out);
                (start, last) = (p, p);
                fits
            }
            PathItem::Line(p) => {
                let fits = add(last, p, &mut out);
                last = p;
                fits
            }
            PathItem::Cubic(a, b, p) => {
                let mut fits = true;
                let mut from = last;
                for i in 1..=STEPS {
                    let t = f64::from(i) / f64::from(STEPS);
                    let u = 1.0 - t;
                    let (q, r, s, v) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                    let next = Point::new(
                        q * last.x + r * a.x + s * b.x + v * p.x,
                        q * last.y + r * a.y + s * b.y + v * p.y,
                    );
                    fits &= add(from, next, &mut out);
                    from = next;
                }
                last = p;
                fits
            }
            PathItem::Close => {
                let fits = add(last, start, &mut out);
                last = start;
                fits
            }
        };
        if !fits {
            return None;
        }
    }
    add(last, start, &mut out).then_some(out)
}

fn cross(o: Spot, a: Spot, b: Spot) -> i128 {
    let d = |p: Spot| (i128::from(p.0 - o.0), i128::from(p.1 - o.1));
    let (a, b) = (d(a), d(b));
    a.0 * b.1 - a.1 * b.0
}

fn within(p: Spot, (a, b): (Spot, Spot)) -> bool {
    p.0 >= a.0.min(b.0) && p.0 <= a.0.max(b.0) && p.1 >= a.1.min(b.1) && p.1 <= a.1.max(b.1)
}

/// Where two pieces meet besides at a point they share.
fn meet(s: (Spot, Spot), t: (Spot, Spot), cut: &mut dyn FnMut(bool, Spot)) {
    let apart =
        |a0: i64, a1: i64, b0: i64, b1: i64| a0.max(a1) < b0.min(b1) || b0.max(b1) < a0.min(a1);
    if apart(s.0.0, s.1.0, t.0.0, t.1.0) || apart(s.0.1, s.1.1, t.0.1, t.1.1) {
        return;
    }
    let (c, d) = (cross(t.0, t.1, s.0), cross(t.0, t.1, s.1));
    let (a, b) = (cross(s.0, s.1, t.0), cross(s.0, s.1, t.1));
    // An end that lies on the other piece.
    for (on, p, whole) in [(a, t.0, s), (b, t.1, s)] {
        if on == 0 && within(p, whole) {
            cut(true, p);
        }
    }
    for (on, p, whole) in [(c, s.0, t), (d, s.1, t)] {
        if on == 0 && within(p, whole) {
            cut(false, p);
        }
    }
    if (c > 0) != (d > 0) && (a > 0) != (b > 0) && [a, b, c, d].iter().all(|v| *v != 0) {
        let share = c as f64 / (c - d) as f64;
        let p = (
            s.0.0 + ((s.1.0 - s.0.0) as f64 * share).round() as i64,
            s.0.1 + ((s.1.1 - s.0.1) as f64 * share).round() as i64,
        );
        cut(true, p);
        cut(false, p);
    }
}

/// How often the outline goes around a point, which lies on no piece.
fn turns(pieces: &[(Spot, Spot)], (x, y): (f64, f64)) -> i32 {
    let mut n = 0;
    for (a, b) in pieces {
        let (ay, by) = (a.1 as f64, b.1 as f64);
        if (ay > y) != (by > y) {
            let at = a.0 as f64 + (y - ay) / (by - ay) * (b.0 - a.0) as f64;
            if at > x {
                n += if by > ay { 1 } else { -1 };
            }
        }
    }
    n
}

/// Finds the edge of everything an outline goes around, unless PowerPoint
/// fills that by itself.
pub(crate) fn fill(items: &[PathItem], left: &mut usize) -> Filled {
    let Some((min, max)) = crate::curve::bounds(items) else {
        return Filled::Same;
    };
    let by = GRID / (max.x - min.x).max(max.y - min.y).max(1.0e-9);
    let to = |p: Point| {
        (
            ((p.x - min.x) * by).round() as i64,
            ((p.y - min.y) * by).round() as i64,
        )
    };
    let Some(all) = pieces(items, &to) else {
        return Filled::TooMuch;
    };
    let Some(rest) = left.checked_sub(all.len() * all.len()) else {
        return Filled::TooMuch;
    };
    *left = rest;
    // Cut where they meet, so that no piece crosses another.
    let mut cuts: Vec<Vec<Spot>> = vec![Vec::new(); all.len()];
    let mut count = 0;
    for i in 0..all.len() {
        for j in i + 1..all.len() {
            meet(all[i], all[j], &mut |first, p| {
                cuts[if first { i } else { j }].push(p);
                count += 1;
            });
        }
        if count > MOST_CUT {
            return Filled::TooMuch;
        }
    }
    // The edges that have the filled on one side only, with it on the left.
    let mut edges: BTreeMap<Spot, Vec<Spot>> = BTreeMap::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut twice = false;
    for (&(a, b), cuts) in all.iter().zip(&mut cuts) {
        let far = |p: &Spot| (p.0 - a.0).abs() + (p.1 - a.1).abs();
        cuts.extend([a, b]);
        cuts.sort_by_key(far);
        cuts.dedup();
        for pair in cuts.windows(2) {
            let (p, q) = (pair[0], pair[1]);
            if !seen.insert((p.min(q), p.max(q))) {
                continue;
            }
            let (dx, dy) = ((q.0 - p.0) as f64, (q.1 - p.1) as f64);
            let long = dx.hypot(dy);
            let (mx, my) = ((p.0 + q.0) as f64 / 2.0, (p.1 + q.1) as f64 / 2.0);
            // Not quite a place of the grid, so that it lies on no piece.
            let off = 0.31;
            let (nx, ny) = (dy / long * off, -dx / long * off);
            let left = turns(&all, (mx + nx, my + ny));
            let right = turns(&all, (mx - nx, my - ny));
            twice |= [left, right].iter().any(|n| *n != 0 && n % 2 == 0);
            match (left != 0, right != 0) {
                (true, false) => edges.entry(p).or_default().push(q),
                (false, true) => edges.entry(q).or_default().push(p),
                _ => {}
            }
        }
    }
    if !twice {
        return Filled::Same;
    }
    // Every edge leads to another one, and the last back to the first.
    let back = |p: Spot| Point::new(p.0 as f64 / by + min.x, p.1 as f64 / by + min.y);
    let mut out = Vec::new();
    while let Some((&first, _)) = edges.iter().find(|(_, to)| !to.is_empty()) {
        out.push(PathItem::Move(back(first)));
        let mut at = first;
        while let Some(next) = edges.get_mut(&at).and_then(Vec::pop) {
            if next == first {
                break;
            }
            out.push(PathItem::Line(back(next)));
            at = next;
        }
        out.push(PathItem::Close);
        edges.retain(|_, to| !to.is_empty());
    }
    Filled::Edge(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill(items: &[PathItem]) -> Filled {
        super::fill(items, &mut WORK.clone())
    }

    fn closed(points: &[(f64, f64)]) -> Vec<PathItem> {
        let mut out: Vec<PathItem> = points
            .iter()
            .map(|(x, y)| PathItem::Line(Point::new(*x, *y)))
            .collect();
        if let PathItem::Line(p) = out[0] {
            out[0] = PathItem::Move(p);
        }
        out.push(PathItem::Close);
        out
    }

    /// The area of an outline whose parts do not overlap, holes taken off.
    fn area(items: &[PathItem]) -> f64 {
        let mut sum = 0.0;
        let (mut start, mut last) = (Point::ZERO, Point::ZERO);
        for item in items {
            let next = match *item {
                PathItem::Move(p) => {
                    (start, last) = (p, p);
                    continue;
                }
                PathItem::Line(p) | PathItem::Cubic(_, _, p) => p,
                PathItem::Close => start,
            };
            sum += (last.x * next.y - next.x * last.y) / 2.0;
            last = next;
        }
        sum.abs()
    }

    const OUTER: [(f64, f64); 4] = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];

    #[test]
    fn what_is_gone_around_twice_is_filled() {
        // A square in a square, both the same way round.
        let mut same = closed(&OUTER);
        same.extend(closed(&[(3.0, 3.0), (7.0, 3.0), (7.0, 7.0), (3.0, 7.0)]));
        let Filled::Edge(edge) = fill(&same) else {
            panic!()
        };
        assert!((area(&edge) - 100.0).abs() < 0.01);
        assert_eq!(edge.iter().filter(|i| **i == PathItem::Close).count(), 1);
        // The other way round it is a hole, as PowerPoint has it.
        let mut other = closed(&OUTER);
        other.extend(closed(&[(3.0, 3.0), (3.0, 7.0), (7.0, 7.0), (7.0, 3.0)]));
        assert_eq!(fill(&other), Filled::Same);
        assert_eq!(fill(&closed(&OUTER)), Filled::Same);
        // A figure of eight is filled whole by both.
        let eight = closed(&[(0.0, 0.0), (10.0, 10.0), (10.0, 0.0), (0.0, 10.0)]);
        assert_eq!(fill(&eight), Filled::Same);
    }

    fn star() -> Vec<(f64, f64)> {
        (0..5)
            .map(|i| {
                let t = f64::from(i) * 144.0_f64.to_radians();
                (t.sin(), -t.cos())
            })
            .collect()
    }

    #[test]
    fn a_star_drawn_in_one_line_has_no_hole() {
        let Filled::Edge(edge) = fill(&closed(&star())) else {
            panic!()
        };
        // Ten corners, and the area of a star with its middle.
        assert_eq!(edge.len(), 11, "{edge:?}");
        assert!((area(&edge) - 1.12257).abs() < 0.001, "{}", area(&edge));
    }

    #[test]
    fn sides_that_lie_on_each_other_do_no_harm() {
        let mut two = closed(&OUTER);
        two.extend(closed(&[
            (5.0, 0.0),
            (15.0, 0.0),
            (15.0, 10.0),
            (5.0, 10.0),
        ]));
        let Filled::Edge(edge) = fill(&two) else {
            panic!()
        };
        assert!((area(&edge) - 150.0).abs() < 0.01, "{}", area(&edge));
        // The same twice.
        let mut twice = closed(&OUTER);
        twice.extend(closed(&OUTER));
        let Filled::Edge(edge) = fill(&twice) else {
            panic!()
        };
        assert!((area(&edge) - 100.0).abs() < 0.01);
    }

    #[test]
    fn too_much_is_told_and_takes_no_time() {
        let many: Vec<(f64, f64)> = (0..2400)
            .map(|i| (f64::from(i * 7919 % 1000), f64::from(i * 104_729 % 997)))
            .collect();
        let start = std::time::Instant::now();
        assert_eq!(fill(&closed(&many)), Filled::TooMuch);
        let long: Vec<(f64, f64)> = (0..5000)
            .map(|i| (f64::from(i), f64::from(i % 2)))
            .collect();
        assert_eq!(fill(&closed(&long)), Filled::TooMuch);
        assert!(start.elapsed().as_secs() < 5);
    }

    #[test]
    fn all_outlines_together_have_a_limit() {
        let mut left = 10 * 25;
        for _ in 0..10 {
            assert_eq!(
                super::fill(&closed(&star()), &mut left),
                fill(&closed(&star()))
            );
        }
        assert_eq!(super::fill(&closed(&star()), &mut left), Filled::TooMuch);
    }
}
