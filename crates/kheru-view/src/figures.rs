//! The outlines of the preset shapes that consist of more than one simple
//! outline: buttons, callouts with lines, bent arrows, ribbons, scrolls and
//! gears. How they look was measured in PowerPoint.

use std::f64::consts::FRAC_PI_4;

use crate::canvas::{Matrix, Outline};
use crate::preset::{Frame, Part, Shade};

/// A step of a path: arcs go on from where the path is, with the radii, the
/// angle they start at and how far they go, clockwise in degrees.
#[derive(Clone, Copy)]
enum At {
    M(f64, f64),
    L(f64, f64),
    Q(f64, f64, f64, f64),
    A(f64, f64, f64, f64),
    Z,
}
use At::{A, L, M, Q, Z};

fn draw(steps: &[At]) -> Outline {
    use crate::canvas::Step;
    let mut o = Outline::default();
    let mut at = (0.0, 0.0);
    for s in steps {
        match *s {
            M(x, y) => {
                o.0.push(Step::Move(x, y));
                at = (x, y);
            }
            L(x, y) => {
                o.0.push(Step::Line(x, y));
                at = (x, y);
            }
            Q(a, b, x, y) => {
                o.0.push(Step::Quad(a, b, x, y));
                at = (x, y);
            }
            A(rx, ry, start, swing) => {
                at = o.arc_from(at, rx.max(0.0), ry.max(0.0), start, swing);
            }
            Z => o.0.push(Step::Close),
        }
    }
    o
}

fn part(outline: Outline, shade: Shade) -> Part {
    Part {
        outline,
        fill: true,
        stroke: true,
        shade,
    }
}

fn plain(steps: &[At]) -> Part {
    part(draw(steps), Shade::None)
}

fn shaded(shade: Shade, steps: &[At]) -> Part {
    part(draw(steps), shade)
}

fn lines(steps: &[At]) -> Part {
    Part {
        fill: false,
        ..plain(steps)
    }
}

fn unlined(steps: &[At]) -> Part {
    Part {
        stroke: false,
        ..plain(steps)
    }
}

fn polygon(points: &[(f64, f64)]) -> Part {
    part(Outline::polygon(points), Shade::None)
}

/// The same parts, mirrored or turned about.
fn moved(mut parts: Vec<Part>, m: Matrix) -> Vec<Part> {
    for p in &mut parts {
        p.outline = p.outline.moved(&m);
    }
    parts
}

/// Upside down in a frame of this height.
fn upside_down(h: f64) -> Matrix {
    Matrix([1.0, 0.0, 0.0, -1.0, 0.0, h])
}

/// Right to left in a frame of this width.
fn mirrored(w: f64) -> Matrix {
    Matrix([-1.0, 0.0, 0.0, 1.0, w, 0.0])
}

/// What lay along lies down, and the other way round.
const SWAPPED: Matrix = Matrix([0.0, 1.0, 1.0, 0.0, 0.0, 0.0]);

