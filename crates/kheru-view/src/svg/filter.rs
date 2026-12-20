//! The filters of SVG pictures, as far as they are common.

use super::surface::{Blend, Surface};

/// Colours multiplied by how opaque they are, from 0 to 1.
type Light = [f32; 4];

/// The result of a step of a filter: the part of the sheet it is about.
#[derive(Clone)]
pub struct Film {
    pub width: usize,
    pub height: usize,
    pub data: Vec<Light>,
    /// Whether the colours count light, and not what the eye sees of it.
    pub linear: bool,
    /// The part of it a step was about, which a tile repeats.
    pub part: Option<[f64; 4]>,
}

fn to_light(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn from_light(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// What `operator` of `feComposite` can be.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Join {
    Over,
    In,
    Out,
    Atop,
    Xor,
    Lighter,
    Sum([f32; 4]),
}

/// What happens to one channel in `feComponentTransfer`.
#[derive(Debug, Clone, PartialEq)]
pub enum Curve {
    Same,
    Table(Vec<f32>),
    Steps(Vec<f32>),
    Line(f32, f32),
    Power(f32, f32, f32),
}

impl Curve {
    fn at(&self, v: f32) -> f32 {
        let last = |t: &[f32]| t.len().saturating_sub(1);
        match self {
            Self::Same => v,
            Self::Table(t) if t.is_empty() => v,
            Self::Steps(t) if t.is_empty() => v,
            Self::Table(t) => {
                let at = v * last(t) as f32;
                let i = (at as usize).min(last(t));
                let next = t[(i + 1).min(last(t))];
                t[i] + (at - i as f32) * (next - t[i])
            }
            Self::Steps(t) => t[((v * t.len() as f32) as usize).min(last(t))],
            Self::Line(by, plus) => v * by + plus,
            Self::Power(by, power, plus) => by * v.powf(*power) + plus,
        }
    }
}

impl Film {
    pub fn new(width: usize, height: usize, linear: bool) -> Self {
        Self {
            width,
            height,
            data: vec![[0.0; 4]; width * height],
            linear,
            part: None,
        }
    }

    /// The part of a sheet that begins at a place.
    pub fn of(sheet: &Surface, left: usize, top: usize, width: usize, height: usize) -> Self {
        let mut out = Self::new(width, height, false);
        for (y, row) in out.data.chunks_exact_mut(width.max(1)).enumerate() {
            let from = (top + y) * sheet.width + left;
            for (to, dot) in row.iter_mut().zip(&sheet.data[from..from + width]) {
                *to = dot.map(|v| f32::from(v) / 255.0);
            }
        }
        out
    }

    /// Puts it onto an empty sheet.
    pub fn onto(self, sheet: &mut Surface, left: usize, top: usize) {
        let film = self.with(false);
        sheet.touch([left, top, left + film.width, top + film.height]);
        for (y, row) in film.data.chunks_exact(film.width.max(1)).enumerate() {
            let at = (top + y) * sheet.width + left;
            for (to, dot) in sheet.data[at..at + film.width].iter_mut().zip(row) {
                let a = dot[3].clamp(0.0, 1.0);
                *to = [dot[0], dot[1], dot[2], a].map(|v| (v.clamp(0.0, a) * 255.0).round() as u8);
            }
        }
    }

    /// The same with its colours counted in the other way, if need be.
    pub fn with(mut self, linear: bool) -> Self {
        if self.linear != linear {
            let f = if linear { to_light } else { from_light };
            self.each(|c| c.map(f));
            self.linear = linear;
        }
        self
    }

    /// Changes the colours, not multiplied, and keeps how opaque they are.
    fn each(&mut self, f: impl Fn([f32; 3]) -> [f32; 3]) {
        for d in self.data.iter_mut().filter(|d| d[3] > 0.0) {
            let c = f([d[0], d[1], d[2]].map(|v| (v / d[3]).clamp(0.0, 1.0)));
            *d = [c[0] * d[3], c[1] * d[3], c[2] * d[3], d[3]];
        }
    }

    /// A colour counted as a film counts it.
    pub fn one(color: [f32; 3], linear: bool) -> [f32; 3] {
        if linear { color.map(to_light) } else { color }
    }

    pub fn flood(&mut self, color: [f32; 4]) {
        let a = color[3];
        let dot = [color[0] * a, color[1] * a, color[2] * a, a];
        self.data.fill(dot);
    }

    /// Only how opaque it is, in black.
    pub fn alpha(mut self) -> Self {
        for d in &mut self.data {
            *d = [0.0, 0.0, 0.0, d[3]];
        }
        self
    }

    /// Takes away what lies outside of a box.
    pub fn within(&mut self, [l, t, r, b]: [f64; 4]) {
        self.part = Some([l, t, r, b]);
        let width = self.width.max(1);
        for (i, d) in self.data.iter_mut().enumerate() {
            let (x, y) = ((i % width) as f64 + 0.5, (i / width) as f64 + 0.5);
            if x < l || y < t || x >= r || y >= b {
                *d = [0.0; 4];
            }
        }
    }

    pub fn moved(&self, dx: f64, dy: f64) -> Self {
        let mut out = Self::new(self.width, self.height, self.linear);
        // Further away than the sheet is large, nothing is left to see.
        let cut = |v: f64, most: usize| v.round().clamp(-(most as f64), most as f64) as i64;
        let (dx, dy) = (cut(dx, self.width), cut(dy, self.height));
        for y in 0..self.height as i64 {
            let from = y - dy;
            if from < 0 || from >= self.height as i64 {
                continue;
            }
            for x in dx.max(0)..(self.width as i64).min(self.width as i64 + dx) {
                out.data[y as usize * self.width + x as usize] =
                    self.data[from as usize * self.width + (x - dx) as usize];
            }
        }
        out
    }

    /// Blurred three times with a box, which comes close to the curve of
    /// Gauss, as the rules of SVG allow.
    pub fn blurred(mut self, across: f64, down: f64) -> Self {
        let size = |s: f64| (s * 3.0 * std::f64::consts::TAU.sqrt() / 4.0 + 0.5).floor() as usize;
        let (w, h) = (self.width, self.height);
        let mut line = Vec::new();
        let mut spare = Vec::new();
        for (d, along, lines, step, next) in [(size(across), w, h, 1, w), (size(down), h, w, w, 1)]
        {
            if d < 2 {
                continue;
            }
            for n in 0..lines {
                line.clear();
                line.extend((0..along).map(|i| self.data[n * next + i * step]));
                // How far the window reaches back and forth, so that the
                // three together stand in the middle.
                let half = d / 2;
                let windows = if d % 2 == 1 {
                    [(half, half); 3]
                } else {
                    [(half, half - 1), (half - 1, half), (half, half)]
                };
                for (back, forth) in windows {
                    run(&line, &mut spare, back, forth);
                    std::mem::swap(&mut line, &mut spare);
                }
                for (i, d) in line.iter().enumerate() {
                    self.data[n * next + i * step] = *d;
                }
            }
        }
        self
    }

    /// Two films, one over the other, or whatever is asked.
    pub fn joined(mut self, below: &Self, how: Join) -> Self {
        for (a, b) in self.data.iter_mut().zip(&below.data) {
            let (x, y) = match how {
                Join::Over => (1.0, 1.0 - a[3]),
                Join::In => (b[3], 0.0),
                Join::Out => (1.0 - b[3], 0.0),
                Join::Atop => (b[3], 1.0 - a[3]),
                Join::Xor => (1.0 - b[3], 1.0 - a[3]),
                Join::Lighter => (1.0, 1.0),
                Join::Sum([k1, k2, k3, k4]) => {
                    let f =
                        |i: usize| (k1 * a[i] * b[i] + k2 * a[i] + k3 * b[i] + k4).clamp(0.0, 1.0);
                    let alpha = f(3);
                    *a = [f(0).min(alpha), f(1).min(alpha), f(2).min(alpha), alpha];
                    continue;
                }
            };
            *a = std::array::from_fn(|i| (a[i] * x + b[i] * y).min(1.0));
        }
        self
    }

    pub fn blended(mut self, below: &Self, how: Blend) -> Self {
        for (a, b) in self.data.iter_mut().zip(&below.data) {
            *a = how.dots(*b, *a);
        }
        self
    }

    /// Four rows of five numbers, as `feColorMatrix` has them.
    pub fn recolored(mut self, m: &[f32; 20]) -> Self {
        for d in &mut self.data {
            let a = d[3];
            let c = if a > 0.0 {
                [d[0] / a, d[1] / a, d[2] / a, a]
            } else {
                [0.0; 4]
            };
            let row = |r: usize| {
                let sum: f32 = (0..4).map(|i| m[r * 5 + i] * c[i]).sum();
                (sum + m[r * 5 + 4]).clamp(0.0, 1.0)
            };
            let a = row(3);
            *d = [row(0) * a, row(1) * a, row(2) * a, a];
        }
        self
    }

    pub fn curved(mut self, curves: &[Curve; 4]) -> Self {
        for d in &mut self.data {
            let a = d[3];
            let c = if a > 0.0 {
                [d[0] / a, d[1] / a, d[2] / a, a]
            } else {
                [0.0; 4]
            };
            let f = |i: usize| curves[i].at(c[i].clamp(0.0, 1.0)).clamp(0.0, 1.0);
            let a = f(3);
            *d = [f(0) * a, f(1) * a, f(2) * a, a];
        }
        self
    }

    /// Thinner or thicker by so many pixels.
    pub fn grown(&self, across: f64, down: f64, thicker: bool) -> Self {
        let mut out = self.clone();
        let (w, h) = (self.width, self.height);
        let reach = |v: f64, most: usize| (v.round().max(0.0) as usize).min(most);
        let pick = |a: f32, b: f32| if thicker { a.max(b) } else { a.min(b) };
        let mut line: Vec<Light> = Vec::new();
        for (r, along, lines, step, next) in
            [(reach(across, w), w, h, 1, w), (reach(down, h), h, w, w, 1)]
        {
            if r == 0 {
                continue;
            }
            for n in 0..lines {
                // Beyond the edge there is nothing.
                line.clear();
                line.resize(r, [0.0; 4]);
                line.extend((0..along).map(|i| out.data[n * next + i * step]));
                line.resize(along + 2 * r, [0.0; 4]);
                // The most of a window, from the most of blocks up to each
                // place and from it on.
                let size = 2 * r + 1;
                let mut ahead = line.clone();
                for i in (0..line.len() - 1).rev() {
                    if (i + 1) % size != 0 {
                        ahead[i] = std::array::from_fn(|c| pick(line[i][c], ahead[i + 1][c]));
                    }
                }
                for i in 1..line.len() {
                    if i % size != 0 {
                        line[i] = std::array::from_fn(|c| pick(line[i][c], line[i - 1][c]));
                    }
                }
                for i in 0..along {
                    out.data[n * next + i * step] =
                        std::array::from_fn(|c| pick(ahead[i][c], line[i + 2 * r][c]));
                }
            }
        }
        out
    }
}

/// The mean of a window that runs along a line; beyond its ends is nothing.
fn run(from: &[Light], to: &mut Vec<Light>, back: usize, forth: usize) {
    to.clear();
    let size = (back + forth + 1) as f64;
    let mut sum = [0.0_f64; 4];
    let add = |sum: &mut [f64; 4], d: Option<&Light>, sign: f64| {
        if let Some(d) = d {
            for (s, v) in sum.iter_mut().zip(d) {
                *s += f64::from(*v) * sign;
            }
        }
    };
    for d in from.iter().take(forth) {
        add(&mut sum, Some(d), 1.0);
    }
    for i in 0..from.len() {
        add(&mut sum, from.get(i + forth), 1.0);
        to.push(sum.map(|s| (s / size).max(0.0) as f32));
        if let Some(gone) = i.checked_sub(back) {
            add(&mut sum, from.get(gone), -1.0);
        }
    }
}

/// The matrix of `feColorMatrix` for the kinds that are named.
pub fn color_matrix(kind: &str, values: &[f64]) -> Option<[f32; 20]> {
    let first = values.first().copied();
    let mut m = [0.0_f64; 20];
    let rgb = |m: &mut [f64; 20], n: [f64; 9]| {
        for (i, v) in n.into_iter().enumerate() {
            m[i / 3 * 5 + i % 3] = v;
        }
        m[18] = 1.0;
    };
    match kind {
        "saturate" => {
            let s = first.unwrap_or(1.0);
            let f = |own: f64, r: f64| {
                if own > 0.0 {
                    r + (1.0 - r) * s
                } else {
                    r - r * s
                }
            };
            let (r, g, b) = (0.213, 0.715, 0.072);
            rgb(
                &mut m,
                [
                    f(1.0, r),
                    f(0.0, g),
                    f(0.0, b),
                    f(0.0, r),
                    f(1.0, g),
                    f(0.0, b),
                    f(0.0, r),
                    f(0.0, g),
                    f(1.0, b),
                ],
            );
        }
        "hueRotate" => {
            let (s, c) = first.unwrap_or(0.0).to_radians().sin_cos();
            rgb(
                &mut m,
                [
                    0.213 + c * 0.787 - s * 0.213,
                    0.715 - c * 0.715 - s * 0.715,
                    0.072 - c * 0.072 + s * 0.928,
                    0.213 - c * 0.213 + s * 0.143,
                    0.715 + c * 0.285 + s * 0.140,
                    0.072 - c * 0.072 - s * 0.283,
                    0.213 - c * 0.213 - s * 0.787,
                    0.715 - c * 0.715 + s * 0.715,
                    0.072 + c * 0.928 + s * 0.072,
                ],
            );
        }
        "luminanceToAlpha" => {
            m[15..18].copy_from_slice(&[0.2126, 0.7152, 0.0722]);
        }
        _ => m = values.get(..20)?.try_into().ok()?,
    }
    Some(m.map(|v| v as f32))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dot() -> Film {
        let mut f = Film::new(21, 21, false);
        f.data[10 * 21 + 10] = [0.5, 0.0, 0.0, 1.0];
        f
    }

    #[test]
    fn a_blur_keeps_the_middle_and_the_sum() {
        for s in [1.0, 1.5, 2.0] {
            let f = dot().blurred(s, s);
            let sum: f32 = f.data.iter().map(|d| d[3]).sum();
            assert!((sum - 1.0).abs() < 0.01, "{s}: {sum}");
            let at = |x: usize, y: usize| f.data[y * 21 + x][3];
            assert!((at(8, 10) - at(12, 10)).abs() < 1.0e-5, "{s}");
            assert!((at(10, 8) - at(10, 12)).abs() < 1.0e-5, "{s}");
            assert!(at(10, 10) > at(11, 10));
        }
    }

    #[test]
    fn a_dot_grows_and_is_lost_again() {
        let f = dot().grown(2.0, 1.0, true);
        assert_eq!(f.data.iter().filter(|d| d[3] > 0.0).count(), 15);
        let back = f.grown(2.0, 1.0, false);
        assert_eq!(back.data, dot().data);
        assert!(
            dot()
                .grown(1.0, 0.0, false)
                .data
                .iter()
                .all(|d| d[3] == 0.0)
        );
    }

    #[test]
    fn films_are_moved_and_counted_in_light_and_back() {
        let f = dot().moved(3.0, -4.0);
        assert_eq!(f.data[6 * 21 + 13][3], 1.0);
        let back = dot().with(true).with(false);
        assert!((back.data[220][0] - 0.5).abs() < 1.0e-5);
        // What is moved off the film is gone.
        assert!(dot().moved(-40.0, 0.0).data.iter().all(|d| d[3] == 0.0));
    }
}
