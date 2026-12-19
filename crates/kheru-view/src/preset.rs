//! The outlines of the preset shapes of DrawingML: here those of one simple
//! outline, the others in `figures`. What neither knows is drawn as its frame,
//! and that is reported.

use crate::canvas::{Outline, Rgba, Step};

/// A part of a shape: some are only outlined, and some only filled.
pub struct Part {
    pub outline: Outline,
    pub fill: bool,
    pub stroke: bool,
    pub shade: Shade,
}

impl Part {
    /// The same once more.
    pub fn again(&self) -> Self {
        Self {
            outline: self.outline.clone(),
            ..*self
        }
    }
}

/// How much lighter or darker than the fill of its shape a part is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shade {
    #[default]
    None,
    Lighten,
    LightenLess,
    Darken,
    DarkenLess,
}

impl Shade {
    /// The shade a file names.
    pub fn named(name: &str) -> Self {
        match name {
            "lighten" => Self::Lighten,
            "lightenLess" => Self::LightenLess,
            "darken" => Self::Darken,
            "darkenLess" => Self::DarkenLess,
            _ => Self::None,
        }
    }

    /// A colour in this shade.
    pub fn of(self, [r, g, b, a]: Rgba) -> Rgba {
        let (to, share) = match self {
            Self::None => return [r, g, b, a],
            Self::Lighten => (255, 40),
            Self::LightenLess => (255, 20),
            Self::Darken => (0, 40),
            Self::DarkenLess => (0, 20),
        };
        let mix = |v: u8| ((u32::from(v) * (100 - share) + to * share) / 100) as u8;
        [mix(r), mix(g), mix(b), a]
    }
}

/// What is known when a shape is drawn: its size and its adjustments.
pub struct Frame<'a> {
    pub w: f64,
    pub h: f64,
    pub adjust: &'a [(String, f64)],
}

impl Frame<'_> {
    /// An adjustment as a share, from its name and its usual value in
    /// hundred-thousandths.
    pub fn adj(&self, name: &str, usual: f64) -> f64 {
        let found = self.adjust.iter().find(|(n, _)| n == name);
        let v = found.map_or(usual, |(_, v)| *v);
        if v.is_finite() {
            v / 100_000.0
        } else {
            usual / 100_000.0
        }
    }

    /// An angle between nothing and a whole turn, as arcs have them.
    pub fn turn(&self, name: &str, usual: f64) -> f64 {
        self.angle(name, usual).clamp(0.0, 359.999)
    }

    /// An adjustment that is an angle, in degrees.
    pub fn angle(&self, name: &str, usual: f64) -> f64 {
        self.adj(name, usual * 60_000.0) * 100_000.0 / 60_000.0
    }
}

fn whole(outline: Outline) -> Vec<Part> {
    vec![Part {
        outline,
        fill: true,
        stroke: true,
        shade: Shade::None,
    }]
}

fn open(outline: Outline) -> Vec<Part> {
    vec![Part {
        outline,
        fill: false,
        stroke: true,
        shade: Shade::None,
    }]
}

/// Filled as one outline, with lines of another over it.
fn with_lines(fill: Outline, lines: Outline) -> Vec<Part> {
    let mut out = whole(fill);
    out.extend(open(lines));
    out
}

fn polygon(points: &[(f64, f64)]) -> Vec<Part> {
    whole(Outline::polygon(points))
}

/// A rectangle whose corners are round (more than 0), cut off (less than 0)
/// or plain, clockwise from the top left.
fn corners(x: f64, y: f64, w: f64, h: f64, c: [f64; 4]) -> Outline {
    let mut o = Outline::default();
    let at = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
    let along = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)];
    for i in 0..4 {
        let r = c[i].abs();
        let (cx, cy) = at[i];
        let (inx, iny) = along[(i + 3) % 4];
        let (outx, outy) = along[i];
        let begin = (cx - inx * r, cy - iny * r);
        o.0.push(if i == 0 {
            Step::Move(begin.0, begin.1)
        } else {
            Step::Line(begin.0, begin.1)
        });
        if c[i] > 0.0 {
            o.arc_from(begin, r, r, 180.0 + 90.0 * i as f64, 90.0);
        } else if c[i] < 0.0 {
            o.0.push(Step::Line(cx + outx * r, cy + outy * r));
        }
    }
    o.0.push(Step::Close);
    o
}