/// The parts of a shape in its frame, or nothing if it is not known here.
pub fn parts(name: &str, f: &Frame) -> Option<Vec<Part>> {
    let (w, h) = (f.w, f.h);
    let ss = w.min(h);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let turned = Frame {
        w: h,
        h: w,
        adjust: f.adjust,
    };
    // Along a side, `share` of the shorter one; never more than there is.
    let whole = |v: f64| v.clamp(0.0, 1.0);
    let half = |v: f64| v.clamp(0.0, 0.5);
    Some(match name {
        _ if name.contains("allout") && name.ends_with(['1', '2', '3']) => callout(name, f),
        _ if name.starts_with("actionButton") => return button(name, f),
        _ if name.ends_with("ArrowCallout") => arrow_box(name, f),
        "chartPlus" | "chartStar" | "chartX" => {
            let mut cross = Vec::new();
            if name != "chartX" {
                cross.extend([M(cx, 0.0), L(cx, h)]);
            }
            if name == "chartPlus" {
                cross.extend([M(0.0, cy), L(w, cy)]);
            } else {
                cross.extend([M(0.0, 0.0), L(w, h), M(w, 0.0), L(0.0, h)]);
            }
            vec![
                unlined(&[M(0.0, 0.0), L(w, 0.0), L(w, h), L(0.0, h), Z]),
                lines(&cross),
            ]
        }
        "cornerTabs" | "plaqueTabs" | "squareTabs" => {
            let d = (w.hypot(h) / 20.0).min(ss / 2.0);
            let mut out = Vec::new();
            for (x, y, sx, sy, turn) in [
                (0.0, 0.0, 1.0, 1.0, 0.0),
                (w, 0.0, -1.0, 1.0, 90.0),
                (w, h, -1.0, -1.0, 180.0),
                (0.0, h, 1.0, -1.0, 270.0),
            ] {
                let (a, b) = (x + sx * d, y + sy * d);
                out.push(match name {
                    "cornerTabs" => polygon(&[(x, y), (a, y), (x, b)]),
                    "squareTabs" => polygon(&[(x, y), (a, y), (a, b), (x, b)]),
                    _ => {
                        // Each begins where its quarter of a circle does.
                        let begin = if sx == sy { (a, y) } else { (x, b) };
                        let begin = if sx < 0.0 && sy < 0.0 { (a, y) } else { begin };
                        plain(&[M(x, y), L(begin.0, begin.1), A(d, d, turn, 90.0), Z])
                    }
                });
            }
            out
        }
        "pieWedge" => vec![plain(&[M(0.0, h), A(w, h, 180.0, 90.0), L(w, h), Z])],
        "nonIsoscelesTrapezoid" => {
            let a = (ss * f.adj("adj1", 25_000.0).max(0.0)).min(w);
            let b = (w - ss * f.adj("adj2", 25_000.0).max(0.0)).max(a);
            vec![polygon(&[(a, 0.0), (b, 0.0), (w, h), (0.0, h)])]
        }
        "bentArrow" => {
            let aw = ss * half(f.adj("adj2", 25_000.0));
            let th = (ss * f.adj("adj1", 25_000.0).max(0.0)).min(2.0 * aw);
            let head = w - ss * half(f.adj("adj3", 25_000.0));
            let top = aw - th / 2.0;
            let room = head.min(h - top).max(0.0);
            let bend = (ss * f.adj("adj4", 43_750.0).max(0.0)).min(room);
            let inner = (bend - th).max(0.0);
            vec![plain(&[
                M(0.0, h),
                L(0.0, top + bend),
                A(bend, bend, 180.0, 90.0),
                L(head, top),
                L(head, 0.0),
                L(w, aw),
                L(head, 2.0 * aw),
                L(head, top + th),
                L(th + inner, top + th),
                A(inner, inner, 270.0, -90.0),
                L(th, h),
                Z,
            ])]
        }
        "bentUpArrow" => {
            let th = ss * half(f.adj("adj1", 25_000.0));
            let aw = ss * half(f.adj("adj2", 25_000.0));
            let head = ss * half(f.adj("adj3", 25_000.0));
            let x = w - aw;
            vec![polygon(&[
                (0.0, h - th),
                (x - th / 2.0, h - th),
                (x - th / 2.0, head),
                (x - aw, head),
                (x, 0.0),
                (w, head),
                (x + th / 2.0, head),
                (x + th / 2.0, h),
                (0.0, h),
            ])]
        }
        "uturnArrow" => {
            let aw = ss * f.adj("adj2", 25_000.0).clamp(0.0, 0.25);
            let th = (ss * f.adj("adj1", 25_000.0).max(0.0)).min(2.0 * aw);
            let long = ss * half(f.adj("adj3", 25_000.0));
            let tip = h * f.adj("adj5", 75_000.0).clamp(0.0, 1.0);
            let tip = tip.max(long);
            let y = tip - long;
            // The right edge of the shaft that leads down.
            let right = w - (aw - th / 2.0);
            let room = (right / 2.0).min(y).max(0.0);
            let bend = (ss * f.adj("adj4", 43_750.0).max(0.0)).min(room);
            let inner = (bend - th).max(0.0);
            vec![plain(&[
                M(0.0, h),
                L(0.0, bend),
                A(bend, bend, 180.0, 90.0),
                L(right - bend, 0.0),
                A(bend, bend, 270.0, 90.0),
                L(right, y),
                L(w, y),
                L(w - aw, tip),
                L(w - 2.0 * aw, y),
                L(right - th, y),
                L(right - th, th + inner),
                A(inner, inner, 0.0, -90.0),
                L(th + inner, th),
                A(inner, inner, 270.0, -90.0),
                L(th, h),
                Z,
            ])]
        }
        "leftUpArrow" => {
            let aw = ss * half(f.adj("adj2", 25_000.0));
            let t = (ss * f.adj("adj1", 25_000.0).max(0.0)).min(2.0 * aw) / 2.0;
            let long = (ss * f.adj("adj3", 25_000.0).max(0.0)).min(ss - 2.0 * aw);
            let (x, y) = (w - aw, h - aw);
            vec![polygon(&[
                (0.0, y),
                (long, y - aw),
                (long, y - t),
                (x - t, y - t),
                (x - t, long),
                (x - aw, long),
                (x, 0.0),
                (w, long),
                (x + t, long),
                (x + t, y + t),
                (long, y + t),
                (long, h),
            ])]
        }
        "leftRightUpArrow" => {
            let aw = ss * half(f.adj("adj2", 25_000.0));
            let t = (ss * f.adj("adj1", 25_000.0).max(0.0)).min(2.0 * aw) / 2.0;
            let long = (ss * f.adj("adj3", 25_000.0).max(0.0)).min((ss - 2.0 * aw) / 2.0);
            let y = h - aw;
            vec![polygon(&[
                (0.0, y),
                (long, y - aw),
                (long, y - t),
                (cx - t, y - t),
                (cx - t, long),
                (cx - aw, long),
                (cx, 0.0),
                (cx + aw, long),
                (cx + t, long),
                (cx + t, y - t),
                (w - long, y - t),
                (w - long, y - aw),
                (w, y),
                (w - long, h),
                (w - long, y + t),
                (long, y + t),
                (long, h),
            ])]
        }
        "quadArrow" => {
            let aw = ss * half(f.adj("adj2", 22_500.0));
            let t = (ss * f.adj("adj1", 22_500.0).max(0.0)).min(2.0 * aw) / 2.0;
            let long = (ss * f.adj("adj3", 22_500.0).max(0.0)).min(ss / 2.0 - aw);
            vec![four_arrows(w, h, t, aw, long, None)]
        }
        "stripedRightArrow" => {
            let t = cy * whole(f.adj("adj1", 50_000.0));
            let x = (w - ss * f.adj("adj2", 50_000.0).max(0.0)).max(ss * 5.0 / 32.0);
            let (a, b) = (cy - t, cy + t);
            let bar = |x0: f64, x1: f64| [(x0, a), (x1, a), (x1, b), (x0, b)];
            let mut o = Outline::polygon(&bar(0.0, ss / 32.0));
            o.figure(&bar(ss / 16.0, ss / 8.0));
            o.figure(&[
                (ss * 5.0 / 32.0, a),
                (x, a),
                (x, 0.0),
                (w, cy),
                (x, h),
                (x, b),
                (ss * 5.0 / 32.0, b),
            ]);
            vec![part(o, Shade::None)]
        }
        "swooshArrow" => {
            let thick = h * f.adj("adj1", 25_000.0).clamp(0.01, 0.75);
            let x = w - (ss * f.adj("adj2", 16_667.0).max(0.0)).min(w * 0.7);
            let y = ss / 8.0;
            // The head leans a fourteenth of a quarter turn.
            let lean = (90.0_f64 / 14.0).to_radians().tan();
            let end = (x + thick * lean, y + thick);
            let low = (end.0 + y * lean, end.1 + y);
            vec![plain(&[
                M(0.0, h),
                Q(w / 6.0, h / 3.0, x, y),
                L(x - y * lean, 0.0),
                L(w, low.1 / 2.0 - h / 20.0),
                L(low.0, low.1),
                L(end.0, end.1),
                Q(w / 4.0, end.1 + ss / 12.0, 0.0, h),
                Z,
            ])]
        }
        "circularArrow" | "leftCircularArrow" | "leftRightCircularArrow" => round_arrow(name, f),
        "curvedDownArrow" => curved_arrow(f),
        "curvedUpArrow" => moved(curved_arrow(f), upside_down(h)),
        "curvedRightArrow" => moved(curved_arrow(&turned), SWAPPED),
        "curvedLeftArrow" => moved(curved_arrow(&turned), mirrored(w).then_inner(SWAPPED)),
        "ribbon" => ribbon(f),
        "ribbon2" => moved(ribbon(f), upside_down(h)),
        "ellipseRibbon" => curved_ribbon(f),
        "ellipseRibbon2" => moved(curved_ribbon(f), upside_down(h)),
        "leftRightRibbon" => two_way_ribbon(f),
        "verticalScroll" => scroll(f),
        "horizontalScroll" => moved(scroll(&turned), SWAPPED),
        "gear6" => vec![part(
            gear(
                f,
                &[-90.0, -30.0, 30.0, 90.0, 150.0, 210.0],
                (15_000.0, 3526.0),
            ),
            Shade::None,
        )],
        "gear9" => {
            let at: Vec<f64> = (0..9).map(|i| f64::from(i) * 40.0 - 90.0).collect();
            vec![part(gear(f, &at, (10_000.0, 1763.0)), Shade::None)]
        }
        "funnel" => {
            let d = ss / 20.0;
            // Where a line touches both ellipses, the wide one above and the
            // narrow one below.
            let sin: f64 = 0.75 / 2.75;
            let cos = (1.0 - sin * sin).sqrt();
            let turn = |rx: f64, ry: f64| (ry * sin).atan2(rx * cos).to_degrees();
            let (big, small) = (turn(cx, h / 4.0), turn(w / 8.0, h / 16.0));
            let mut o = draw(&[
                M(cx - cx * cos, h / 4.0 * (1.0 + sin)),
                A(cx, h / 4.0, 180.0 - big, 180.0 + 2.0 * big),
                L(cx + w / 8.0 * cos, h * 15.0 / 16.0 + h / 16.0 * sin),
                A(w / 8.0, h / 16.0, small, 180.0 - 2.0 * small),
                Z,
            ]);
            o.add_ellipse(d, d, (w - 2.0 * d).max(0.0), (h / 2.0 - 2.0 * d).max(0.0));
            vec![part(o, Shade::None)]
        }
        "flowChartMagneticDrum" => vec![
            plain(&[
                M(w / 6.0, 0.0),
                L(w * 5.0 / 6.0, 0.0),
                A(w / 6.0, cy, 270.0, 180.0),
                L(w / 6.0, h),
                A(w / 6.0, cy, 90.0, 180.0),
                Z,
            ]),
            lines(&[M(w * 5.0 / 6.0, h), A(w / 6.0, cy, 90.0, 180.0)]),
        ],
        "flowChartMagneticTape" => {
            let end = h.atan2(w).to_degrees();
            vec![plain(&[
                M(cx, h),
                A(cx, cy, 90.0, 270.0 + end),
                L(w, cy + cy * std::f64::consts::FRAC_1_SQRT_2),
                L(w, h),
                Z,
            ])]
        }
        "flowChartMultidocument" => {
            let (x, y) = (w / 21_600.0, h / 21_600.0);
            let sheet = |a: f64, b: f64, c: f64, d: f64| {
                polygon(&[
                    (a * x, b * y),
                    (c * x, b * y),
                    (c * x, d * y),
                    (a * x, d * y),
                ])
            };
            vec![
                sheet(2972.0, 0.0, 21_600.0, 14_392.0),
                sheet(1532.0, 1815.0, 20_000.0, 16_252.0),
                part(
                    Outline(vec![
                        crate::canvas::Step::Move(0.0, 3675.0 * y),
                        crate::canvas::Step::Line(18_595.0 * x, 3675.0 * y),
                        crate::canvas::Step::Line(18_595.0 * x, 18_022.0 * y),
                        crate::canvas::Step::Cubic(
                            9298.0 * x,
                            18_022.0 * y,
                            9298.0 * x,
                            23_542.0 * y,
                            0.0,
                            20_782.0 * y,
                        ),
                        crate::canvas::Step::Close,
                    ]),
                    Shade::None,
                ),
            ]
        }
        "flowChartOfflineStorage" => vec![
            polygon(&[(0.0, 0.0), (w, 0.0), (cx, h)]),
            lines(&[M(w * 0.4, h * 0.8), L(w * 0.6, h * 0.8)]),
        ],
        "irregularSeal1" => vec![seal(f, &SEAL)],
        "irregularSeal2" => vec![seal(f, &SEAL2)],
        "smileyFace" => {
            let (x, y) = (w / 21_600.0, h / 21_600.0);
            let bend = h * f.adj("adj", 4653.0).clamp(-0.046_53, 0.046_53);
            let (a, b) = (16_515.0 * y - bend, 16_515.0 * y + bend);
            let mut eyes = Outline::default();
            for left in [6215.0, 13_135.0] {
                eyes.add_ellipse(left * x, 6445.0 * y, 2250.0 * x, 2250.0 * y);
            }
            vec![
                part(Outline::ellipse(0.0, 0.0, w, h), Shade::None),
                part(eyes, Shade::DarkenLess),
                lines(&[M(4969.0 * x, a), Q(cx, b + 2.0 * bend, 16_640.0 * x, a)]),
            ]
        }
        "bevel" => {
            let d = ss * half(f.adj("adj", 12_500.0));
            let (r, b) = (w - d, h - d);
            let side = |shade, p: &[(f64, f64)]| part(Outline::polygon(p), shade);
            vec![
                part(
                    Outline::rect(d, d, (w - 2.0 * d).max(0.0), (h - 2.0 * d).max(0.0)),
                    Shade::None,
                ),
                side(Shade::LightenLess, &[(0.0, 0.0), (w, 0.0), (r, d), (d, d)]),
                side(Shade::DarkenLess, &[(0.0, h), (d, b), (r, b), (w, h)]),
                side(Shade::Lighten, &[(0.0, 0.0), (d, d), (d, b), (0.0, h)]),
                side(Shade::Darken, &[(w, 0.0), (w, h), (r, b), (r, d)]),
            ]
        }
        "cube" => {
            let d = ss * whole(f.adj("adj", 25_000.0));
            let side = |shade, p: &[(f64, f64)]| part(Outline::polygon(p), shade);
            vec![
                side(Shade::None, &[(0.0, d), (w - d, d), (w - d, h), (0.0, h)]),
                side(
                    Shade::LightenLess,
                    &[(0.0, d), (d, 0.0), (w, 0.0), (w - d, d)],
                ),
                side(
                    Shade::DarkenLess,
                    &[(w - d, d), (w, 0.0), (w, h - d), (w - d, h)],
                ),
            ]
        }
        "can" | "flowChartMagneticDisk" => {
            let (r, lid) = if name == "can" {
                (ss * half(f.adj("adj", 25_000.0)) / 2.0, Shade::Lighten)
            } else {
                (h / 6.0, Shade::None)
            };
            vec![
                plain(&[
                    M(0.0, r),
                    A(cx, r, 180.0, -180.0),
                    L(w, h - r),
                    A(cx, r, 0.0, 180.0),
                    Z,
                ]),
                part(Outline::ellipse(0.0, 0.0, w, 2.0 * r), lid),
            ]
        }
        "foldedCorner" => {
            let d = ss * half(f.adj("adj", 16_667.0));
            let (a, b) = (w - d * 0.8, h - d * 0.8);
            vec![
                polygon(&[(0.0, 0.0), (w, 0.0), (w, h - d), (w - d, h), (0.0, h)]),
                shaded(Shade::DarkenLess, &[M(w - d, h), L(a, b), L(w, h - d), Z]),
            ]
        }
        "leftBracket" | "leftBrace" | "bracketPair" | "bracePair" => bracket(name, f),
        "rightBracket" => moved(bracket("leftBracket", f), mirrored(w)),
        "rightBrace" => moved(bracket("leftBrace", f), mirrored(w)),
        "arc" => {
            let from = f.turn("adj1", 270.0);
            let swing = (f.turn("adj2", 0.0) - from).rem_euclid(360.0);
            let p = on(cx, cy, from);
            let line = [M(cx + p.0, cy + p.1), A(cx, cy, from, swing)];
            vec![unlined(&[line[0], line[1], L(cx, cy), Z]), lines(&line)]
        }
        "moon" => {
            let a = f.adj("adj", 50_000.0).clamp(0.0, 0.875);
            // The inner edge is a part of an ellipse through both tips.
            let c = (2.0 - a * a) / (2.0 * (1.0 - a));
            let (rx, ry) = ((c - a) * w, (c - a) * cy);
            let turn = cy.atan2((c - 1.0) * w).to_degrees();
            vec![plain(&[
                M(w, h),
                A(w, cy, 90.0, 180.0),
                A(rx, ry, 180.0 + turn, -2.0 * turn),
                Z,
            ])]
        }
        "sun" => {
            let a = f.adj("adj", 25_000.0).clamp(0.125, 0.468_75);
            let (s, t) = (
                0.5 - (0.5 - a) * 30_274.0 / 32_768.0,
                0.5 - (0.5 - a) * 12_540.0 / 32_768.0,
            );
            let (s, t) = (s * 0.75, t * 0.75);
            let far = 1.0 - s;
            let wide = t + 0.125;
            let (p, q) = (s + 0.036_62, t + 0.036_62);
            let tip = 0.5 * FRAC_PI_4.cos();
            let mut o = Outline::default();
            let straight = [(1.0, 0.5), (far, wide), (far, 1.0 - wide)];
            let slanting = [(0.5 + tip, 0.5 - tip), (1.0 - q, p), (1.0 - p, q)];
            for turn in 0..4 {
                for ray in [straight, slanting] {
                    o.figure(&ray.map(|(mut x, mut y)| {
                        for _ in 0..turn {
                            (x, y) = (y, 1.0 - x);
                        }
                        (x * w, y * h)
                    }));
                }
            }
            o.add_ellipse(w * a, h * a, w * (1.0 - 2.0 * a), h * (1.0 - 2.0 * a));
            vec![part(o, Shade::None)]
        }
        "cloud" | "cloudCallout" => cloud(name, f),
        "mathNotEqual" => {
            let t = h * f.adj("adj1", 23_520.0).clamp(0.0, 0.5);
            let gap = h * f.adj("adj3", 11_760.0).max(0.0);
            let gap = gap.min((h * 0.734_9 - 2.0 * t).max(0.0));
            let lean = f.angle("adj2", 110.0).clamp(70.0, 110.0) - 90.0;
            let (sin, cos) = lean.to_radians().sin_cos();
            let (l, r) = (w * 0.132_55, w * (1.0 - 0.132_55));
            // The middle of the stroke, and half of it across.
            let at = |y: f64, side: f64| cx + (cy - y) * sin / cos + side * t / 2.0 / cos;
            let ys = [
                cy - gap / 2.0 - t,
                cy - gap / 2.0,
                cy + gap / 2.0,
                cy + gap / 2.0 + t,
            ];
            // Its ends are cut straight, and touch the frame with a corner.
            let mut top = [(at(0.0, -1.0), 0.0), (0.0, 0.0)];
            top[1] = (top[0].0 + cos * t, sin * t);
            if lean < 0.0 {
                top[1] = (at(0.0, 1.0), 0.0);
                top[0] = (top[1].0 - cos * t, -sin * t);
            }
            let mut p = vec![(l, ys[0]), (at(ys[0], -1.0), ys[0])];
            p.extend(top);
            p.extend([
                (at(ys[0], 1.0), ys[0]),
                (r, ys[0]),
                (r, ys[1]),
                (at(ys[1], 1.0), ys[1]),
                (at(ys[2], 1.0), ys[2]),
                (r, ys[2]),
                (r, ys[3]),
                (at(ys[3], 1.0), ys[3]),
            ]);
            p.extend(top.map(|(x, y)| (w - x, h - y)));
            p.extend([
                (at(ys[3], -1.0), ys[3]),
                (l, ys[3]),
                (l, ys[2]),
                (at(ys[2], -1.0), ys[2]),
                (at(ys[1], -1.0), ys[1]),
                (l, ys[1]),
            ]);
            vec![polygon(&p)]
        }
        _ => return None,
    })
}

