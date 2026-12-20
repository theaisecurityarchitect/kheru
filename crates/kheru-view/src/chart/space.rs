//! Charts in space: bars, lines, areas, surfaces and pies with a depth.
//! How they are turned, how large they get and how light falls on them was
//! measured on pictures PowerPoint drew.

use kheru_ooxml::{Element, ns};

use super::{
    Area, Axis, Drawing, Group, Kind, MAX_LABELS, MAX_TICKS, Series, Stack, axes, c, num, on, val,
    wrapped,
};
use crate::canvas::{Matrix, Outline, Rgba, Step};
use crate::number::show;
use crate::style::{Fill, Line, fill_of};
use crate::text::{self, Span};

type Point = [f64; 3];

/// How a chart is turned, from `c:view3D`.
#[derive(Debug, Clone, Copy)]
struct Turn {
    /// Upwards and around, in radians.
    x: f64,
    y: f64,
    /// Lines into the depth all run the same way, and the front is not
    /// turned at all.
    slant: bool,
    /// Half the angle the view takes in from bottom to top; 0 without
    /// perspective.
    sees: f64,
    height: Option<f64>,
    depth: Option<f64>,
}

impl Turn {
    fn of(chart: &Element) -> Self {
        let el = c(chart, "view3D");
        let get = |n: &str, usual: f64, low: f64, high: f64| {
            let v = el.and_then(|e| num(e, n)).filter(|v| v.is_finite());
            v.unwrap_or(usual).clamp(low, high)
        };
        let share = |n: &str, low: f64, high: f64| {
            let v = el.and_then(|e| num(e, n)).filter(|v| v.is_finite())?;
            Some(v.clamp(low, high) / 100.0)
        };
        Self {
            x: get("rotX", 15.0, -90.0, 90.0).to_radians(),
            y: get("rotY", 20.0, 0.0, 360.0).to_radians(),
            slant: el.and_then(|e| on(e, "rAngAx")) != Some(false),
            sees: (get("perspective", 30.0, 0.0, 240.0) / 4.0).to_radians(),
            height: share("hPercent", 5.0, 500.0),
            depth: share("depthPercent", 20.0, 2000.0),
        }
    }
}

/// How points in space lie on the slide. The box around a chart has its
/// middle at zero; the front is at the end of the third number.
#[derive(Debug, Clone)]
struct View {
    turn: Turn,
    /// Where the front is.
    front: f64,
    /// How far away the eye is, if there is perspective.
    away: Option<f64>,
    eye: Point,
    scale: f64,
    shift: (f64, f64),
}

fn minus(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// What stands upright on a face, one long.
fn upright(a: Point, b: Point) -> Point {
    let n = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let l = dot(n, n).sqrt().max(1.0e-300);
    n.map(|v| v / l)
}

impl View {
    /// Sees all of these points, as large as they fit into the area.
    fn new(turn: Turn, front: f64, points: &[Point], (x, y, w, h): Area) -> Self {
        let mut view = Self {
            turn,
            front,
            away: None,
            eye: [0.0; 3],
            scale: 1.0,
            shift: (0.0, 0.0),
        };
        let far = 1.0e6;
        if turn.slant {
            view.eye = [turn.y.sin() * far, turn.x.sin() * far, far];
        } else {
            if turn.sees > 0.0 {
                // As near as it can be with everything in sight.
                let up = turn.sees.tan();
                let across = up * w / h.max(1.0e-6);
                let sees = |away: f64| {
                    points.iter().all(|p| {
                        let [x, y, z] = view.turned(*p);
                        let left = away - z;
                        left > 1.0e-6 && y.abs() <= up * left && x.abs() <= across * left
                    })
                };
                let size = points.iter().map(|p| dot(*p, *p)).fold(0.0, f64::max);
                let (mut low, mut high) = (1.0e-3, 1.0e4 * (1.0 + size.sqrt()));
                for _ in 0..60 {
                    let mid = (low * high).sqrt();
                    if sees(mid) { high = mid } else { low = mid }
                }
                view.away = Some(high);
            }
            let away = view.away.unwrap_or(far);
            let (sx, cx) = turn.x.sin_cos();
            let (sy, cy) = turn.y.sin_cos();
            view.eye = [sy * cx * away, sx * away, cy * cx * away];
        }
        let (mut a, mut b) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
        for p in points {
            let p = view.at(*p);
            a = (a.0.min(p.0), a.1.min(p.1));
            b = (b.0.max(p.0), b.1.max(p.1));
        }
        let size = ((b.0 - a.0).max(1.0e-9), (b.1 - a.1).max(1.0e-9));
        view.scale = (w / size.0).min(h / size.1);
        view.shift = (
            x + w / 2.0 - (a.0 + b.0) / 2.0 * view.scale,
            y + h / 2.0 - (a.1 + b.1) / 2.0 * view.scale,
        );
        view
    }

    /// A direction or point as the eye sees it: across, up, and towards it.
    fn turned(&self, [x, y, z]: Point) -> Point {
        let (sx, cx) = self.turn.x.sin_cos();
        let (sy, cy) = self.turn.y.sin_cos();
        let deep = x * sy + z * cy;
        [x * cy - z * sy, y * cx - deep * sx, y * sx + deep * cx]
    }

    /// Where a point lies on the slide.
    fn at(&self, p: Point) -> (f64, f64) {
        let (x, y) = if self.turn.slant {
            let back = self.front - p[2];
            (
                p[0] + back * self.turn.y.sin(),
                p[1] + back * self.turn.x.sin(),
            )
        } else {
            let [x, y, z] = self.turned(p);
            let by = self.away.map_or(1.0, |a| a / (a - z).max(1.0e-6));
            (x * by, y * by)
        };
        (self.shift.0 + x * self.scale, self.shift.1 - y * self.scale)
    }

    /// Whether a face at this point, looking this way, is seen.
    fn sees(&self, at: Point, way: Point) -> bool {
        dot(way, minus(self.eye, at)) > 1.0e-9
    }

    /// The places from the farthest to the nearest along one direction.
    fn order(&self, axis: usize, places: &[f64]) -> Vec<usize> {
        let mut list: Vec<usize> = (0..places.len()).collect();
        let far = |i: &usize| (places[*i] - self.eye[axis]).abs();
        list.sort_by(|a, b| far(b).total_cmp(&far(a)));
        list
    }

    /// The side the light comes from: the one that is looked at.
    fn bright(&self) -> (f64, f64) {
        let (sin, cos) = self.turn.y.sin_cos();
        (
            if sin < 0.0 && !self.turn.slant {
                -1.0
            } else {
                1.0
            },
            if cos < 0.0 { -1.0 } else { 1.0 },
        )
    }

    /// How light boxes, areas and lines are.
    fn shine(&self, way: Point) -> f64 {
        let (x, z) = self.bright();
        0.39 + 0.754 * dot(way, [0.324 * x, 0.49, 0.81 * z]).max(0.0)
    }

    /// How light the pieces of a surface are.
    fn glow(&self, way: Point) -> f64 {
        let (x, z) = self.bright();
        0.35 + dot(way, [0.41 * x, 0.38, 0.42 * z]).max(0.0)
    }

    /// How light pies are.
    fn light(&self, way: Point) -> f64 {
        let [x, y, z] = self.turned(way);
        0.39 + 0.754 * ((-x + y + z) / 3.0_f64.sqrt()).max(0.0)
    }
}

/// A fill with light or shadow on it.
fn lit(fill: &Fill, by: f64) -> Fill {
    let f = |[r, g, b, a]: Rgba| -> Rgba {
        let f = |v: u8| (f64::from(v) * by).round().clamp(0.0, 255.0) as u8;
        [f(r), f(g), f(b), a]
    };
    let mut fill = fill.clone();
    match &mut fill {
        Fill::Solid(color) => *color = f(*color),
        Fill::Linear { stops, .. } | Fill::Path { stops, .. } => {
            for s in stops {
                s.1 = f(s.1);
            }
        }
        Fill::Pattern { fore, back, .. } => {
            *fore = f(*fore);
            *back = f(*back);
        }
        _ => {}
    }
    fill
}

/// A box, a cylinder, or what is left of a pyramid or a cone.
struct Body<'f> {
    /// Its middle across and in the depth, and half its size there.
    middle: (f64, f64),
    half: (f64, f64),
    /// Along the values: where it begins and ends, and how much of its size
    /// it has there.
    from: (f64, f64),
    to: (f64, f64),
    round: bool,
    flat: bool,
    fill: &'f Fill,
    line: Option<&'f Line>,
}