/// Corners on an ellipse in the frame, the first one at the top.
fn regular(n: usize, w: f64, h: f64, inner: Option<f64>) -> Vec<(f64, f64)> {
    let count = if inner.is_some() { n * 2 } else { n };
    (0..count)
        .map(|i| {
            let t = std::f64::consts::TAU * i as f64 / count as f64 - std::f64::consts::FRAC_PI_2;
            let r = if i % 2 == 1 {
                inner.unwrap_or(1.0)
            } else {
                1.0
            };
            (w / 2.0 * (1.0 + r * t.cos()), h / 2.0 * (1.0 + r * t.sin()))
        })
        .collect()
}

/// Stretches corners so that they fill the frame.
fn stretched(mut p: Vec<(f64, f64)>, w: f64, h: f64) -> Vec<(f64, f64)> {
    let fold = |f: &dyn Fn(&(f64, f64)) -> f64| {
        p.iter()
            .map(f)
            .fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)))
    };
    let ((x0, x1), (y0, y1)) = (fold(&|p| p.0), fold(&|p| p.1));
    for q in &mut p {
        q.0 = (q.0 - x0) / (x1 - x0).max(1.0e-9) * w;
        q.1 = (q.1 - y0) / (y1 - y0).max(1.0e-9) * h;
    }
    p
}

/// An arrow to the right in a frame: how thick its shaft is and how long
/// its head.
fn arrow(w: f64, h: f64, shaft: f64, head: f64) -> Vec<(f64, f64)> {
    let (a, b) = (h * (1.0 - shaft) / 2.0, h * (1.0 + shaft) / 2.0);
    let x = (w - head).max(0.0);
    vec![
        (0.0, a),
        (x, a),
        (x, 0.0),
        (w, h / 2.0),
        (x, h),
        (x, b),
        (0.0, b),
    ]
}

fn double_arrow(w: f64, h: f64, shaft: f64, head: f64) -> Vec<(f64, f64)> {
    let (a, b) = (h * (1.0 - shaft) / 2.0, h * (1.0 + shaft) / 2.0);
    let head = head.min(w / 2.0);
    vec![
        (0.0, h / 2.0),
        (head, 0.0),
        (head, a),
        (w - head, a),
        (w - head, 0.0),
        (w, h / 2.0),
        (w - head, h),
        (w - head, b),
        (head, b),
        (head, h),
    ]
}

/// A connector that turns: the points it goes through.
fn bent(points: &[(f64, f64)]) -> Vec<Part> {
    let mut o = Outline::polygon(points);
    o.0.pop();
    open(o)
}

fn path(steps: &[Step]) -> Outline {
    Outline(steps.to_vec())
}