/// The point of an ellipse about 0 one sees at an angle.
fn on(rx: f64, ry: f64, degrees: f64) -> (f64, f64) {
    let (s, c) = degrees.to_radians().sin_cos();
    let t = (rx * s).atan2(ry * c);
    (rx * t.cos(), ry * t.sin())
}

/// A box of text with a line that leads to what it is about.
fn callout(name: &str, f: &Frame) -> Vec<Part> {
    let (w, h) = (f.w, f.h);
    let usual: &[f64] = match name.as_bytes().last() {
        Some(b'1') => &[18_750.0, -8333.0, 112_500.0, -38_333.0],
        Some(b'2') => &[18_750.0, -8333.0, 18_750.0, -16_667.0, 112_500.0, -46_667.0],
        _ => &[
            18_750.0, -8333.0, 18_750.0, -16_667.0, 100_000.0, -16_667.0, 112_963.0, -8333.0,
        ],
    };
    let at = |i: usize| {
        f.adj(&format!("adj{}", i + 1), usual[i])
            .clamp(-100.0, 100.0)
    };
    let frame = [M(0.0, 0.0), L(w, 0.0), L(w, h), L(0.0, h), Z];
    let mut out = vec![if name.contains("order") {
        plain(&frame)
    } else {
        unlined(&frame)
    }];
    if name.starts_with("accent") {
        out.push(lines(&[M(w * at(1), 0.0), L(w * at(1), h)]));
    }
    let way: Vec<At> = (0..usual.len() / 2)
        .map(|i| {
            let (x, y) = (w * at(2 * i + 1), h * at(2 * i));
            if i == 0 { M(x, y) } else { L(x, y) }
        })
        .collect();
    out.push(lines(&way));
    out
}

