//! The picture being drawn: outlines, what they are painted with, and soft
//! shadows. Lengths are points of the slide, turned into pixels by a matrix.

use zeno::{Cap, Command, Fill as Rule, Join, Mask, Stroke, Style, Vector};

use crate::pixels::Pixels;

/// The rasterizer counts in fixed point and takes shapes of less than 32768
/// pixels. Points further out than this are moved to the edge, where
/// nothing of them can be seen.
const OUTSIDE: f32 = 600.0;
/// The widest pen in pixels.
const MAX_PEN: f32 = 1500.0;
/// The most steps of one outline.
const MAX_STEPS: usize = 200_000;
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

    fn commands(&self, m: &Matrix) -> Vec<Command> {
        let at = |x: f64, y: f64| {
            let (x, y) = m.apply(x, y);
            Vector::new(x.clamp(-1.0e9, 1.0e9) as f32, y.clamp(-1.0e9, 1.0e9) as f32)
        };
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
        fore: Rgba,
        back: Rgba,
    },
    /// A picture laid into a frame: x, y, width and height, where the part
    /// that is cut off may lie outside.
    Picture {
        pixels: &'a Pixels,
        frame: (f64, f64, f64, f64),
        opacity: f64,
    },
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
            Self::Pattern { tile, fore, back } => {
                let (x, y) = (px.rem_euclid(8) as usize, py.rem_euclid(8) as usize);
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
            } => {
                let u = (x - frame.0) / frame.2.max(1.0e-9) * pixels.width as f64;
                let v = (y - frame.1) / frame.3.max(1.0e-9) * pixels.height as f64;
                let mut c = pixels.sample(u, v);
                c[3] = (f64::from(c[3]) * opacity).round() as u8;
                c
            }
        }
    }
}

/// How a line is drawn, in points.
#[derive(Debug, Clone)]
pub struct Pen {
    pub width: f64,
    pub dash: Vec<f64>,
    pub cap: Cap,
    pub join: Join,
}

/// How much of each pixel something covers, and where.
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

    /// The edges moved inwards and softened, with nothing left at them.
    pub fn softened(&self, radius: f64) -> Self {
        let mut soft = self.blurred(radius * 2.0);
        for a in &mut soft.alpha {
            *a = u8::try_from((u32::from(*a).saturating_sub(128)) * 2).unwrap_or(255);
        }
        soft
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

/// The picture being drawn. It is opaque from the beginning.
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

impl Canvas {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            data: vec![255; width * height * 4],
        }
    }

    /// What an outline covers when it is filled, or drawn with a pen.
    pub fn cover(&self, outline: &Outline, m: &Matrix, pen: Option<&Pen>) -> Option<Cover> {
        self.cover_by(outline, m, pen, Rule::EvenOdd)
    }

    fn cover_by(
        &self,
        outline: &Outline,
        m: &Matrix,
        pen: Option<&Pen>,
        rule: Rule,
    ) -> Option<Cover> {
        if outline.0.is_empty() || outline.0.len() > MAX_STEPS {
            return None;
        }
        let mut commands = outline.commands(m);
        let scale = m.size();
        let width = pen.map_or(0.0, |p| (p.width * scale) as f32).min(MAX_PEN);
        if !width.is_finite() {
            return None;
        }
        // A hairline is still seen.
        let width = width.max(0.6);
        let grow = if pen.is_some() {
            width * 2.0 + 1.0
        } else {
            1.0
        };
        let (cw, ch) = (self.width as f32, self.height as f32);
        let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        let mut each = |f: &mut dyn FnMut(&mut Vector)| {
            for c in &mut commands {
                match c {
                    Command::MoveTo(p) | Command::LineTo(p) => f(p),
                    Command::QuadTo(a, p) => {
                        f(a);
                        f(p);
                    }
                    Command::CurveTo(a, b, p) => {
                        f(a);
                        f(b);
                        f(p);
                    }
                    Command::Close => {}
                }
            }
        };
        let mut ok = true;
        each(&mut |p| {
            ok &= p.x.is_finite() && p.y.is_finite();
            p.x = p.x.clamp(-OUTSIDE, cw + OUTSIDE);
            p.y = p.y.clamp(-OUTSIDE, ch + OUTSIDE);
            b = (b.0.min(p.x), b.1.min(p.y), b.2.max(p.x), b.3.max(p.y));
        });
        if !ok || b.0 > b.2 {
            return None;
        }
        if b.2 + grow < -OUTSIDE || b.3 + grow < -OUTSIDE {
            return None;
        }
        // Drawn on a sheet of its own size, moved by whole pixels.
        let (tx, ty) = ((b.0 - grow).floor(), (b.1 - grow).floor());
        each(&mut |p| {
            p.x -= tx;
            p.y -= ty;
        });
        let dash: Vec<f32> = pen
            .map(|p| p.dash.iter().map(|d| (d * scale) as f32).collect())
            .unwrap_or_default();
        let dashed = dash.iter().sum::<f32>() >= 1.0;
        let mut mask = Mask::new(&commands);
        match pen {
            None => {
                mask.style(Style::Fill(rule));
            }
            Some(p) => {
                let mut s = Stroke::new(width);
                s.cap(p.cap).join(p.join);
                if dashed {
                    s.dash(&dash, 0.0);
                }
                mask.style(Style::Stroke(s));
            }
        }
        let (alpha, place) = mask.render();
        let (w, h) = (place.width as usize, place.height as usize);
        if w == 0 || h == 0 || alpha.len() < w * h {
            return None;
        }
        Some(Cover {
            alpha,
            left: i64::from(place.left) + tx as i64,
            top: i64::from(place.top) + ty as i64,
            width: w,
            height: h,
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

    pub fn fill(&mut self, outline: &Outline, m: &Matrix, paint: &Paint) {
        if let Some(c) = self.cover(outline, m, None) {
            self.paint(&c, paint, m);
        }
    }

    /// Letters may lie over themselves.
    pub fn fill_text(&mut self, outline: &Outline, m: &Matrix, paint: &Paint) {
        if let Some(c) = self.cover_by(outline, m, None, Rule::NonZero) {
            self.paint(&c, paint, m);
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
            };
            if let Some(cover) = c.cover(&o, &Matrix::ONE, Some(&pen)) {
                c.paint(&cover, &Paint::Solid([0, 0, 0, 255]), &Matrix::ONE);
            }
        }
    }
}