impl Drawing<'_, '_, '_, '_> {
    /// Draws a flat face.
    fn face(&mut self, view: &View, points: &[Point], fill: &Fill, line: Option<&Line>) {
        let seen: Vec<(f64, f64)> = points.iter().map(|p| view.at(*p)).collect();
        self.flat_face(&seen, fill, line, true);
    }

    /// `seal` closes the fine gaps between faces that touch.
    fn flat_face(&mut self, seen: &[(f64, f64)], fill: &Fill, line: Option<&Line>, seal: bool) {
        let (mut a, mut b) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
        for p in seen {
            a = (a.0.min(p.0), a.1.min(p.1));
            b = (b.0.max(p.0), b.1.max(p.1));
        }
        if !(a.0.is_finite() && a.1.is_finite() && b.0.is_finite() && b.1.is_finite()) {
            return;
        }
        let mut o = Outline::default();
        for (i, p) in seen.iter().enumerate() {
            let p = (p.0 - a.0, p.1 - a.1);
            o.0.push(if i == 0 {
                Step::Move(p.0, p.1)
            } else {
                Step::Line(p.0, p.1)
            });
        }
        o.0.push(Step::Close);
        let m = self.m.then_inner(Matrix::shift(a.0, a.1));
        self.page.chart_fill(&o, &m, fill, b.0 - a.0, b.1 - a.1, "");
        if let Some(l) = line {
            self.page.chart_line(&o, &m, l);
        } else if seal
            && matches!(fill, Fill::Solid(c) if c[3] == 255)
            && let Some(mut l) = self.number.thin(&self.page.look)
        {
            l.fill = fill.clone();
            l.pen.width = 0.25;
            self.page.chart_line(&o, &m, &l);
        }
    }