/// A button with a sign in its middle.
fn button(name: &str, f: &Frame) -> Option<Vec<Part>> {
    let (w, h) = (f.w, f.h);
    let size = w.min(h) * 0.75;
    let place = Matrix([size, 0.0, 0.0, size, (w - size) / 2.0, (h - size) / 2.0]);
    // The signs stand in a square of 1.
    let dark = |p: &[(f64, f64)]| part(Outline::polygon(p), Shade::Darken);
    let less = |p: &[(f64, f64)]| part(Outline::polygon(p), Shade::DarkenLess);
    let sign = match &name["actionButton".len()..] {
        "BackPrevious" => vec![dark(&[(0.0, 0.5), (1.0, 0.0), (1.0, 1.0)])],
        "ForwardNext" => vec![dark(&[(1.0, 0.5), (0.0, 1.0), (0.0, 0.0)])],
        "Beginning" => vec![
            dark(&[(0.0, 0.0), (0.125, 0.0), (0.125, 1.0), (0.0, 1.0)]),
            dark(&[(0.25, 0.5), (1.0, 0.0), (1.0, 1.0)]),
        ],
        "End" => vec![
            dark(&[(0.875, 0.0), (1.0, 0.0), (1.0, 1.0), (0.875, 1.0)]),
            dark(&[(0.75, 0.5), (0.0, 1.0), (0.0, 0.0)]),
        ],
        "Document" => vec![
            less(&[
                (0.125, 0.0),
                (0.625, 0.0),
                (0.875, 0.25),
                (0.875, 1.0),
                (0.125, 1.0),
            ]),
            dark(&[(0.625, 0.0), (0.875, 0.25), (0.625, 0.25)]),
        ],
        "Help" => {
            let s = 1.0 / 14.0;
            let mut o = draw(&[
                M(3.0 * s, 4.0 * s),
                A(4.0 * s, 4.0 * s, 180.0, 180.0),
                A(2.0 * s, 3.0 * s, 0.0, 90.0),
                A(s, 2.0 * s, 270.0, -90.0),
                L(8.0 * s, 0.75),
                L(6.0 * s, 0.75),
                L(6.0 * s, 9.0 * s),
                A(2.0 * s, 3.0 * s, 180.0, 90.0),
                A(s, 2.0 * s, 90.0, -90.0),
                A(2.0 * s, 2.0 * s, 0.0, -180.0),
                Z,
            ]);
            let r = 3.0 / 28.0;
            o.add_ellipse(0.5 - r, 1.0 - 2.0 * r, 2.0 * r, 2.0 * r);
            vec![part(o, Shade::Darken)]
        }
        "Home" => vec![
            less(&[(0.125, 0.5), (0.875, 0.5), (0.875, 1.0), (0.125, 1.0)]),
            less(&[
                (0.6875, 0.1875),
                (0.6875, 0.0625),
                (0.8125, 0.0625),
                (0.8125, 0.3125),
            ]),
            dark(&[(0.5, 0.0), (1.0, 0.5), (0.0, 0.5)]),
            dark(&[(0.4375, 0.75), (0.5625, 0.75), (0.5625, 1.0), (0.4375, 1.0)]),
        ],
        "Information" => {
            let mut i = Outline::polygon(&[
                (0.3125, 0.3125),
                (0.59375, 0.3125),
                (0.59375, 0.8125),
                (0.6875, 0.8125),
                (0.6875, 0.875),
                (0.3125, 0.875),
                (0.3125, 0.8125),
                (0.40625, 0.8125),
                (0.40625, 0.375),
                (0.3125, 0.375),
            ]);
            i.add_ellipse(0.5 - 0.093_75, 0.031_25, 0.1875, 0.1875);
            vec![
                part(Outline::ellipse(0.0, 0.0, 1.0, 1.0), Shade::Darken),
                part(i, Shade::Lighten),
            ]
        }
        "Movie" => {
            let p = [
                (0, 5280),
                (1455, 5280),
                (1905, 5730),
                (16_155, 5730),
                (17_010, 6630),
                (17_010, 7492),
                (19_725, 7492),
                (20_595, 6630),
                (21_600, 6630),
                (21_600, 14_610),
                (20_595, 14_610),
                (19_335, 13_342),
                (17_010, 13_342),
                (17_010, 15_592),
                (2325, 15_592),
                (2325, 9067),
                (1905, 9067),
                (1455, 9555),
                (0, 9555),
            ]
            .map(|(x, y)| (f64::from(x) / 21_600.0, f64::from(y) / 21_600.0));
            vec![dark(&p)]
        }
        "Return" => vec![shaded(
            Shade::Darken,
            &[
                M(1.0, 0.25),
                L(0.75, 0.0),
                L(0.5, 0.25),
                L(0.625, 0.25),
                L(0.625, 0.625),
                A(0.125, 0.125, 0.0, 90.0),
                L(0.375, 0.75),
                A(0.125, 0.125, 90.0, 90.0),
                L(0.25, 0.25),
                L(0.0, 0.25),
                L(0.0, 0.625),
                A(0.375, 0.375, 180.0, -90.0),
                L(0.5, 1.0),
                A(0.375, 0.375, 90.0, -90.0),
                L(0.875, 0.25),
                Z,
            ],
        )],
        "Sound" => vec![
            dark(&[
                (0.0, 0.3125),
                (0.3125, 0.3125),
                (0.625, 0.0),
                (0.625, 1.0),
                (0.3125, 0.6875),
                (0.0, 0.6875),
            ]),
            lines(&[
                M(0.75, 0.3125),
                L(1.0, 0.125),
                M(0.75, 0.5),
                L(1.0, 0.5),
                M(0.75, 0.6875),
                L(1.0, 0.875),
            ]),
        ],
        _ => return None,
    };
    let mut out = vec![part(Outline::rect(0.0, 0.0, w, h), Shade::None)];
    out.extend(moved(sign, place));
    Some(out)
}