/// The parts of a preset shape in its frame, or nothing if it is not known
/// here.
pub fn parts(name: &str, f: &Frame) -> Option<Vec<Part>> {
    use Step::{Close, Cubic, Line, Move, Quad};
    let (w, h) = (f.w, f.h);
    let ss = w.min(h);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let half = |v: f64| v.clamp(0.0, 0.5);
    // The points of a star may reach beyond the ellipse in its frame.
    let star = |n: usize, usual: f64, wide: f64, high: f64| {
        let a = half(f.adj("adj", usual)) * 2.0;
        let mut p = regular(n, w, h, Some(a));
        for q in &mut p {
            *q = (cx + (q.0 - cx) * wide, q.1 * high);
        }
        polygon(&p)
    };
    Some(match name {
        "rect" | "flowChartProcess" | "actionButtonBlank" => whole(Outline::rect(0.0, 0.0, w, h)),
        "roundRect" | "flowChartAlternateProcess" => {
            let r = ss * half(f.adj("adj", 16_667.0));
            whole(corners(0.0, 0.0, w, h, [r; 4]))
        }
        "round1Rect" => {
            let r = ss * half(f.adj("adj", 16_667.0));
            whole(corners(0.0, 0.0, w, h, [0.0, r, 0.0, 0.0]))
        }
        "round2SameRect" | "round2DiagRect" | "snip2SameRect" | "snip2DiagRect" => {
            let a = ss
                * half(f.adj(
                    "adj1",
                    if name == "snip2DiagRect" {
                        0.0
                    } else {
                        16_667.0
                    },
                ));
            let b = ss
                * half(f.adj(
                    "adj2",
                    if name == "snip2DiagRect" {
                        16_667.0
                    } else {
                        0.0
                    },
                ));
            let c = if name.ends_with("SameRect") {
                [a, a, b, b]
            } else {
                [a, b, a, b]
            };
            let sign = if name.starts_with("snip") { -1.0 } else { 1.0 };
            whole(corners(0.0, 0.0, w, h, c.map(|v| v * sign)))
        }
        "snip1Rect" => {
            let r = ss * half(f.adj("adj", 16_667.0));
            whole(corners(0.0, 0.0, w, h, [0.0, -r, 0.0, 0.0]))
        }
        "snipRoundRect" => {
            let (a, b) = (
                ss * half(f.adj("adj1", 16_667.0)),
                ss * half(f.adj("adj2", 16_667.0)),
            );
            whole(corners(0.0, 0.0, w, h, [a, -b, 0.0, 0.0]))
        }
        "ellipse" | "flowChartConnector" => whole(Outline::ellipse(0.0, 0.0, w, h)),
        "flowChartOr" | "flowChartSummingJunction" => {
            let k = std::f64::consts::FRAC_1_SQRT_2;
            let lines = if name == "flowChartOr" {
                [(cx, 0.0, cx, h), (0.0, cy, w, cy)]
            } else {
                let (a, b) = (cx * (1.0 - k), cy * (1.0 - k));
                [(a, b, w - a, h - b), (w - a, b, a, h - b)]
            };
            let mut o = Outline::default();
            for (a, b, c, d) in lines {
                o.0.extend([Move(a, b), Line(c, d)]);
            }
            with_lines(Outline::ellipse(0.0, 0.0, w, h), o)
        }
        "triangle" | "flowChartExtract" => {
            let x = w * f.adj("adj", 50_000.0).clamp(0.0, 1.0);
            polygon(&[(x, 0.0), (w, h), (0.0, h)])
        }
        "flowChartMerge" => polygon(&[(0.0, 0.0), (w, 0.0), (cx, h)]),
        "rtTriangle" => polygon(&[(0.0, 0.0), (w, h), (0.0, h)]),
        "diamond" | "flowChartDecision" => polygon(&[(cx, 0.0), (w, cy), (cx, h), (0.0, cy)]),
        "parallelogram" => {
            let x = (ss * f.adj("adj", 25_000.0).max(0.0)).min(w);
            polygon(&[(x, 0.0), (w, 0.0), (w - x, h), (0.0, h)])
        }
        "flowChartInputOutput" => polygon(&[(w / 5.0, 0.0), (w, 0.0), (w * 0.8, h), (0.0, h)]),
        "trapezoid" => {
            let x = (ss * f.adj("adj", 25_000.0).max(0.0)).min(cx);
            polygon(&[(x, 0.0), (w - x, 0.0), (w, h), (0.0, h)])
        }
        "flowChartManualOperation" => polygon(&[(0.0, 0.0), (w, 0.0), (w * 0.8, h), (w * 0.2, h)]),
        "flowChartManualInput" => polygon(&[(0.0, h / 5.0), (w, 0.0), (w, h), (0.0, h)]),
        "flowChartPunchedCard" => {
            polygon(&[(w / 5.0, 0.0), (w, 0.0), (w, h), (0.0, h), (0.0, h / 5.0)])
        }
        "flowChartOffpageConnector" => {
            polygon(&[(0.0, 0.0), (w, 0.0), (w, h * 0.8), (cx, h), (0.0, h * 0.8)])
        }
        "flowChartPreparation" => polygon(&[
            (w / 5.0, 0.0),
            (w * 0.8, 0.0),
            (w, cy),
            (w * 0.8, h),
            (w / 5.0, h),
            (0.0, cy),
        ]),
        "flowChartCollate" => polygon(&[(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)]),
        "flowChartSort" => with_lines(
            Outline::polygon(&[(cx, 0.0), (w, cy), (cx, h), (0.0, cy)]),
            path(&[Move(0.0, cy), Line(w, cy)]),
        ),
        "flowChartTerminator" => whole(corners(0.0, 0.0, w, h, [ss / 2.0; 4])),
        "flowChartPredefinedProcess" => with_lines(
            Outline::rect(0.0, 0.0, w, h),
            path(&[
                Move(w / 8.0, 0.0),
                Line(w / 8.0, h),
                Move(w * 7.0 / 8.0, 0.0),
                Line(w * 7.0 / 8.0, h),
            ]),
        ),
        "flowChartInternalStorage" => with_lines(
            Outline::rect(0.0, 0.0, w, h),
            path(&[
                Move(w / 8.0, 0.0),
                Line(w / 8.0, h),
                Move(0.0, h / 8.0),
                Line(w, h / 8.0),
            ]),
        ),
        "flowChartDocument" => whole(path(&[
            Move(0.0, 0.0),
            Line(w, 0.0),
            Line(w, h * 0.802),
            Cubic(cx, h * 0.802, cx, h * 1.07, 0.0, h * 0.934),
            Close,
        ])),
        "flowChartDelay" => {
            let mut o = path(&[Move(0.0, 0.0), Line(cx, 0.0)]);
            o.arc(cx, cy, 270.0, 180.0);
            o.0.extend([Line(0.0, h), Close]);
            whole(o)
        }
        "flowChartDisplay" => {
            let mut o = path(&[Move(0.0, cy), Line(w / 6.0, 0.0), Line(w * 5.0 / 6.0, 0.0)]);
            o.arc(w / 6.0, cy, 270.0, 180.0);
            o.0.extend([Line(w / 6.0, h), Close]);
            whole(o)
        }
        "flowChartOnlineStorage" => {
            let mut o = path(&[Move(w / 6.0, 0.0), Line(w, 0.0)]);
            o.arc(w / 6.0, cy, 270.0, -180.0);
            o.0.push(Line(w / 6.0, h));
            o.arc(w / 6.0, cy, 90.0, 180.0);
            o.0.push(Close);
            whole(o)
        }
        "pentagon" => polygon(&stretched(regular(5, w, h, None), w, h)),
        "hexagon" => {
            let x = (ss * f.adj("adj", 25_000.0).max(0.0)).min(cx);
            polygon(&[
                (x, 0.0),
                (w - x, 0.0),
                (w, cy),
                (w - x, h),
                (x, h),
                (0.0, cy),
            ])
        }
        "heptagon" => polygon(&stretched(regular(7, w, h, None), w, h)),
        "octagon" => {
            let r = ss * half(f.adj("adj", 29_289.0));
            whole(corners(0.0, 0.0, w, h, [-r; 4]))
        }
        "decagon" | "dodecagon" => {
            // These stand on a side.
            let n = if name == "decagon" { 10 } else { 12 };
            let first = if n == 10 { 0.0 } else { 15.0_f64.to_radians() };
            let p = (0..n)
                .map(|i| {
                    let t = first + std::f64::consts::TAU * f64::from(i) / f64::from(n);
                    (t.cos(), t.sin())
                })
                .collect();
            polygon(&stretched(p, w, h))
        }
        "star4" => star(4, 12_500.0, 1.0, 1.0),
        "star5" => star(5, 19_098.0, 1.051_46, 1.105_57),
        "star6" => star(6, 28_868.0, 1.154_7, 1.0),
        "star7" => star(7, 34_601.0, 1.025_72, 1.052_1),
        "star8" => star(8, 37_500.0, 1.0, 1.0),
        "star10" => star(10, 42_533.0, 1.051_46, 1.0),
        "star12" => star(12, 37_500.0, 1.0, 1.0),
        "star16" => star(16, 37_500.0, 1.0, 1.0),
        "star24" => star(24, 37_500.0, 1.0, 1.0),
        "star32" => star(32, 37_500.0, 1.0, 1.0),
        "plus" => {
            let a = ss * half(f.adj("adj", 25_000.0));
            polygon(&[
                (a, 0.0),
                (w - a, 0.0),
                (w - a, a),
                (w, a),
                (w, h - a),
                (w - a, h - a),
                (w - a, h),
                (a, h),
                (a, h - a),
                (0.0, h - a),
                (0.0, a),
                (a, a),
            ])
        }
        "rightArrow" | "leftArrow" | "upArrow" | "downArrow" | "leftRightArrow" | "upDownArrow" => {
            let shaft = f.adj("adj1", 50_000.0).clamp(0.0, 1.0);
            let head = ss * f.adj("adj2", 50_000.0).max(0.0);
            let stands = matches!(name, "upArrow" | "downArrow" | "upDownArrow");
            let (l, t) = if stands { (h, w) } else { (w, h) };
            let mut p = if matches!(name, "leftRightArrow" | "upDownArrow") {
                double_arrow(l, t, shaft, head)
            } else {
                arrow(l, t, shaft, head.min(l))
            };
            for q in &mut p {
                *q = match name {
                    "leftArrow" => (w - q.0, q.1),
                    "downArrow" => (q.1, q.0),
                    "upArrow" => (q.1, h - q.0),
                    "upDownArrow" => (q.1, q.0),
                    _ => *q,
                };
            }
            polygon(&p)
        }
        "notchedRightArrow" => {
            let shaft = f.adj("adj1", 50_000.0).clamp(0.0, 1.0);
            let head = (ss * f.adj("adj2", 50_000.0).max(0.0)).min(w);
            let mut p = arrow(w, h, shaft, head);
            p.push((shaft * head, cy));
            polygon(&p)
        }
        "homePlate" => {
            let x = (w - ss * f.adj("adj", 50_000.0).max(0.0)).max(0.0);
            polygon(&[(0.0, 0.0), (x, 0.0), (w, cy), (x, h), (0.0, h)])
        }
        "chevron" => {
            let d = (ss * f.adj("adj", 50_000.0).max(0.0)).min(w);
            polygon(&[
                (0.0, 0.0),
                (w - d, 0.0),
                (w, cy),
                (w - d, h),
                (0.0, h),
                (d, cy),
            ])
        }
        "line" | "straightConnector1" => open(path(&[Move(0.0, 0.0), Line(w, h)])),
        "lineInv" => open(path(&[Move(0.0, h), Line(w, 0.0)])),
        "bentConnector2" => bent(&[(0.0, 0.0), (w, 0.0), (w, h)]),
        "bentConnector3" => {
            let x = w * f.adj("adj1", 50_000.0);
            bent(&[(0.0, 0.0), (x, 0.0), (x, h), (w, h)])
        }
        "bentConnector4" => {
            let (x, y) = (w * f.adj("adj1", 50_000.0), h * f.adj("adj2", 50_000.0));
            bent(&[(0.0, 0.0), (x, 0.0), (x, y), (w, y), (w, h)])
        }
        "bentConnector5" => {
            let (x, y, z) = (
                w * f.adj("adj1", 50_000.0),
                h * f.adj("adj2", 50_000.0),
                w * f.adj("adj3", 50_000.0),
            );
            bent(&[(0.0, 0.0), (x, 0.0), (x, y), (z, y), (z, h), (w, h)])
        }
        "curvedConnector2" => open(path(&[Move(0.0, 0.0), Cubic(cx, 0.0, w, cy, w, h)])),
        "curvedConnector3" => {
            let x = w * f.adj("adj1", 50_000.0);
            open(path(&[
                Move(0.0, 0.0),
                Cubic(x / 2.0, 0.0, x, h / 4.0, x, cy),
                Cubic(x, h * 0.75, (x + w) / 2.0, h, w, h),
            ]))
        }
        "curvedConnector4" | "curvedConnector5" => {
            let (x, y) = (w * f.adj("adj1", 50_000.0), h * f.adj("adj2", 50_000.0));
            let z = if name.ends_with('4') {
                w
            } else {
                w * f.adj("adj3", 50_000.0)
            };
            let mid = (x + z) / 2.0;
            open(path(&[
                Move(0.0, 0.0),
                Cubic(x / 2.0, 0.0, x, y / 4.0, x, y / 2.0),
                Cubic(x, y * 0.75, (x + mid) / 2.0, y, mid, y),
                Cubic((mid + z) / 2.0, y, z, y + (h - y) / 4.0, z, (y + h) / 2.0),
                Cubic(z, h - (h - y) / 4.0, (z + w) / 2.0, h, w, h),
            ]))
        }
        "pie" | "chord" | "flowChartPie" => {
            let (from, to) = match name {
                "chord" => (f.turn("adj1", 45.0), f.turn("adj2", 270.0)),
                _ => (f.turn("adj1", 0.0), f.turn("adj2", 270.0)),
            };
            let swing = (to - from).rem_euclid(360.0);
            let r = from.to_radians();
            let t = (cx * r.sin()).atan2(cy * r.cos());
            let begin = (cx + cx * t.cos(), cy + cy * t.sin());
            let mut o = path(&[Move(begin.0, begin.1)]);
            o.arc(cx, cy, from, swing);
            match name {
                "chord" => {
                    o.0.push(Close);
                    whole(o)
                }
                _ => {
                    o.0.extend([Line(cx, cy), Close]);
                    whole(o)
                }
            }
        }
        "donut" => {
            let d = ss * half(f.adj("adj", 25_000.0));
            let mut o = Outline::ellipse(0.0, 0.0, w, h);
            o.add_ellipse(d, d, w - 2.0 * d, h - 2.0 * d);
            whole(o)
        }
        "blockArc" => {
            let (from, to) = (f.turn("adj1", 180.0), f.turn("adj2", 0.0));
            let d = ss * half(f.adj("adj3", 25_000.0));
            let swing = (to - from).rem_euclid(360.0);
            let on = |deg: f64, rx: f64, ry: f64| {
                let r = deg.to_radians();
                let t = (rx * r.sin()).atan2(ry * r.cos());
                (cx + rx * t.cos(), cy + ry * t.sin())
            };
            let (a, b) = (on(from, cx, cy), on(to, cx - d, cy - d));
            let mut o = path(&[Move(a.0, a.1)]);
            o.arc(cx, cy, from, swing);
            o.0.push(Line(b.0, b.1));
            o.arc(cx - d, cy - d, to, -swing);
            o.0.push(Close);
            whole(o)
        }
        "frame" => {
            let d = ss * half(f.adj("adj1", 12_500.0));
            let mut o = Outline::rect(0.0, 0.0, w, h);
            o.figure(&[(d, d), (w - d, d), (w - d, h - d), (d, h - d)]);
            whole(o)
        }
        "halfFrame" => {
            let (a, b) = (ss * f.adj("adj1", 33_333.0), ss * f.adj("adj2", 33_333.0));
            polygon(&[
                (0.0, 0.0),
                (w, 0.0),
                (w - a * w / h.max(1.0e-9), a),
                (b, a),
                (b, h - b * h / w.max(1.0e-9)),
                (0.0, h),
            ])
        }
        "corner" => {
            let (a, b) = (ss * f.adj("adj1", 50_000.0), ss * f.adj("adj2", 50_000.0));
            polygon(&[
                (0.0, 0.0),
                (b, 0.0),
                (b, h - a),
                (w, h - a),
                (w, h),
                (0.0, h),
            ])
        }
        "diagStripe" => {
            let a = f.adj("adj", 50_000.0).clamp(0.0, 1.0);
            polygon(&[(0.0, h * a), (w * a, 0.0), (w, 0.0), (0.0, h)])
        }
        "plaque" => {
            let r = ss * half(f.adj("adj", 16_667.0));
            let mut o = path(&[Move(0.0, r)]);
            o.arc(r, r, 90.0, -90.0);
            o.0.push(Line(w - r, 0.0));
            o.arc(r, r, 180.0, -90.0);
            o.0.push(Line(w, h - r));
            o.arc(r, r, 270.0, -90.0);
            o.0.push(Line(r, h));
            o.arc(r, r, 0.0, -90.0);
            o.0.push(Close);
            whole(o)
        }
        "teardrop" => {
            let a = f.adj("adj", 100_000.0).clamp(0.0, 2.0);
            let (x, y) = (cx + cx * a, cy - cy * a);
            let mut o = path(&[Move(0.0, cy)]);
            o.arc(cx, cy, 180.0, 90.0);
            o.0.push(Quad((cx + x) / 2.0, 0.0, x, y));
            o.0.push(Quad(w, (cy + y) / 2.0, w, cy));
            o.arc(cx, cy, 0.0, 180.0);
            o.0.push(Close);
            whole(o)
        }
        "heart" => whole(path(&[
            Move(cx, h / 4.0),
            Cubic(w * 0.708_33, -h / 3.0, w * 1.520_83, h / 4.0, cx, h),
            Cubic(-w * 0.520_83, h / 4.0, w * 0.291_67, -h / 3.0, cx, h / 4.0),
            Close,
        ])),
        "wedgeRectCallout" | "wedgeRoundRectCallout" | "wedgeEllipseCallout" => {
            let (x, y) = (
                cx + w * f.adj("adj1", -20_833.0),
                cy + h * f.adj("adj2", 62_500.0),
            );
            if name == "wedgeEllipseCallout" {
                let dir = ((y - cy) * w).atan2((x - cx) * h).to_degrees();
                let on = |deg: f64| {
                    let r = deg.to_radians();
                    (cx + cx * r.cos(), cy + cy * r.sin())
                };
                let (a, b) = (on(dir + 11.0), on(dir - 11.0));
                let mut o = path(&[Move(x, y), Line(a.0, a.1)]);
                // Most of the way round, in steps short enough to look round.
                for i in 1..=68 {
                    let p = on(dir + 11.0 + 338.0 * f64::from(i) / 68.0);
                    o.0.push(Line(p.0, p.1));
                }
                o.0.extend([Line(b.0, b.1), Close]);
                return Some(whole(o));
            }
            let r = if name == "wedgeRoundRectCallout" {
                ss * half(f.adj("adj3", 16_667.0))
            } else {
                0.0
            };
            let (dx, dy) = (x - cx, y - cy);
            let flat = (dx * h).abs() > (dy * w).abs();
            let mut o = Outline::default();
            let sides = [
                (!flat && dy < 0.0, (0.0, 0.0), (w, 0.0), dx >= 0.0),
                (flat && dx > 0.0, (w, 0.0), (w, h), dy >= 0.0),
                (!flat && dy > 0.0, (w, h), (0.0, h), dx < 0.0),
                (flat && dx < 0.0, (0.0, h), (0.0, 0.0), dy < 0.0),
            ];
            for (i, (tip, a, b, late)) in sides.into_iter().enumerate() {
                let len = (b.0 - a.0).hypot(b.1 - a.1).max(1.0e-9);
                let at = |t: f64| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                let begin = at(r / len);
                o.0.push(if i == 0 {
                    Move(begin.0, begin.1)
                } else {
                    Line(begin.0, begin.1)
                });
                if tip {
                    let (p, q) = if late {
                        (at(7.0 / 12.0), at(10.0 / 12.0))
                    } else {
                        (at(2.0 / 12.0), at(5.0 / 12.0))
                    };
                    o.0.extend([Line(p.0, p.1), Line(x, y), Line(q.0, q.1)]);
                }
                let end = at(1.0 - r / len);
                o.0.push(Line(end.0, end.1));
                if r > 0.0 {
                    o.arc_from(end, r, r, 270.0 + 90.0 * i as f64, 90.0);
                }
            }
            o.0.push(Close);
            whole(o)
        }
        "lightningBolt" => {
            let p: Vec<(f64, f64)> = [
                (8472, 0),
                (12_860, 6080),
                (11_050, 6797),
                (16_577, 12_007),
                (14_767, 12_877),
                (21_600, 21_600),
                (10_012, 14_915),
                (12_222, 13_987),
                (5022, 9705),
                (7602, 8382),
                (0, 3890),
            ]
            .map(|(x, y)| (f64::from(x) / 21_600.0 * w, f64::from(y) / 21_600.0 * h))
            .to_vec();
            polygon(&p)
        }
        "noSmoking" => {
            let d = ss * half(f.adj("adj", 18_750.0));
            let mut o = Outline::ellipse(0.0, 0.0, w, h);
            let (rx, ry) = (cx - d, cy - d);
            // Two halves are left open beside the bar, which runs from corner
            // to corner.
            let way = h.atan2(w);
            let far = rx * ry / (rx * way.sin()).hypot(ry * way.cos()).max(1.0e-9);
            let (way, across) = (
                way.to_degrees(),
                (d / 2.0).atan2(far.max(1.0e-9)).to_degrees(),
            );
            for side in [0.0, 180.0] {
                let (a, b) = (side + way - 180.0 + across, side + way - across);
                let r = a.to_radians();
                let t = (rx * r.sin()).atan2(ry * r.cos());
                let begin = (cx + rx * t.cos(), cy + ry * t.sin());
                o.0.push(Move(begin.0, begin.1));
                o.arc_from(begin, rx, ry, a, b - a);
                o.0.push(Close);
            }
            whole(o)
        }
        "mathPlus" => {
            let a = ss * f.adj("adj1", 23_520.0).clamp(0.0, 0.734_9) / 2.0;
            let (l, t) = (w * 0.132_55, h * 0.132_55);
            polygon(&[
                (cx - a, t),
                (cx + a, t),
                (cx + a, cy - a),
                (w - l, cy - a),
                (w - l, cy + a),
                (cx + a, cy + a),
                (cx + a, h - t),
                (cx - a, h - t),
                (cx - a, cy + a),
                (l, cy + a),
                (l, cy - a),
                (cx - a, cy - a),
            ])
        }
        "mathMinus" => {
            let a = h * f.adj("adj1", 23_520.0).clamp(0.0, 1.0) / 2.0;
            let l = w * 0.132_55;
            whole(Outline::rect(l, cy - a, w - 2.0 * l, 2.0 * a))
        }
        "mathEqual" => {
            let a = h * f.adj("adj1", 23_520.0).clamp(0.0, 0.367_45);
            let gap = h * f.adj("adj2", 11_760.0) / 2.0;
            let l = w * 0.132_55;
            let mut o = Outline::rect(l, cy - gap - a, w - 2.0 * l, a);
            o.0.extend(Outline::rect(l, cy + gap, w - 2.0 * l, a).0);
            whole(o)
        }
        "mathDivide" => {
            let a = h * f.adj("adj1", 23_520.0).clamp(0.01, 0.367_45) / 2.0;
            let free = h * 0.734_9 - 2.0 * a;
            let r = (h * f.adj("adj3", 11_760.0).max(0.01)).min(free / 4.0);
            let gap = (h * f.adj("adj2", 5880.0).max(0.0)).min((free - 4.0 * r).max(0.0));
            let l = w * 0.132_55;
            let mut o = Outline::rect(l, cy - a, w - 2.0 * l, 2.0 * a);
            o.add_ellipse(cx - r, cy - a - gap - 2.0 * r, 2.0 * r, 2.0 * r);
            o.add_ellipse(cx - r, cy + a + gap, 2.0 * r, 2.0 * r);
            whole(o)
        }
        "mathMultiply" => {
            let a = ss * f.adj("adj1", 23_520.0).clamp(0.0, 0.519_65) / 2.0;
            let reach = w.hypot(h) * 0.259_83;
            let dir = h.atan2(w);
            let mut p = Vec::new();
            // Four arms, each with two corners, and the corners between them.
            for t in [dir, std::f64::consts::PI - dir] {
                p.push(t);
                p.push(t + std::f64::consts::PI);
            }
            p.sort_by(f64::total_cmp);
            let mut points = Vec::new();
            for (i, t) in p.iter().enumerate() {
                let next = p[(i + 1) % 4] + if i == 3 { std::f64::consts::TAU } else { 0.0 };
                let (s, c) = t.sin_cos();
                points.push((cx + reach * c + a * s, cy + reach * s - a * c));
                points.push((cx + reach * c - a * s, cy + reach * s + a * c));
                let half = (next - t) / 2.0;
                let d = a / half.sin().max(1.0e-6);
                let (s, c) = (t + half).sin_cos();
                points.push((cx + d * c, cy + d * s));
            }
            polygon(&points)
        }
        "wave" | "doubleWave" | "flowChartPunchedTape" => {
            let a = h * f
                .adj(
                    "adj1",
                    match name {
                        "wave" => 12_500.0,
                        "doubleWave" => 6250.0,
                        _ => 10_000.0,
                    },
                )
                .clamp(0.0, 0.2);
            let waves = if name == "doubleWave" { 2 } else { 1 };
            // The upper edge may stand aside from the lower one.
            let aside = 2.0 * w * f.adj("adj2", 0.0).clamp(-0.1, 0.1);
            let wide = w - aside.abs();
            let (above, below) = ((-aside).max(0.0), aside.max(0.0));
            let len = wide / f64::from(waves);
            let k = a * 10.0 / 3.0;
            let mut o = path(&[Move(above, a)]);
            for i in 0..waves {
                let x = above + len * f64::from(i);
                o.0.push(Cubic(
                    x + len / 3.0,
                    a - k,
                    x + len * 2.0 / 3.0,
                    a + k,
                    x + len,
                    a,
                ));
            }
            o.0.push(Line(below + wide, h - a));
            for i in (0..waves).rev() {
                let x = below + len * f64::from(i);
                o.0.push(Cubic(
                    x + len * 2.0 / 3.0,
                    h - a + k,
                    x + len / 3.0,
                    h - a - k,
                    x,
                    h - a,
                ));
            }
            o.0.push(Close);
            whole(o)
        }
        _ => return crate::figures::parts(name, f),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use kheru_ooxml::drawing::PRESETS as NAMES;

    /// Apart from callouts, a shape stays in its frame.
    #[test]
    fn shapes_stay_in_their_frames() {
        // Callouts, and some whose corners reach out in PowerPoint too.
        let free = [
            "allout",
            "swooshArrow",
            "CircularArrow",
            "circularArrow",
            "mathNotEqual",
        ];
        for name in NAMES {
            for (w, h) in [(200.0, 100.0), (60.0, 180.0)] {
                let f = Frame { w, h, adjust: &[] };
                for part in parts(name, &f).expect(name) {
                    let mut at = (0.0, 0.0);
                    for s in &part.outline.0 {
                        let end = match *s {
                            Step::Move(x, y)
                            | Step::Line(x, y)
                            | Step::Quad(.., x, y)
                            | Step::Cubic(.., x, y) => (x, y),
                            Step::Close => at,
                        };
                        at = end;
                        let slack = if free.iter().any(|f| name.contains(f)) {
                            100.0
                        } else if *name == "cloud" {
                            6.0
                        } else {
                            1.0
                        };
                        assert!(
                            end.0 > -slack
                                && end.1 > -slack
                                && end.0 < w + slack
                                && end.1 < h + slack,
                            "{name} {w}x{h}: {end:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn wild_adjustments_do_no_harm() {
        for name in NAMES {
            for v in [f64::NAN, -1.0e12, 1.0e12, f64::INFINITY] {
                let adjust: Vec<(String, f64)> =
                    ["adj", "adj1", "adj2", "adj3", "adj4", "adj5", "adj8"]
                        .map(|n| (n.to_owned(), v))
                        .to_vec();
                for (w, h) in [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)] {
                    let _ = parts(
                        name,
                        &Frame {
                            w,
                            h,
                            adjust: &adjust,
                        },
                    );
                }
            }
        }
    }
}