    fn body(&mut self, view: &View, b: &Body) {
        let wide = (view.scale * b.half.0.max(b.half.1)).min(400.0);
        let count = if b.round {
            (wide * 2.0).clamp(12.0, 72.0) as usize
        } else {
            4
        };
        // The outline of a cut across, and how it is seen from there.
        let cut: Vec<(f64, f64)> = (0..count)
            .map(|i| {
                if b.round {
                    let (s, c) = (i as f64 / count as f64 * std::f64::consts::TAU).sin_cos();
                    (c, s)
                } else {
                    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)][i]
                }
            })
            .collect();
        let place = |u: f64, along: f64, z: f64| {
            if b.flat { [along, u, z] } else { [u, along, z] }
        };
        let corner = |i: usize, (along, size): (f64, f64)| {
            let p = cut[i % count];
            place(
                b.middle.0 + p.0 * b.half.0 * size,
                along,
                b.middle.1 + p.1 * b.half.1 * size,
            )
        };
        let middle = place(b.middle.0, (b.from.0 + b.to.0) / 2.0, b.middle.1);
        let side = |i: usize| -> (Vec<Point>, Point, bool) {
            let q = [
                corner(i, b.from),
                corner(i + 1, b.from),
                corner(i + 1, b.to),
                corner(i, b.to),
            ];
            let mut way = upright(minus(q[2], q[0]), minus(q[3], q[1]));
            let mid = [0, 1, 2].map(|k| (q[0][k] + q[1][k] + q[2][k] + q[3][k]) / 4.0);
            if dot(way, minus(mid, middle)) < 0.0 {
                way = way.map(|v| -v);
            }
            (q.to_vec(), way, view.sees(mid, way))
        };
        let sides: Vec<_> = (0..count).map(side).collect();
        // Round ones begin where the first side comes into sight.
        let begin = (0..count)
            .find(|i| sides[*i].2 && !sides[(i + count - 1) % count].2)
            .unwrap_or(0);
        for k in 0..count {
            let i = (begin + k) % count;
            let (q, way, seen) = &sides[i];
            if !seen {
                continue;
            }
            if b.round {
                let (next, _, more) = &sides[(i + 1) % count];
                let mut q = q.clone();
                // The next one lies over the end of this one.
                if *more && k + 1 < count {
                    (q[1], q[2]) = (next[1], next[2]);
                }
                let fill = lit(b.fill, view.shine(*way));
                let seen: Vec<_> = q.iter().map(|p| view.at(*p)).collect();
                self.flat_face(&seen, &fill, None, false);
            } else {
                self.face(view, q, &lit(b.fill, view.shine(*way)), b.line);
            }
        }
        for (end, sign) in [(b.from, b.from.0 - b.to.0), (b.to, b.to.0 - b.from.0)] {
            if end.1 <= 1.0e-6 {
                continue;
            }
            let sign = if sign < 0.0 { -1.0 } else { 1.0 };
            let way = place(0.0, sign, 0.0);
            if view.sees(place(b.middle.0, end.0, b.middle.1), way) {
                let q: Vec<Point> = (0..count).map(|i| corner(i, end)).collect();
                self.face(view, &q, &lit(b.fill, view.shine(way)), b.line);
            }
        }
    }

    /// The axis of a surface; its steps are the bands.
    fn bands(&self, plot: &Element, g: &Group) -> Option<(f64, f64, f64)> {
        let mut list = axes(plot);
        let axis = list.iter_mut().find(|a| a.values)?;
        let cats = g.series.iter().map(|s| s.values.len()).max()?.max(2) as f64;
        let share = (g.series.len() as f64 / cats).max(0.6);
        let tall = self.h * 0.7 * share;
        let size = self.style(Some(axis.el), 10.0).size;
        let mut range: Option<(f64, f64)> = None;
        for v in g.series.iter().flat_map(|s| s.values.iter().flatten()) {
            let (a, b) = range.unwrap_or((*v, *v));
            range = Some((a.min(*v), b.max(*v)));
        }
        let (low, high) = range?;
        axis.settle(low, high, (tall / (size * 1.35)).clamp(2.0, 10.0), 0.0);
        Some((axis.low, axis.high, axis.step))
    }

    fn band_fill(&self, g: &Group, i: usize, count: usize) -> Fill {
        let own = c(g.el, "bandFmts").and_then(|f| {
            f.children_named(ns::C, "bandFmt")
                .find(|b| num(b, "idx") == Some(i as f64))
        });
        match own.and_then(|b| c(b, "spPr")).and_then(fill_of) {
            Some(f) => self.page.look.fill(f, None),
            None => {
                let color = self.number.color(&self.page.look, i, count);
                self.number.fill(&self.page.look, color)
            }
        }
    }

    /// What the legend of a surface says: its bands from the top.
    pub(super) fn band_names(&self, plot: &Element, g: &Group) -> Vec<(String, Fill)> {
        let Some((low, high, step)) = self.bands(plot, g) else {
            return Vec::new();
        };
        let count = (((high - low) / step).round().max(1.0) as usize).min(MAX_TICKS);
        let code = g.series.first().map_or("General", |s| s.code.as_str());
        let list = axes(plot);
        let code = list
            .iter()
            .find(|a| a.values)
            .map_or_else(|| code.to_owned(), |a| self.axis_code(a, code));
        let name = |v: f64| {
            show(
                if v.abs() < step * 1.0e-9 { 0.0 } else { v },
                &code,
                self.signs,
            )
        };
        (0..count)
            .rev()
            .map(|i| {
                let from = low + step * i as f64;
                (
                    format!("{}-{}", name(from), name(from + step)),
                    lit(&self.band_fill(g, i, count), 0.87),
                )
            })
            .collect()
    }

    /// Bars, lines, areas and surfaces.
    pub(super) fn space(&mut self, chart: &Element, plot: &Element, groups: &[Group], area: Area) {
        let turn = Turn::of(chart);
        let mut all = axes(plot);
        let flat = groups.iter().any(|g| g.kind == Kind::Bar && g.flat);
        let surface = groups.iter().find(|g| g.kind == Kind::Surface);
        let cats = groups
            .iter()
            .flat_map(|g| &g.series)
            .map(|s| s.values.len().max(s.labels.len()))
            .max()
            .unwrap_or(0)
            .max(1);
        // From edge to edge, or each in the middle of its place.
        let edge = groups
            .iter()
            .all(|g| matches!(g.kind, Kind::Area | Kind::Surface));

        // What stands behind what: one row for each, or one for all.
        struct Row<'g, 'e> {
            g: &'g Group<'e>,
            series: Vec<&'g Series<'e>>,
        }
        let mut rows: Vec<Row> = Vec::new();
        let mut three = false;
        for g in groups {
            let own = match g.kind {
                Kind::Bar => val(g.el, "grouping") == Some("standard"),
                _ => g.stack == Stack::No,
            };
            if own {
                three = true;
                rows.extend(g.series.iter().map(|s| Row { g, series: vec![s] }));
            } else {
                rows.push(Row {
                    g,
                    series: g.series.iter().collect(),
                });
            }
        }
        if rows.is_empty() {
            return;
        }
        let gap = |g: &Group, n: &str| num(g.el, n).unwrap_or(150.0).clamp(0.0, 500.0) / 100.0;
        let thick = |r: &Row| {
            let side = if r.g.stack == Stack::No {
                r.series.len().max(1) as f64
            } else {
                1.0
            };
            1.0 / (side + gap(r.g, "gapWidth"))
        };
        let spread = turn.depth.unwrap_or(1.0);
        let each = if three {
            spread
        } else {
            thick(&rows[0]) * (1.0 + gap(rows[0].g, "gapDepth")) * spread
        };
        let deep = each * rows.len() as f64;

        // The values.
        let values = all.iter().position(|a| a.values);
        let mut range: Option<(f64, f64)> = None;
        let mut widen = |v: f64| {
            let (a, b) = range.unwrap_or((v, v));
            range = Some((a.min(v), b.max(v)));
        };
        for g in groups {
            if g.stack == Stack::Percent {
                let below = g.series.iter().flat_map(|s| s.values.iter().flatten());
                widen(if below.clone().any(|v| *v < 0.0) {
                    -1.0
                } else {
                    0.0
                });
                widen(1.0);
                continue;
            }
            for i in 0..cats {
                let (mut up, mut down) = (0.0, 0.0);
                for v in g.series.iter().filter_map(|s| s.values.get(i).copied()?) {
                    if g.stack == Stack::No {
                        widen(v);
                    } else if v > 0.0 {
                        up += v;
                    } else {
                        down += v;
                    }
                }
                if g.stack != Stack::No || matches!(g.kind, Kind::Bar | Kind::Area) {
                    widen(up);
                    widen(down);
                }
            }
        }
        let names: Vec<String> = {
            let found = |i: usize| {
                groups
                    .iter()
                    .flat_map(|g| &g.series)
                    .find_map(|s| s.labels.get(i).filter(|l| !l.is_empty()))
                    .cloned()
            };
            let any = (0..cats).any(|i| found(i).is_some());
            (0..cats)
                .map(|i| {
                    found(i)
                        .filter(|_| any)
                        .unwrap_or_else(|| (i + 1).to_string())
                })
                .collect()
        };
        let code = values.map_or_else(String::new, |i| {
            let percent = groups.iter().any(|g| g.stack == Stack::Percent);
            let source = groups
                .iter()
                .flat_map(|g| &g.series)
                .map(|s| s.code.clone())
                .next()
                .unwrap_or_default();
            self.axis_code(&all[i], if percent { "0%" } else { &source })
        });

        // The room, without what is written around.
        let given = c(plot, "layout").and_then(|l| c(l, "manualLayout"));
        let (x, y, w, h) = given.map_or(area, |l| {
            let of = |n: &str, usual: f64| {
                let v = num(l, n).filter(|v| v.is_finite());
                v.unwrap_or(usual).clamp(0.0, 1.0)
            };
            (
                of("x", 0.0) * self.w,
                of("y", 0.0) * self.h,
                of("w", 1.0) * self.w,
                of("h", 1.0) * self.h,
            )
        });
        let margin = 8.3_f64.min(w * 0.05).min(h * 0.05);
        let cat = all
            .iter()
            .position(|a| !a.values && a.el.local() != "serAx");
        let (up_axis, low_axis) = if flat { (cat, values) } else { (values, cat) };
        let shown = |i: Option<usize>, all: &[Axis]| {
            i.filter(|i| all[*i].shown && val(all[*i].el, "tickLblPos") != Some("none"))
        };
        let on_right = !turn.slant && turn.y.cos() < 0.0;
        let mut view;
        let mut tries = 0;
        let size = loop {
            // First with a guess at the labels, then with the true ones.
            let mut box_ = (x + margin, y + margin, w - 2.0 * margin, h - 2.0 * margin);
            if let Some(i) = shown(up_axis, &all) {
                let look = self.style(Some(all[i].el), 10.0);
                let wide = if flat {
                    let names = names.iter().take(500);
                    names.map(|n| text::width(&look, n)).fold(0.0, f64::max)
                } else if tries == 0 {
                    look.size * 1.2
                } else {
                    let ticks = all[i].ticks();
                    let each = ticks
                        .iter()
                        .map(|v| show(v / all[i].unit, &code, self.signs));
                    each.map(|t| text::width(&look, &t)).fold(0.0, f64::max)
                };
                let used = (wide + look.size * 0.4).min(w * 0.4);
                box_.2 -= used;
                if !on_right {
                    box_.0 += used;
                }
            }
            if let Some(i) = shown(low_axis, &all) {
                let below = flat || range.is_none_or(|r| r.0 >= 0.0);
                if below || val(all[i].el, "tickLblPos") == Some("low") {
                    box_.3 -= self.style(Some(all[i].el), 10.0).size * 1.3;
                }
            }
            for (i, upright) in [(up_axis, true), (low_axis, false)] {
                let Some(axis) = i.map(|i| &all[i]).filter(|a| a.shown) else {
                    continue;
                };
                let title = self.heading(c(axis.el, "title"), true);
                let used = title.map_or(0.0, |(_, l)| l.size * 1.17 + 9.0)
                    + self.units(axis).map_or(0.0, |(_, l)| l.size * 1.5);
                if upright {
                    box_.2 -= used;
                    if !on_right {
                        box_.0 += used;
                    }
                } else {
                    box_.3 -= used;
                }
            }
            box_.2 = box_.2.max(1.0);
            box_.3 = box_.3.max(1.0);
            let along = cats as f64;
            let ratio = turn.height.unwrap_or(box_.3 / box_.2).clamp(0.01, 100.0);
            let by = if three { (deep / along).max(0.6) } else { 1.0 };
            let size = if flat {
                [along / (ratio * by), along, deep]
            } else {
                [along, along * ratio * by, deep]
            };
            let [a, b, d] = size.map(|v| v / 2.0);
            let corners: Vec<Point> = (0..8)
                .map(|i| {
                    let sign = |bit: usize| if i & bit == 0 { -1.0 } else { 1.0 };
                    [a * sign(1), b * sign(2), d * sign(4)]
                })
                .collect();
            view = View::new(turn, d, &corners, box_);
            if let Some(i) = values {
                let look = self.style(Some(all[i].el), 10.0);
                let room = if flat {
                    size[0] * view.scale / (look.size * 4.0)
                } else {
                    size[1] * view.scale / (look.size * 1.35)
                };
                let (low, high) = range.unwrap_or((0.0, 1.0));
                all[i].settle(low, high, room.clamp(2.0, 10.0), 0.0);
                if let Some((low, high, step)) = surface.and_then(|g| self.bands(plot, g)) {
                    (all[i].low, all[i].high, all[i].step) = (low, high, step);
                }
            }
            tries += 1;
            if tries == 2 {
                break size;
            }
        };
        let Some(axis) = values.map(|i| all[i].clone()) else {
            return;
        };
        self.unit = axis.unit;
        let half = size.map(|v| v / 2.0);
        let turned = cat.is_some_and(|i| all[i].reversed);
        let long = if flat { size[0] } else { size[1] };
        let along = |v: f64| (axis.at(v).clamp(0.0, 1.0) - 0.5) * long;
        let cat_at = |i: f64| {
            let t = if edge && cats > 1 {
                i / (cats as f64 - 1.0)
            } else {
                (i + 0.5) / cats as f64
            };
            (if turned { 0.5 - t } else { t - 0.5 }) * cats as f64
        };
        let turned_rows = all.iter().any(|a| a.el.local() == "serAx" && a.reversed);
        let row_at = |r: usize| {
            let t = (r as f64 + 0.5) * each;
            if turned_rows {
                t - half[2]
            } else {
                half[2] - t
            }
        };

        // Walls, the floor and the lines on them. They stand where they are
        // behind everything.
        let back = if view.eye[2] >= 0.0 {
            -half[2]
        } else {
            half[2]
        };
        let beside = if view.eye[0] >= 0.0 {
            -half[0]
        } else {
            half[0]
        };
        let near = (-beside, -back);
        let floor = -half[1];
        let walls = [
            (
                "backWall",
                vec![
                    [-half[0], floor, back],
                    [half[0], floor, back],
                    [half[0], half[1], back],
                    [-half[0], half[1], back],
                ],
            ),
            (
                "sideWall",
                vec![
                    [beside, floor, -half[2]],
                    [beside, floor, half[2]],
                    [beside, half[1], half[2]],
                    [beside, half[1], -half[2]],
                ],
            ),
            (
                "floor",
                vec![
                    [-half[0], floor, -half[2]],
                    [half[0], floor, -half[2]],
                    [half[0], floor, half[2]],
                    [-half[0], floor, half[2]],
                ],
            ),
        ];
        for (name, points) in &walls {
            let props = c(chart, name).and_then(|e| c(e, "spPr"));
            let fill = match props.and_then(fill_of) {
                Some(f) => self.page.look.fill(f, None),
                None => self
                    .number
                    .field(&self.page.look)
                    .map_or(Fill::None, Fill::Solid),
            };
            let line = props
                .and_then(|p| p.child(ns::A, "ln"))
                .and_then(|l| self.page.look.line(&[l], None));
            if fill != Fill::None || line.is_some() {
                self.face(&view, points, &fill, line.as_ref());
            }
        }
        let strokes = |this: &mut Self, lines: &[[Point; 2]], line: &Line| {
            let mut o = Outline::default();
            for [a, b] in lines {
                let (a, b) = (view.at(*a), view.at(*b));
                o.0.extend([Step::Move(a.0, a.1), Step::Line(b.0, b.1)]);
            }
            if !o.0.is_empty() {
                this.page.chart_line(&o, &this.m, line);
            }
        };
        for a in &all {
            for kind in ["minorGridlines", "majorGridlines"] {
                let Some(line) = c(a.el, kind).and_then(|g| self.thin(c(g, "spPr"))) else {
                    continue;
                };
                let mut lines = Vec::new();
                if a.el.local() == "serAx" {
                    for r in 0..=rows.len().min(MAX_TICKS) {
                        let z = half[2] - each * r as f64;
                        lines.push([[-half[0], floor, z], [half[0], floor, z]]);
                        lines.push([[beside, floor, z], [beside, half[1], z]]);
                    }
                    strokes(self, &lines, &line);
                    continue;
                }
                let places: Vec<f64> = if a.values {
                    let mut a = a.clone();
                    if kind == "minorGridlines" && a.log.is_none() {
                        a.step = num(a.el, "minorUnit")
                            .filter(|s| *s > 0.0 && *s < a.step)
                            .unwrap_or(a.step / 5.0);
                    }
                    a.ticks().iter().map(|v| along(*v)).collect()
                } else {
                    let parts = if kind == "minorGridlines" { 2 } else { 1 };
                    let count = (cats * parts).min(MAX_TICKS);
                    let wide = cats as f64;
                    (0..=count)
                        .map(|i| i as f64 / (cats * parts) as f64 * wide - wide / 2.0)
                        .collect()
                };
                for at in places {
                    if a.values == flat {
                        // Upright on the back wall and across the floor.
                        lines.push([[at, floor, back], [at, half[1], back]]);
                        lines.push([[at, floor, -half[2]], [at, floor, half[2]]]);
                    } else {
                        lines.push([[-half[0], at, back], [half[0], at, back]]);
                        lines.push([[beside, at, -half[2]], [beside, at, half[2]]]);
                    }
                }
                strokes(self, &lines, &line);
            }
        }

        // Where the axes stand.
        let up_x = {
            let a = low_axis.map(|i| &all[i]);
            let turned = a.is_some_and(|a| a.reversed);
            let over = up_axis
                .and_then(|i| val(all[i].el, "crosses"))
                .is_some_and(|v| v == "max");
            if turned != over { half[0] } else { -half[0] }
        };
        let middle = view.at([0.0; 3]).0;
        let off = |z: f64| (view.at([up_x, 0.0, z]).0 - middle).abs();
        let up_z = if off(half[2]) >= off(-half[2]) {
            half[2]
        } else {
            -half[2]
        };
        let zero = along(axis.zero());
        let low_y = if flat { floor } else { zero };
        if let Some(a) = low_axis.map(|i| &all[i]).filter(|a| a.shown)
            && let Some(line) = self.thin(c(a.el, "spPr"))
        {
            let mut lines = vec![
                [[-half[0], floor, near.1], [half[0], floor, near.1]],
                [[near.0, floor, -half[2]], [near.0, floor, half[2]]],
            ];
            if low_y > floor + 1.0e-9 {
                lines.push([[-half[0], low_y, near.1], [half[0], low_y, near.1]]);
            }
            strokes(self, &lines, &line);
        }
        if let Some(a) = up_axis.map(|i| &all[i]).filter(|a| a.shown)
            && let Some(line) = self.thin(c(a.el, "spPr"))
        {
            let lines = [[[up_x, floor, up_z], [up_x, half[1], up_z]]];
            strokes(self, &lines, &line);
        }

        // Everything in its order, the farthest first.
        let mut labels: Vec<(String, (f64, f64), Span)> = Vec::new();
        let depths: Vec<f64> = (0..rows.len()).map(row_at).collect();
        let places: Vec<f64> = (0..cats).map(|i| cat_at(i as f64)).collect();
        let across = usize::from(flat);
        if let Some(g) = surface {
            let depths: Vec<f64> = (0..g.series.len())
                .map(|j| {
                    let last = (g.series.len() as f64 - 1.0).max(1.0);
                    let t = j as f64 / last * size[2];
                    if turned_rows {
                        t - half[2]
                    } else {
                        half[2] - t
                    }
                })
                .collect();
            self.surface(&view, g, &axis, &places, &depths, &along);
        }
        for r in view.order(2, &depths) {
            let row = &rows[r];
            let g = row.g;
            if self.page.canvas.late() {
                return;
            }
            let part = 1.0 / (1.0 + gap(g, "gapDepth"));
            let z = (depths[r], each * part / 2.0);
            let vary = g.series.len() == 1 && on(g.el, "varyColors") == Some(true);
            match g.kind {
                Kind::Bar => {
                    let wide = thick(row);
                    let count = row.series.len() as f64;
                    let coned = |i: usize| -> f64 {
                        // Cones of a stack share one tip.
                        let sum: f64 = row
                            .series
                            .iter()
                            .filter_map(|s| s.values.get(i).copied()?)
                            .map(f64::abs)
                            .sum();
                        if sum > 0.0 { sum } else { 1.0 }
                    };
                    for i in view.order(across, &places) {
                        if self.page.canvas.late() {
                            return;
                        }
                        // Where each begins and ends, before they are put in
                        // order.
                        let (mut up, mut down) = (0.0_f64, 0.0_f64);
                        let total = coned(i);
                        let mut found = Vec::new();
                        for (n, s) in row.series.iter().enumerate() {
                            let Some(value) = s.values.get(i).copied().flatten() else {
                                continue;
                            };
                            let v = match g.stack {
                                Stack::Percent => value / total,
                                _ => value,
                            };
                            let from = match g.stack {
                                Stack::No => axis.zero(),
                                _ if v < 0.0 => down,
                                _ => up,
                            };
                            let to = if g.stack == Stack::No { v } else { from + v };
                            if v < 0.0 {
                                down = to
                            } else {
                                up = to
                            }
                            let side = match g.stack {
                                Stack::No => (n as f64 - (count - 1.0) / 2.0) * wide,
                                _ => 0.0,
                            };
                            let side = if turned { -side } else { side };
                            found.push((*s, value, from, to, places[i] + side));
                        }
                        let keys: Vec<f64> = found
                            .iter()
                            .map(|f| match g.stack {
                                Stack::No => f.4,
                                _ => (along(f.2) + along(f.3)) / 2.0,
                            })
                            .collect();
                        let way = if g.stack == Stack::No {
                            across
                        } else {
                            1 - across
                        };
                        for k in view.order(way, &keys) {
                            let (s, value, from, to, at) = found[k];
                            let shape = val(s.el, "shape").or_else(|| val(g.el, "shape"));
                            let shape = shape.unwrap_or("box");
                            let round = matches!(shape, "cylinder" | "cone" | "coneToMax");
                            // How much is left of its width at a value.
                            let tip = match (shape, g.stack) {
                                ("cone" | "pyramid", Stack::No) => Some(value),
                                ("cone" | "pyramid", Stack::Percent) => {
                                    Some(if value < 0.0 { -1.0 } else { 1.0 })
                                }
                                ("cone" | "pyramid", _) => {
                                    Some(if value < 0.0 { -total } else { total })
                                }
                                ("coneToMax" | "pyramidToMax", _) => {
                                    Some(if value < 0.0 { axis.low } else { axis.high })
                                }
                                _ => None,
                            };
                            let left = |v: f64| match tip {
                                Some(tip) => {
                                    let foot = along(axis.zero());
                                    let full = along(tip) - foot;
                                    if full.abs() < 1.0e-12 {
                                        0.0
                                    } else {
                                        (1.0 - (along(v) - foot) / full).clamp(0.0, 1.0)
                                    }
                                }
                                None => 1.0,
                            };
                            let inverted = value < 0.0 && self.inverts(s, i);
                            let fill = if inverted {
                                self.paper()
                            } else {
                                self.fill_for(s, i, vary)
                            };
                            let line = self.edge_for(s, i);
                            let line = line.or_else(|| self.thin(None).filter(|_| inverted));
                            let body = Body {
                                middle: (at, z.0),
                                half: (wide / 2.0, z.1),
                                from: (along(from), left(from)),
                                to: (along(to), left(to)),
                                round,
                                flat,
                                fill: &fill,
                                line: line.as_ref(),
                            };
                            self.body(&view, &body);
                            let share = value.abs() / total;
                            if labels.len() < MAX_LABELS
                                && let Some((text, look, _)) = self.label(g, s, i, Some(share))
                            {
                                let ends = if g.stack == Stack::No {
                                    along(to)
                                } else {
                                    (along(from) + along(to)) / 2.0
                                };
                                let p = if flat {
                                    [ends, at, z.0 + z.1]
                                } else {
                                    [at, ends, z.0 + z.1]
                                };
                                let mut p = view.at(p);
                                if g.stack == Stack::No {
                                    let sign = if value < 0.0 { -1.0 } else { 1.0 };
                                    if flat {
                                        let wide = text::width(&look, &text);
                                        p.0 += sign * (wide / 2.0 + look.size * 0.6);
                                    } else {
                                        p.1 -= sign * look.size * 1.05;
                                    }
                                }
                                labels.push((text, p, look));
                            }
                        }
                    }
                }
                Kind::Line => {
                    for s in &row.series {
                        self.ribbon(&view, s, &places, &along, z);
                    }
                }
                Kind::Area => {
                    let mut below = vec![0.0_f64; cats];
                    let mut sums = Vec::new();
                    for s in &row.series {
                        let from = below.clone();
                        for (i, b) in below.iter_mut().enumerate() {
                            let v = s.values.get(i).copied().flatten().unwrap_or(0.0);
                            *b += v;
                        }
                        sums.push((*s, from, below.clone()));
                    }
                    if g.stack == Stack::Percent {
                        for (_, from, to) in &mut sums {
                            for i in 0..cats {
                                let all = if below[i] == 0.0 { 1.0 } else { below[i] };
                                from[i] /= all;
                                to[i] /= all;
                            }
                        }
                    }
                    if view.eye[1] < 0.0 {
                        sums.reverse();
                    }
                    for (s, from, to) in &sums {
                        let foot = axis.zero();
                        let of = |v: &[f64]| -> Vec<f64> {
                            let base = if g.stack == Stack::No { foot } else { 0.0 };
                            v.iter()
                                .map(|v| along(base.max(0.0).min(*v).max(*v)))
                                .collect()
                        };
                        let (from, to) = (
                            if g.stack == Stack::No {
                                vec![along(foot); cats]
                            } else {
                                of(from)
                            },
                            of(to),
                        );
                        self.slab(&view, s, &places, &from, &to, z);
                    }
                }
                _ => {}
            }
            if matches!(g.kind, Kind::Line | Kind::Area) {
                for s in &row.series {
                    for (i, v) in s.values.iter().enumerate() {
                        if let Some(v) = v
                            && g.stack == Stack::No
                            && labels.len() < MAX_LABELS
                            && let Some((text, look, _)) = self.label(g, s, i, None)
                        {
                            let mut p = view.at([places[i], along(*v), z.0]);
                            p.0 += text::width(&look, &text) / 2.0 + look.size * 0.4;
                            labels.push((text, p, look));
                        }
                    }
                }
            }
        }
        for (text, p, look) in &labels {
            self.say_lines(text, p.0, p.1, 0.5, look);
        }

        // What is written at the axes.
        if let Some(i) = up_axis.filter(|i| all[*i].shown) {
            let a = &all[i];
            let look = self.style(Some(a.el), 10.0);
            let right = view.at([up_x, 0.0, up_z]).0 > middle;
            let sign = if right { 1.0 } else { -1.0 };
            let mut wide = 0.0_f64;
            let list: Vec<(f64, String)> = if a.values {
                let ticks = a.ticks();
                let each = ticks.iter();
                each.map(|v| (along(*v), show(v / a.unit, &code, self.signs)))
                    .collect()
            } else {
                let each = view.scale.max(1.0e-9);
                let skip = (look.size * 1.2 / each).ceil().max(1.0) as usize;
                (0..cats)
                    .step_by(skip)
                    .map(|i| (places[i], names[i].clone()))
                    .collect()
            };
            if val(a.el, "tickLblPos") != Some("none") {
                for (at, text) in list {
                    let p = view.at([up_x, at, up_z]);
                    wide = wide.max(text::width(&look, &text));
                    let side = if right { 0.0 } else { 1.0 };
                    self.say(&text, p.0 + sign * look.size * 0.6, p.1, side, &look);
                }
            }
            let mut far = look.size * 0.6 + wide;
            let p = view.at([up_x, 0.0, up_z]);
            for (text, look) in self
                .units(a)
                .into_iter()
                .chain(self.heading(c(a.el, "title"), true))
            {
                far += look.size * 0.85;
                let (x, y) = (p.0 + sign * far, p.1);
                let keep = self.m;
                self.m = self.m.then_inner(Matrix::turn(-90.0, x, y));
                self.say(&text, x, y, 0.5, &look);
                self.m = keep;
                far += look.size * 0.65;
            }
        }
        if let Some(i) = low_axis.filter(|i| all[*i].shown) {
            let a = &all[i];
            let look = self.style(Some(a.el), 10.0);
            let low = val(a.el, "tickLblPos") == Some("low");
            let y = if low { floor } else { low_y };
            let room = {
                let (a, b) = (
                    view.at([-half[0], y, near.1]),
                    view.at([half[0], y, near.1]),
                );
                (a.0 - b.0).abs() / cats as f64
            };
            let list: Vec<(f64, String)> = if a.values {
                let ticks = a.ticks();
                let each = ticks.iter();
                each.map(|v| (along(*v), show(v / a.unit, &code, self.signs)))
                    .collect()
            } else {
                let skip = (look.size * 1.2 / room.max(1.0e-9)).ceil().max(1.0) as usize;
                (0..cats)
                    .step_by(skip)
                    .map(|i| (places[i], names[i].clone()))
                    .collect()
            };
            let mut deepest = 0.0_f64;
            if val(a.el, "tickLblPos") != Some("none") {
                // Away from the chart, beside an edge that runs uphill.
                let (p, q) = (
                    view.at([-half[0], y, near.1]),
                    view.at([half[0], y, near.1]),
                );
                let way = (q.0 - p.0, q.1 - p.1);
                let long = way.0.hypot(way.1).max(1.0e-9);
                let mut out = (-way.1 / long, way.0 / long);
                if out.1 < 0.0 {
                    out = (-out.0, -out.1);
                }
                for (at, text) in list {
                    let p = view.at([at, y, near.1]);
                    let lines = if a.values {
                        vec![text]
                    } else {
                        let mut l = wrapped(&text, &look, room.max(look.size * 2.0));
                        l.truncate(3);
                        l
                    };
                    let wide = lines
                        .iter()
                        .map(|l| text::width(&look, l))
                        .fold(0.0, f64::max);
                    for (k, line) in lines.iter().enumerate() {
                        let down = look.size * (1.25 + 1.2 * k as f64);
                        let x = p.0 + out.0 * (wide / 2.0 + look.size * 0.5);
                        let y = p.1 + out.1 * down;
                        deepest = deepest.max(y + look.size * 0.6);
                        self.say(line, x, y, 0.5, &look);
                    }
                }
            }
            let p = view.at([0.0, y, near.1]);
            let mut far = if deepest > 0.0 {
                deepest
            } else {
                p.1 + look.size * 0.4
            };
            for (text, look) in self
                .units(a)
                .into_iter()
                .chain(self.heading(c(a.el, "title"), true))
            {
                self.say(&text, p.0, far + look.size * 0.75, 0.5, &look);
                far += look.size * 1.5;
            }
        }
        if let Some(a) = all.iter().find(|a| a.el.local() == "serAx" && a.shown)
            && three
            && val(a.el, "tickLblPos") != Some("none")
        {
            let look = self.style(Some(a.el), 10.0);
            let p = view.at([near.0, floor, -half[2]]);
            let q = view.at([near.0, floor, half[2]]);
            let count = rows.len();
            // Names may follow one another downwards or sideways.
            let names = rows.iter().filter_map(|r| r.series.first());
            let wide = names
                .map(|s| text::width(&look, &s.name))
                .fold(0.0, f64::max);
            let down = (q.1 - p.1).abs() / count as f64 / (look.size * 1.5);
            let across = (q.0 - p.0).abs() / count as f64 / (wide + look.size * 1.5);
            let skip = (1.0 / down.max(across).max(1.0e-9))
                .ceil()
                .clamp(1.0, 1.0e6) as usize;
            let right = (p.0 + q.0) / 2.0 > middle;
            for r in (0..count).step_by(skip) {
                let z = if surface.is_some() && count > 1 {
                    half[2] - size[2] * r as f64 / (count as f64 - 1.0)
                } else {
                    row_at(r)
                };
                let p = view.at([near.0, floor, z]);
                let name = rows[r].series.first().map_or("", |s| s.name.as_str());
                let (far, down) = if surface.is_some() {
                    (0.5, 0.1)
                } else {
                    (0.8, 0.35)
                };
                let (x, side) = if right {
                    (p.0 + look.size * far, 0.0)
                } else {
                    (p.0 - look.size * far, 1.0)
                };
                self.say(name, x, p.1 + look.size * down, side, &look);
            }
        }
    }

    /// A line as a band that runs through space.
    fn ribbon(
        &mut self,
        view: &View,
        s: &Series,
        places: &[f64],
        along: &dyn Fn(f64) -> f64,
        z: (f64, f64),
    ) {
        let middles: Vec<f64> = places.windows(2).map(|p| (p[0] + p[1]) / 2.0).collect();
        for i in view.order(0, &middles) {
            if self.page.canvas.late() {
                return;
            }
            let get = |i: usize| s.values.get(i).copied().flatten();
            let (Some(a), Some(b)) = (get(i), get(i + 1)) else {
                continue;
            };
            let props = Self::point_props(s, i + 1);
            let own = props
                .and_then(fill_of)
                .or_else(|| props?.child(ns::A, "ln").and_then(fill_of));
            let fill = match own {
                Some(f) => self.page.look.fill(f, None),
                None => Fill::Solid(self.accent(s.index)),
            };
            let (a, b) = ((places[i], along(a)), (places[i + 1], along(b)));
            let (n, f) = (z.0 + z.1, z.0 - z.1);
            let q = [[a.0, a.1, n], [b.0, b.1, n], [b.0, b.1, f], [a.0, a.1, f]];
            let mut way = upright(minus(q[2], q[0]), minus(q[3], q[1]));
            if way[1] < 0.0 {
                way = way.map(|v| -v);
            }
            if !view.sees(q[0], way) {
                way = way.map(|v| -v);
            }
            let by = view.shine(way);
            self.face(view, &q, &lit(&fill, by), None);
        }
    }

    /// An area with a thickness.
    fn slab(
        &mut self,
        view: &View,
        s: &Series,
        places: &[f64],
        from: &[f64],
        to: &[f64],
        z: (f64, f64),
    ) {
        let last = places.len() - 1;
        let fill = self.fill_for(s, usize::MAX, false);
        let line = self.edge_for(s, usize::MAX);
        let line = line.as_ref();
        let (n, f) = (z.0 + z.1, z.0 - z.1);
        let middles: Vec<f64> = places.windows(2).map(|p| (p[0] + p[1]) / 2.0).collect();
        for i in view.order(0, &middles) {
            for (line_, up) in [(from, -1.0), (to, 1.0)] {
                let (a, b) = ((places[i], line_[i]), (places[i + 1], line_[i + 1]));
                let q = [[a.0, a.1, n], [b.0, b.1, n], [b.0, b.1, f], [a.0, a.1, f]];
                let mut way = upright(minus(q[2], q[0]), minus(q[3], q[1]));
                if way[1] * up < 0.0 {
                    way = way.map(|v| -v);
                }
                if view.sees(q[0], way) {
                    self.face(view, &q, &lit(&fill, view.shine(way)), line);
                }
            }
        }
        for (i, way) in [(0, -1.0), (last, 1.0)] {
            let way = if places[last] < places[0] { -way } else { way };
            let q = [
                [places[i], from[i], n],
                [places[i], from[i], f],
                [places[i], to[i], f],
                [places[i], to[i], n],
            ];
            let way = [way, 0.0, 0.0];
            if view.sees(q[0], way) {
                self.face(view, &q, &lit(&fill, view.shine(way)), line);
            }
        }
        for (z, way) in [(n, 1.0), (f, -1.0)] {
            if view.sees([0.0, 0.0, z], [0.0, 0.0, way]) {
                let top = (0..=last).map(|i| [places[i], to[i], z]);
                let low = (0..=last).rev().map(|i| [places[i], from[i], z]);
                let q: Vec<Point> = top.chain(low).collect();
                self.face(view, &q, &fill, line);
            }
        }
    }

    /// A surface over all categories and series, coloured by height.
    fn surface(
        &mut self,
        view: &View,
        g: &Group,
        axis: &Axis,
        places: &[f64],
        depths: &[f64],
        along: &dyn Fn(f64) -> f64,
    ) {
        let count = (((axis.high - axis.low) / axis.step).round().max(1.0) as usize).min(MAX_TICKS);
        let fills: Vec<Fill> = (0..count).map(|i| self.band_fill(g, i, count)).collect();
        let cuts: Vec<f64> = (0..=count)
            .map(|i| along(axis.low + axis.step * i as f64))
            .collect();
        let wire = on(g.el, "wireframe") == Some(true);
        let middles =
            |v: &[f64]| -> Vec<f64> { v.windows(2).map(|p| (p[0] + p[1]) / 2.0).collect() };
        let height = |i: usize, j: usize| {
            let s: &Series = g.series.get(j)?;
            s.values.get(i).copied().flatten().map(along)
        };
        for j in view.order(2, &middles(depths)) {
            for i in view.order(0, &middles(places)) {
                if self.page.canvas.late() {
                    return;
                }
                let at = |i: usize, j: usize| Some([places[i], height(i, j)?, depths[j]]);
                let (Some(a), Some(b), Some(c), Some(d)) =
                    (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1))
                else {
                    continue;
                };
                if wire {
                    for (p, q) in [(d, c), (a, d), (b, c), (a, b)] {
                        self.wire(view, p, q, &cuts, &fills);
                    }
                    continue;
                }
                // The way the cells are folded changes from one to the next.
                let mut halves = if (i + j).is_multiple_of(2) {
                    [[a, b, d], [b, c, d]]
                } else {
                    [[a, b, c], [a, c, d]]
                };
                // The farther half first.
                let far = |t: &[Point; 3]| {
                    let m = [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
                    let d = minus(view.eye, m);
                    dot(d, d)
                };
                if far(&halves[0]) < far(&halves[1]) {
                    halves.swap(0, 1);
                }
                for t in halves {
                    let mut way = upright(minus(t[1], t[0]), minus(t[2], t[0]));
                    if !view.sees(t[0], way) {
                        way = way.map(|v| -v);
                    }
                    let by = view.glow(way);
                    for (k, fill) in fills.iter().enumerate() {
                        let part = between(&t, cuts[k], cuts[k + 1]);
                        if part.len() > 2 {
                            self.face(view, &part, &lit(fill, by), None);
                        }
                    }
                }
            }
        }
    }

    /// One line of a surface made of wire.
    fn wire(&mut self, view: &View, p: Point, q: Point, cuts: &[f64], fills: &[Fill]) {
        let Some(mut line) = self.number.thin(&self.page.look) else {
            return;
        };
        let (low, high) = if p[1] <= q[1] { (p, q) } else { (q, p) };
        for (k, fill) in fills.iter().enumerate() {
            let (a, b) = (cuts[k].min(cuts[k + 1]), cuts[k].max(cuts[k + 1]));
            if high[1] < a || low[1] > b {
                continue;
            }
            let at = |y: f64| {
                let span = high[1] - low[1];
                let t = if span > 0.0 { (y - low[1]) / span } else { 0.0 };
                let t = t.clamp(0.0, 1.0);
                view.at([0, 1, 2].map(|i| low[i] + (high[i] - low[i]) * t))
            };
            let (a, b) = if high[1] > low[1] {
                (at(a), at(b))
            } else {
                (view.at(low), view.at(high))
            };
            line.fill = fill.clone();
            let o = Outline(vec![Step::Move(a.0, a.1), Step::Line(b.0, b.1)]);
            self.page.chart_line(&o, &self.m, &line);
            if high[1] <= low[1] {
                break;
            }
        }
    }

    /// A pie with a thickness.
    pub(super) fn space_pie(&mut self, chart: &Element, g: &Group, area: Area) {
        let Some(s) = g.series.first() else { return };
        let total: f64 = s.values.iter().flatten().map(|v| v.abs()).sum();
        if total <= 0.0 || !total.is_finite() {
            return;
        }
        let mut turn = Turn::of(chart);
        // The pie itself is turned around, not the view of it.
        let start = turn.y.to_degrees();
        turn.y = 0.0;
        turn.slant = false;
        let vary = on(g.el, "varyColors") != Some(false);
        let away = |i: usize| {
            let own = s.own.get(&i).and_then(|p| num(p, "explosion"));
            own.or_else(|| num(s.el, "explosion"))
                .unwrap_or(0.0)
                .clamp(0.0, 400.0)
                / 100.0
        };
        let count = s.values.len();
        let most = (0..count).map(away).fold(0.0, f64::max);
        let radius = 1.0 / (1.0 + most);
        let thick = 0.24 * turn.height.unwrap_or(1.0) * radius;
        // Labels outside need room.
        let outside = (0..count.min(50)).any(|i| {
            let label = self.label(g, s, i, Some(0.0));
            label.is_some_and(|l| matches!(l.2.as_deref(), Some("outEnd" | "bestFit")))
        });
        let (x, y, w, h) = area;
        let margin = 13.3 - self.pad() + if outside { 17.5 } else { 0.0 };
        let margin = margin.min(w * 0.15).min(h * 0.15);
        let box_ = (
            x + margin,
            y + margin,
            (w - 2.0 * margin).max(1.0),
            (h - 2.0 * margin).max(1.0),
        );
        // Clockwise from the top, as it is seen from above.
        let on_ring = |deg: f64, r: f64, y: f64| -> Point {
            let (s, c) = deg.to_radians().sin_cos();
            [r * s, y, -r * c]
        };
        let rim: Vec<Point> = (0..128)
            .map(|i| {
                let y = if i % 2 == 0 { thick } else { -thick };
                on_ring(f64::from(i) * 360.0 / 128.0, 1.0, y / 2.0)
            })
            .collect();
        let view = View::new(turn, 1.0, &rim, box_);
        struct Slice {
            at: f64,
            swing: f64,
            i: usize,
            shift: Point,
        }
        let mut slices = Vec::new();
        let mut at = start;
        for (i, v) in s.values.iter().enumerate() {
            let swing = v.unwrap_or(0.0).abs() / total * 360.0;
            if swing > 0.0 {
                let shift = on_ring(at + swing / 2.0, away(i) * radius, 0.0);
                slices.push(Slice {
                    at,
                    swing,
                    i,
                    shift,
                });
            }
            at += swing;
        }
        // The outsides of all slices, the far ones first; then the tops.
        let deep = |s: &Slice| on_ring(s.at + s.swing / 2.0, 1.0, 0.0)[2];
        slices.sort_by(|a, b| deep(a).total_cmp(&deep(b)));
        let (top, low) = (thick / 2.0, -thick / 2.0);
        let mut labels = Vec::new();
        for p in &slices {
            if self.page.canvas.late() {
                return;
            }
            let fill = self.fill_for(s, p.i, vary);
            let line = self.edge_for(s, p.i);
            let put = |q: Point| [0, 1, 2].map(|k| q[k] + p.shift[k]);
            let end = p.at + p.swing;
            // The faces towards the neighbours.
            if most > 0.0 && p.swing < 359.99 {
                for (deg, sign) in [(p.at, -1.0), (end, 1.0)] {
                    let way = on_ring(deg + 90.0 * sign, 1.0, 0.0);
                    let q = [
                        put([0.0, top, 0.0]),
                        put(on_ring(deg, radius, top)),
                        put(on_ring(deg, radius, low)),
                        put([0.0, low, 0.0]),
                    ];
                    if view.sees(q[0], way) {
                        // These are lit from behind, as PowerPoint has it.
                        let light = view.light(way.map(|v| -v));
                        self.face(&view, &q, &lit(&fill, light), line.as_ref());
                    }
                }
            }
            let parts = (p.swing / 3.0).ceil().clamp(1.0, 120.0) as usize;
            let step = p.swing / parts as f64;
            let seen = |k: usize| {
                let mid = p.at + step * (k as f64 + 0.5);
                let way = on_ring(mid, 1.0, 0.0);
                view.sees(put(on_ring(mid, radius, 0.0)), way)
                    .then_some(way)
            };
            for k in 0..parts {
                let Some(way) = seen(k) else { continue };
                // Each lies under the beginning of the next one.
                let more = if k + 1 < parts && seen(k + 1).is_some() {
                    2.0
                } else {
                    1.0
                };
                let (a, b) = (p.at + step * k as f64, p.at + step * (k as f64 + more));
                let mid = p.at + step * (k as f64 + 1.0);
                let mut q = vec![put(on_ring(a, radius, top)), put(on_ring(mid, radius, top))];
                let mut under = vec![put(on_ring(mid, radius, low)), put(on_ring(a, radius, low))];
                if more > 1.0 {
                    q.push(put(on_ring(b, radius, top)));
                    under.insert(0, put(on_ring(b, radius, low)));
                }
                q.extend(under);
                let seen: Vec<_> = q.iter().map(|p| view.at(*p)).collect();
                self.flat_face(&seen, &lit(&fill, view.light(way)), None, false);
            }
            for (y, sign) in [(low, -1.0), (top, 1.0)] {
                if !view.sees(put([0.0, y, 0.0]), [0.0, sign, 0.0]) {
                    continue;
                }
                let mut q: Vec<Point> = (0..=parts * 2)
                    .map(|k| put(on_ring(p.at + step / 2.0 * k as f64, radius, y)))
                    .collect();
                if p.swing < 359.99 {
                    q.push(put([0.0, y, 0.0]));
                }
                let light = view.light([0.0, sign, 0.0]);
                self.face(&view, &q, &lit(&fill, light), line.as_ref());
            }
            if labels.len() < MAX_LABELS
                && let Some((text, look, place)) = self.label(g, s, p.i, Some(p.swing / 360.0))
            {
                let mid = p.at + p.swing / 2.0;
                let y = if turn.x < 0.0 { low } else { top };
                let beyond = match place.as_deref() {
                    Some("outEnd") => true,
                    Some("bestFit") => {
                        let wide = text
                            .split('\n')
                            .map(|l| text::width(&look, l))
                            .fold(0.0, f64::max);
                        p.swing.to_radians() * radius * view.scale * 0.6 < wide
                    }
                    _ => false,
                };
                let r = match place.as_deref() {
                    _ if beyond => 1.04,
                    Some("ctr") => 0.48,
                    _ => {
                        // As far outwards as the whole label stays on it.
                        let at = |deg: f64, r: f64| view.at(put(on_ring(deg, r * radius, y)));
                        let middle = at(0.0, 0.0);
                        let half = (
                            (at(90.0, 1.0).0 - middle.0).abs(),
                            (at(
                                if mid.to_radians().cos() < 0.0 {
                                    180.0
                                } else {
                                    0.0
                                },
                                1.0,
                            )
                            .1 - middle.1)
                                .abs(),
                        );
                        let (wide, tall) = text.split('\n').fold((0.0_f64, 0.0), |(w, h), l| {
                            (w.max(text::width(&look, l)), h + look.size * 1.2)
                        });
                        let mut r = 0.95;
                        while r > 0.4 {
                            let p = at(mid, r);
                            let (dx, dy) = ((p.0 - middle.0).abs(), (p.1 - middle.1).abs());
                            if ((dx + wide / 2.0) / half.0.max(1.0))
                                .hypot((dy + tall / 2.0) / half.1.max(1.0))
                                <= 1.0
                            {
                                break;
                            }
                            r -= 0.02;
                        }
                        r
                    }
                };
                let mut to = view.at(put(on_ring(mid, r * radius, y)));
                let (sin, cos) = mid.to_radians().sin_cos();
                let mut side = 0.5;
                if beyond {
                    to.1 -= cos * look.size * 0.8;
                    if cos < 0.0 {
                        to.1 -= cos * thick * view.scale * turn.x.cos();
                    }
                    side = 0.5 - sin * 0.5;
                }
                labels.push((text, to, side, look));
            }
        }
        for (text, p, side, look) in labels {
            self.say_lines(&text, p.0, p.1, side, &look);
        }
    }
}