/// Arrows to all four sides, from a point or from a box in the middle.
fn four_arrows(w: f64, h: f64, t: f64, aw: f64, long: f64, inner: Option<(f64, f64)>) -> Part {
    let (cx, cy) = (w / 2.0, h / 2.0);
    let long = long.max(0.0);
    let (bx, by) = inner.unwrap_or((t, t));
    // The quarter at the top right, from the top arrow on.
    let quarter = [
        (0.0, -cy),
        (aw, long - cy),
        (t, long - cy),
        (t, -by),
        (bx, -by),
        (bx, -t),
        (cx - long, -t),
        (cx - long, -aw),
    ];
    let mut p: Vec<(f64, f64)> = quarter.to_vec();
    p.push((cx, 0.0));
    p.extend(quarter.iter().skip(1).rev().map(|(x, y)| (*x, -*y)));
    p.push((0.0, cy));
    p.extend(quarter.iter().skip(1).map(|(x, y)| (-*x, -*y)));
    p.push((-cx, 0.0));
    p.extend(quarter.iter().skip(1).rev().map(|(x, y)| (-*x, *y)));
    for q in &mut p {
        *q = (q.0 + cx, q.1 + cy);
    }
    polygon(&p)
}

/// A box of text with arrows at one, two or four of its sides.
fn arrow_box(name: &str, f: &Frame) -> Vec<Part> {
    let (w, h) = (f.w, f.h);
    let ss = w.min(h);
    if name.starts_with("quad") {
        let aw = ss * f.adj("adj2", 18_515.0).clamp(0.0, 0.5);
        let t = (ss * f.adj("adj1", 18_515.0).max(0.0)).min(2.0 * aw) / 2.0;
        let long = (ss * f.adj("adj3", 18_515.0).max(0.0)).min(ss / 2.0 - aw);
        let share = f
            .adj("adj4", 48_123.0)
            .min(1.0 - 2.0 * long / ss.max(1.0e-9))
            .max(2.0 * t / ss.max(1.0e-9));
        let inner = (w / 2.0 * share, h / 2.0 * share);
        return vec![four_arrows(w, h, t, aw, long, Some(inner))];
    }
    let stands = name.starts_with("up") || name.starts_with("down");
    // Laid out as an arrow to the right in a frame `l` long.
    let (l, d) = if stands { (h, w) } else { (w, h) };
    let both = name.starts_with("leftRight") || name.starts_with("upDown");
    let aw = (ss * f.adj("adj2", 25_000.0).max(0.0)).min(d / 2.0);
    let t = (ss * f.adj("adj1", 25_000.0).max(0.0)).min(2.0 * aw) / 2.0;
    let sides = if both { 2.0 } else { 1.0 };
    let long = (ss * f.adj("adj3", 25_000.0).max(0.0)).min(l / sides);
    let usual = if both { 48_123.0 } else { 64_977.0 };
    let long_box = (l * f.adj("adj4", usual).max(0.0)).min(l - sides * long);
    let m = d / 2.0;
    let points = if both {
        let (a, b) = ((l - long_box) / 2.0, (l + long_box) / 2.0);
        vec![
            (0.0, m),
            (long, m - aw),
            (long, m - t),
            (a, m - t),
            (a, 0.0),
            (b, 0.0),
            (b, m - t),
            (l - long, m - t),
            (l - long, m - aw),
            (l, m),
            (l - long, m + aw),
            (l - long, m + t),
            (b, m + t),
            (b, d),
            (a, d),
            (a, m + t),
            (long, m + t),
            (long, m + aw),
        ]
    } else {
        vec![
            (0.0, 0.0),
            (long_box, 0.0),
            (long_box, m - t),
            (l - long, m - t),
            (l - long, m - aw),
            (l, m),
            (l - long, m + aw),
            (l - long, m + t),
            (long_box, m + t),
            (long_box, d),
            (0.0, d),
        ]
    };
    let way = match name {
        "leftArrowCallout" => mirrored(w),
        "upArrowCallout" => upside_down(h).then_inner(SWAPPED),
        "downArrowCallout" | "upDownArrowCallout" => SWAPPED,
        _ => Matrix::ONE,
    };
    moved(vec![polygon(&points)], way)
}

/// An arrow along a part of an ellipse, with a head at one or both ends.
fn round_arrow(name: &str, f: &Frame) -> Vec<Part> {
    let (w, h) = (f.w, f.h);
    let ss = w.min(h);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let back = name == "leftCircularArrow";
    let both = name == "leftRightCircularArrow";
    let head = ss * f.adj("adj5", 12_500.0).clamp(0.0, 0.25);
    let th = (ss * f.adj("adj1", 12_500.0).max(0.0)).min(2.0 * head);
    // The middle of the band; its outer edge lets the head stay inside.
    let (mx, my) = ((cx - head).max(0.0), (cy - head).max(0.0));
    let usual = if back {
        (-19.04, 19.04, 180.0)
    } else if both {
        (19.04, 340.96, 199.04)
    } else {
        (19.04, 340.96, 180.0)
    };
    let mut reach = f.angle("adj2", usual.0);
    if back && reach > 0.0 {
        reach -= 360.0;
    }
    let end = f.angle("adj3", usual.1);
    let start = f.angle("adj4", usual.2);
    let reach = reach.clamp(-90.0, 90.0);
    // The corners of a head and where the edges of the band meet it: its
    // base runs the way its tip lies.
    let base = |at: f64, tip: f64| {
        let m = on(mx, my, at);
        let d = on(mx, my, tip);
        let len = d.0.hypot(d.1).max(1.0e-9);
        let (s, c) = tip.to_radians().sin_cos();
        let meet = |side: f64| {
            let (rx, ry) = (
                (mx + side * th / 2.0).max(1.0e-6),
                (my + side * th / 2.0).max(1.0e-6),
            );
            // Where m + t (c, s) lies on the ellipse.
            let a = (c / rx).powi(2) + (s / ry).powi(2);
            let b = 2.0 * (m.0 * c / (rx * rx) + m.1 * s / (ry * ry));
            let k = (m.0 / rx).powi(2) + (m.1 / ry).powi(2) - 1.0;
            let root = (b * b - 4.0 * a * k).max(0.0).sqrt();
            let t = (root - b) / (2.0 * a);
            let t = if t.is_finite() {
                t.clamp(-head, head)
            } else {
                0.0
            };
            (m.0 + t * c, m.1 + t * s)
        };
        let corner = |side: f64| (m.0 + side * head * c, m.1 + side * head * s);
        let tip = (d.0 / len * len, d.1);
        (meet(1.0), corner(1.0), tip, corner(-1.0), meet(-1.0))
    };
    let seen = |p: (f64, f64)| p.1.atan2(p.0).to_degrees();
    let (out, corner, tip, inner_corner, inner) = base(end, end + reach);
    let half = th / 2.0;
    let (ox, oy) = (mx + half, my + half);
    let (ix, iy) = ((mx - half).max(0.0), (my - half).max(0.0));
    let way = if back { -1.0 } else { 1.0 };
    let swing = |from: f64, to: f64| (way * (to - from)).rem_euclid(360.0) * way;
    let put = |p: (f64, f64)| (cx + p.0, cy + p.1);
    let line = |p: (f64, f64)| {
        let p = put(p);
        L(p.0, p.1)
    };
    let (mut path, outer_from, inner_to) = if both {
        let (o, c1, t, c2, i) = base(start, start - reach);
        let b = put(i);
        (
            vec![M(b.0, b.1), line(c2), line(t), line(c1), line(o)],
            seen(o),
            seen(i),
        )
    } else {
        let (a, b) = (put(on(ix, iy, start)), put(on(ox, oy, start)));
        (vec![M(a.0, a.1), L(b.0, b.1)], start, start)
    };
    path.extend([
        A(ox, oy, outer_from, swing(outer_from, seen(out))),
        line(out),
        line(corner),
        line(tip),
        line(inner_corner),
        line(inner),
        A(ix, iy, seen(inner), -swing(inner_to, seen(inner))),
        Z,
    ]);
    vec![plain(&path)]
}

/// A band that bends over and points down at the right.
fn curved_arrow(f: &Frame) -> Vec<Part> {
    let (w, h) = (f.w, f.h);
    let ss = w.min(h);
    let aw = (ss * f.adj("adj2", 50_000.0).max(0.0)).min(w / 2.0);
    let th = (ss * f.adj("adj1", 25_000.0).max(0.0)).min(aw);
    let r = (w / 2.0 - (th + aw) / 4.0).max(0.0);
    let long = (ss * f.adj("adj3", 25_000.0).max(0.0)).min(h * 0.98);
    let y = h - long;
    // How far along the ellipse the head begins.
    let dx = (h * h - long * long).max(0.0).sqrt() * r / h.max(1.0e-9);
    let swing = if r > 0.0 {
        90.0 - long.atan2(dx).to_degrees()
    } else {
        0.0
    };
    let (a, b) = (r + dx, r + th + dx);
    let side = (aw - th) / 2.0;
    vec![
        shaded(
            Shade::DarkenLess,
            &[
                M(0.0, h),
                A(r, h, 180.0, 90.0),
                L(r + th, 0.0),
                A(r, h, 270.0, -90.0),
                Z,
            ],
        ),
        plain(&[
            M(w - aw / 2.0, h),
            L(a - side, y),
            L(a, y),
            A(r, h, 270.0 + swing, -swing),
            L(r + th, 0.0),
            A(r, h, 270.0, swing),
            L(b + side, y),
            Z,
        ]),
    ]
}

/// A ribbon whose middle hangs in front.
fn ribbon(f: &Frame) -> Vec<Part> {
    let (w, h) = (f.w, f.h);
    let cx = w / 2.0;
    let drop = h * f.adj("adj1", 16_667.0).clamp(0.0, 0.333_33);
    let x = cx - w * f.adj("adj2", 50_000.0).clamp(0.25, 0.75) / 2.0;
    let (rx, ry) = (w / 32.0, drop / 4.0);
    let (fold, low) = (x + w / 8.0, h - drop);
    let left = vec![
        plain(&[
            M(0.0, 0.0),
            L(fold - rx, 0.0),
            A(rx, ry, 270.0, 180.0),
            L(x, 2.0 * ry),
            L(x, low),
            L(0.0, low),
            L(w / 8.0, low / 2.0),
            Z,
        ]),
        shaded(
            Shade::DarkenLess,
            &[
                M(fold, ry),
                L(fold, drop),
                L(x + rx, drop),
                A(rx, ry, 90.0, 180.0),
                L(fold - rx, 2.0 * ry),
                A(rx, ry, 90.0, -90.0),
                Z,
            ],
        ),
    ];
    let mut out = moved(left.iter().map(Part::again).collect(), mirrored(w));
    out.extend(left);
    out.push(plain(&[
        M(x, drop - ry),
        A(rx, ry, 180.0, -90.0),
        L(w - x - rx, drop),
        A(rx, ry, 90.0, -90.0),
        L(w - x, h - ry),
        A(rx, ry, 0.0, 90.0),
        L(x + rx, h),
        A(rx, ry, 90.0, 90.0),
        Z,
    ]));
    out
}

/// A ribbon that hangs through.
fn curved_ribbon(f: &Frame) -> Vec<Part> {
    let (w, h) = (f.w, f.h);
    let cx = w / 2.0;
    let drop = f.adj("adj1", 25_000.0).clamp(0.0, 1.0);
    let x = cx - w * f.adj("adj2", 50_000.0).clamp(0.25, 0.75) / 2.0;
    let sag = f.adj("adj3", 12_500.0);
    let sag = h * sag.clamp((drop * 1.5 - 0.5).max(0.0), drop.max(0.0));
    let drop = h * drop;
    let k = 4.0 * sag / w.max(1.0e-9);
    let curve = |x: f64| k * (x - x * x / w.max(1.0e-9));
    // The curve from one x to another, moved down.
    let along = |a: f64, b: f64, down: f64| {
        let slope = k * (1.0 - 2.0 * a / w.max(1.0e-9));
        Q(
            (a + b) / 2.0,
            curve(a) + slope * (b - a) / 2.0 + down,
            b,
            curve(b) + down,
        )
    };
    let (fold, front, low) = (x + w / 8.0, drop - sag, h - drop);
    let left = vec![
        plain(&[
            M(0.0, 0.0),
            along(0.0, fold, 0.0),
            L(x, curve(x) + front),
            L(x, curve(x) + low),
            along(x, 0.0, low),
            L(w / 8.0, curve(w / 8.0) + low / 2.0),
            Z,
        ]),
        shaded(
            Shade::DarkenLess,
            &[
                M(fold, curve(fold)),
                L(fold, curve(fold) + front),
                along(fold, x, front),
                Z,
            ],
        ),
    ];
    let mut out = moved(left.iter().map(Part::again).collect(), mirrored(w));
    out.extend(left);
    out.push(plain(&[
        M(x, curve(x) + front),
        along(x, w - x, front),
        L(w - x, curve(x) + low + front),
        along(w - x, x, low + front),
        Z,
    ]));
    out
}