/// The part of a triangle between two heights.
fn between(t: &[Point], a: f64, b: f64) -> Vec<Point> {
    let (low, high) = (a.min(b), a.max(b));
    let cut = |list: &[Point], at: f64, sign: f64| -> Vec<Point> {
        let mut out = Vec::with_capacity(list.len() + 1);
        for (i, p) in list.iter().enumerate() {
            let q = list[(i + 1) % list.len()];
            let (dp, dq) = ((p[1] - at) * sign, (q[1] - at) * sign);
            if dp >= 0.0 {
                out.push(*p);
            }
            if (dp > 0.0 && dq < 0.0) || (dp < 0.0 && dq > 0.0) {
                let t = dp / (dp - dq);
                out.push([0, 1, 2].map(|k| p[k] + (q[k] - p[k]) * t));
            }
        }
        out
    };
    let part = cut(t, low, 1.0);
    if part.is_empty() {
        return part;
    }
    cut(&part, high, -1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triangles_are_cut_into_bands() {
        let t = [[0.0, 0.0, 0.0], [2.0, 2.0, 0.0], [0.0, 2.0, 0.0]];
        let size = |p: &[Point]| {
            let mut sum = 0.0;
            for i in 0..p.len() {
                let (a, b) = (p[i], p[(i + 1) % p.len()]);
                sum += a[0] * b[1] - a[1] * b[0];
            }
            (sum / 2.0).abs()
        };
        assert!((size(&between(&t, 0.0, 1.0)) - 0.5).abs() < 1e-9);
        assert!((size(&between(&t, 1.0, 2.0)) - 1.5).abs() < 1e-9);
        assert!(between(&t, 3.0, 4.0).is_empty());
    }

    #[test]
    fn everything_fits_into_the_area() {
        let corners: Vec<Point> = (0..8)
            .map(|i| {
                let f = |b: i32| if i & b == 0 { -1.0 } else { 1.0 };
                [f(1) * 2.5, f(2) * 1.5, f(4)]
            })
            .collect();
        for (x, y, slant, sees) in [
            (15.0, 20.0, true, 0.1),
            (15.0, 200.0, false, 0.13),
            (-90.0, 360.0, false, 0.0),
            (90.0, 45.0, false, 1.04),
        ] {
            let turn = Turn {
                x: f64::to_radians(x),
                y: f64::to_radians(y),
                slant,
                sees,
                height: None,
                depth: None,
            };
            let view = View::new(turn, 1.0, &corners, (10.0, 20.0, 300.0, 200.0));
            for p in &corners {
                let p = view.at(*p);
                assert!(p.0 >= 9.9 && p.0 <= 310.1 && p.1 >= 19.9 && p.1 <= 220.1);
            }
        }
    }
}