/// A ribbon that points left and, folded, right.
fn two_way_ribbon(f: &Frame) -> Vec<Part> {
    let (w, h) = (f.w, f.h);
    let ss = w.min(h);
    let cx = w / 2.0;
    let fold = f.adj("adj3", 16_667.0).clamp(0.0, 0.333_33);
    let shaft = f.adj("adj1", 50_000.0).clamp(0.0, 1.0 - fold);
    let r = w / 32.0;
    let long = (ss * f.adj("adj2", 50_000.0).max(0.0)).min((cx - r).max(0.0));
    let top = h * (1.0 - fold - shaft) / 2.0;
    let tip = top + h * shaft / 2.0;
    let (low, ry) = (2.0 * tip - top, ss * fold / 4.0);
    let (near, far) = (cx - r, cx + r);
    vec![
        plain(&[
            M(0.0, tip),
            L(long, 0.0),
            L(long, top),
            L(cx, top),
            A(r, ry, 270.0, 180.0),
            A(r, ry, 270.0, -180.0),
            L(w - long, h - low),
            L(w - long, h - 2.0 * tip),
            L(w, h - tip),
            L(w - long, h),
            L(w - long, h - top),
            L(cx, h - top),
            A(r, ry, 90.0, 90.0),
            L(near, low),
            L(long, low),
            L(long, 2.0 * tip),
            Z,
        ]),
        shaded(
            Shade::DarkenLess,
            &[
                M(far, top + ry),
                A(r, ry, 0.0, 90.0),
                A(r, ry, 270.0, -180.0),
                L(far, h - low),
                Z,
            ],
        ),
        lines(&[M(near, h - low - ry), L(near, low)]),
    ]
}

/// A sheet of paper that rolls up at the top and at the bottom.
fn scroll(f: &Frame) -> Vec<Part> {
    let (w, h) = (f.w, f.h);
    let roll = w.min(h) * f.adj("adj", 12_500.0).clamp(0.0, 0.25);
    let (r, s) = (roll / 2.0, roll / 4.0);
    let right = w - roll;
    vec![
        unlined(&[
            M(r, h - roll),
            L(roll, h - roll),
            L(roll, h - r),
            L(r, h - r),
            A(s, s, 90.0, -180.0),
            Z,
        ]),
        lines(&[M(r, h - roll), L(roll, h - roll)]),
        plain(&[
            M(r, h),
            A(r, r, 90.0, -90.0),
            L(roll, r),
            A(r, r, 180.0, 90.0),
            L(w - r, 0.0),
            A(r, r, 270.0, 180.0),
            L(right, roll),
            L(right, h - r),
            A(r, r, 0.0, 90.0),
            Z,
        ]),
        shaded(
            Shade::DarkenLess,
            &[
                M(r, h - roll),
                A(r, r, 270.0, -270.0),
                L(r, h - r),
                A(s, s, 90.0, -180.0),
                Z,
            ],
        ),
        shaded(
            Shade::DarkenLess,
            &[
                M(2.0 * roll, r),
                A(r, r, 0.0, 90.0),
                A(s, s, 90.0, 180.0),
                Z,
            ],
        ),
        lines(&[M(roll + r, 0.0), A(r, r, 270.0, 180.0), L(right, roll)]),
    ]
}

/// A wheel with teeth at these angles.
fn gear(f: &Frame, teeth: &[f64], usual: (f64, f64)) -> Outline {
    let (w, h) = (f.w, f.h);
    let ss = w.min(h);
    let long = ss * f.adj("adj1", usual.0).clamp(0.0, 0.2);
    let slope = ss * f.adj("adj2", usual.1).clamp(0.0, 0.1);
    let (rx, ry) = ((w / 2.0 - long).max(0.0), (h / 2.0 - long).max(0.0));
    let wide = ((long + slope) / 2.0).atan2(rx.min(ry).max(1.0e-9));
    let at = |t: f64| (w / 2.0 + rx * t.cos(), h / 2.0 + ry * t.sin());
    let mut steps = Vec::new();
    for (i, t) in teeth.iter().enumerate() {
        let t = t.to_radians();
        let (a, b) = (at(t - wide), at(t + wide));
        let len = (b.0 - a.0).hypot(b.1 - a.1).max(1.0e-9);
        let (dx, dy) = ((b.0 - a.0) / len, (b.1 - a.1) / len);
        let slope = slope.min(len / 2.0);
        steps.push(if i == 0 { M(a.0, a.1) } else { L(a.0, a.1) });
        steps.extend([
            L(a.0 + dx * slope + dy * long, a.1 + dy * slope - dx * long),
            L(b.0 - dx * slope + dy * long, b.1 - dy * slope - dx * long),
            L(b.0, b.1),
        ]);
        // Along the wheel to the next tooth.
        let next = teeth[(i + 1) % teeth.len()].to_radians() - wide;
        let seen = |p: (f64, f64)| (p.1 - h / 2.0).atan2(p.0 - w / 2.0).to_degrees();
        let (from, to) = (seen(b), seen(at(next)));
        let swing = (to - from).rem_euclid(360.0);
        if swing < 180.0 {
            steps.push(A(rx, ry, from, swing));
        }
    }
    steps.push(Z);
    draw(&steps)
}

/// The points of a splash, in a field of 21 600.
fn seal(f: &Frame, points: &[(u16, u16)]) -> Part {
    let p: Vec<(f64, f64)> = points
        .iter()
        .map(|(x, y)| {
            (
                f64::from(*x) / 21_600.0 * f.w,
                f64::from(*y) / 21_600.0 * f.h,
            )
        })
        .collect();
    polygon(&p)
}

const SEAL: [(u16, u16); 24] = [
    (10_800, 5800),
    (14_522, 0),
    (14_155, 5325),
    (18_380, 4457),
    (16_702, 7315),
    (21_097, 8137),
    (17_607, 10_475),
    (21_600, 13_290),
    (16_837, 12_942),
    (18_145, 18_095),
    (14_020, 14_457),
    (13_247, 19_737),
    (10_532, 14_935),
    (8485, 21_600),
    (7715, 15_627),
    (4762, 17_617),
    (5667, 13_937),
    (135, 14_587),
    (3722, 11_775),
    (0, 8615),
    (4627, 7617),
    (370, 2295),
    (7312, 6320),
    (8352, 2295),
];

const SEAL2: [(u16, u16); 28] = [
    (11_462, 4342),
    (14_790, 0),
    (14_525, 5777),
    (18_007, 3172),
    (16_380, 6532),
    (21_600, 6645),
    (16_985, 9402),
    (18_270, 11_290),
    (16_380, 12_310),
    (18_877, 15_632),
    (14_640, 14_350),
    (14_942, 17_370),
    (12_180, 15_935),
    (11_612, 18_842),
    (9872, 17_370),
    (8700, 19_712),
    (7527, 18_125),
    (4917, 21_600),
    (4805, 18_240),
    (1285, 17_825),
    (3330, 15_370),
    (0, 12_877),
    (3935, 11_592),
    (1172, 8270),
    (5372, 7817),
    (4502, 3625),
    (8550, 6382),
    (9722, 1887),
];

/// A brace or a bracket at the left, or a pair of them. What they enclose
/// is filled, but only they are drawn with a line.
fn bracket(name: &str, f: &Frame) -> Vec<Part> {
    let (w, h) = (f.w, f.h);
    let ss = w.min(h);
    let brace = name.contains("race");
    if name.ends_with("Pair") {
        let usual = if brace { 8333.0 } else { 16_667.0 };
        let most = if brace { 0.25 } else { 0.5 };
        let r = ss * f.adj("adj", usual).clamp(0.0, most);
        let cy = h / 2.0;
        let mut side = if brace {
            vec![
                M(2.0 * r, h),
                A(r, r, 90.0, 90.0),
                L(r, cy + r),
                A(r, r, 0.0, -90.0),
                A(r, r, 90.0, -90.0),
                L(r, r),
                A(r, r, 180.0, 90.0),
            ]
        } else {
            vec![
                M(r, h),
                A(r, r, 90.0, 90.0),
                L(0.0, r),
                A(r, r, 180.0, 90.0),
            ]
        };
        let left = lines(&side);
        // The same on the other side, all in one for the fill.
        let edge = side[0];
        let M(x, _) = edge else { return vec![left] };
        side[0] = L(w - x, 0.0);
        for s in &mut side {
            if let A(_, _, start, _) = s {
                *start = (*start + 180.0) % 360.0;
            }
            if let L(x, y) = s
                && *y > 0.0
            {
                (*x, *y) = (w - *x, h - *y);
            }
        }
        let mut whole = left.outline.clone();
        let right = {
            let mut begun = side.clone();
            begun[0] = M(w - x, 0.0);
            draw(&begun)
        };
        whole
            .0
            .extend(right.0.iter().enumerate().map(|(i, s)| match *s {
                crate::canvas::Step::Move(x, y) if i == 0 => crate::canvas::Step::Line(x, y),
                s => s,
            }));
        whole.0.push(crate::canvas::Step::Close);
        return vec![
            Part {
                stroke: false,
                ..part(whole, Shade::None)
            },
            left,
            Part {
                fill: false,
                ..part(right, Shade::None)
            },
        ];
    }
    let line = if brace {
        let x = w / 2.0;
        let share = f.adj("adj2", 50_000.0).clamp(0.0, 1.0);
        let room = h * share.min(1.0 - share) / 2.0;
        let r = (ss * f.adj("adj1", 8333.0).max(0.0)).min(room);
        let mid = h * share;
        vec![
            M(w, h),
            A(x, r, 90.0, 90.0),
            L(x, mid + r),
            A(x, r, 0.0, -90.0),
            A(x, r, 90.0, -90.0),
            L(x, r),
            A(x, r, 180.0, 90.0),
        ]
    } else {
        let r = (ss * f.adj("adj", 8333.0).max(0.0)).min(h / 2.0);
        vec![
            M(w, h),
            A(w, r, 90.0, 90.0),
            L(0.0, r),
            A(w, r, 180.0, 90.0),
        ]
    };
    let mut inside = line.clone();
    inside.push(Z);
    vec![unlined(&inside), lines(&line)]
}

/// Eleven arcs along an ellipse, with the ends of some seen inside; a
/// thought has three bubbles that lead to who has it.
fn cloud(name: &str, f: &Frame) -> Vec<Part> {
    let (w, h) = (f.w, f.h);
    let ss = w.min(h);
    let (cx, cy) = (w / 2.0, h / 2.0);
    // Angles of this shape are those in a square field of 43 200.
    let arc = |(rx, ry, start, swing): (u16, u16, i32, i32)| {
        A(
            f64::from(rx),
            f64::from(ry),
            f64::from(start) / 60_000.0,
            f64::from(swing) / 60_000.0,
        )
    };
    let mut edge = vec![M(3900.0, 14_370.0)];
    edge.extend(
        [
            (6753, 9190, -11_429_249, 7_426_832),
            (5333, 7267, -8_646_143, 5_396_714),
            (4365, 5945, -8_748_475, 5_983_381),
            (4857, 6595, -7_859_164, 7_034_504),
            (5333, 7273, -4_722_533, 6_541_615),
            (6775, 9220, -2_776_035, 7_816_140),
            (5785, 7867, 37_501, 6_842_000),
            (6752, 9215, 1_347_096, 6_910_353),
            (7720, 10_543, 3_974_558, 4_542_661),
            (4360, 5918, -16_496_525, 8_804_134),
            (4345, 5945, -14_809_710, 9_151_131),
        ]
        .map(arc),
    );
    edge.push(Z);
    let mut inside = Vec::new();
    for (x, y, a) in [
        (4693, 26_177, (4345, 5945, 5_204_520, 1_585_770)),
        (6928, 34_899, (4360, 5918, 4_416_628, 686_848)),
        (16_478, 39_090, (6752, 9215, 8_257_449, 844_866)),
        (28_827, 34_751, (6752, 9215, 387_196, 959_901)),
        (34_129, 22_954, (5785, 7867, -4_217_541, 4_255_042)),
        (41_798, 15_354, (5333, 7273, 1_819_082, 1_665_090)),
        (38_324, 5426, (4857, 6595, -824_660, 891_534)),
        (29_078, 3952, (4857, 6595, -8_950_887, 1_091_722)),
        (22_141, 4720, (4365, 5945, -9_809_656, 1_061_181)),
        (14_000, 5192, (6753, 9190, -4_002_417, 739_161)),
        (4127, 15_789, (6753, 9190, 9_459_261, 711_490)),
    ] {
        inside.extend([M(f64::from(x), f64::from(y)), arc(a)]);
    }
    let mut out = moved(
        vec![unlined(&edge), lines(&edge), lines(&inside)],
        Matrix::scale(w / 43_200.0, h / 43_200.0),
    );
    if name == "cloudCallout" {
        let (dx, dy) = (
            w * f.adj("adj1", -20_833.0).clamp(-100.0, 100.0),
            h * f.adj("adj2", 62_500.0).clamp(-100.0, 100.0),
        );
        let t = (dy * w).atan2(dx * h);
        let (ex, ey) = (cx * t.cos(), cy * t.sin());
        let (lx, ly) = (dx - ex, dy - ey);
        let far = lx.hypot(ly).max(1.0e-9);
        let unit = ss / 21_600.0;
        let gap = (far - 6600.0 * unit) / 3.0;
        for (r, at) in [
            (1800.0 * unit, gap + 1800.0 * unit),
            (1200.0 * unit, 2.0 * gap + 4800.0 * unit),
            (600.0 * unit, far),
        ] {
            let (x, y) = (cx + ex + lx * at / far, cy + ey + ly * at / far);
            let round = Outline::ellipse(x - r, y - r, 2.0 * r, 2.0 * r);
            let bubble = part(round, Shade::None);
            // The lines of all lie over what fills them.
            out.push(Part {
                fill: false,
                ..bubble.again()
            });
            out.insert(
                0,
                Part {
                    stroke: false,
                    ..bubble
                },
            );
        }
    }
    out
}
