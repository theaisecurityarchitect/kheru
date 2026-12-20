//! The rarer steps of filters: noise, light, distortion, sums of neighbours
//! and tiles. The rules are those of the W3C's Filter Effects.

use super::filter::Film;
use crate::canvas::Matrix;

/// A size of the table behind the noise.
const CELLS: usize = 256;

/// Noise as `feTurbulence` defines it: every program gets the same from the
/// same seed.
pub struct Noise {
    order: Vec<usize>,
    slopes: Vec<[[f64; 2]; 4]>,
}

/// The next number of the row the definition prescribes.
fn next(seed: i64) -> i64 {
    const MOST: i64 = 2_147_483_647;
    let n = 16_807 * (seed % 127_773) - 2_836 * (seed / 127_773);
    if n <= 0 { n + MOST } else { n }
}

impl Noise {
    pub fn new(seed: f64) -> Self {
        // Seeds are cut to whole numbers, and none is below one.
        let seed = seed.clamp(-2.0e9, 2.0e9) as i64;
        let mut seed = if seed <= 0 {
            -(seed % 2_147_483_646) + 1
        } else {
            seed
        }
        .min(2_147_483_646);
        let mut order: Vec<usize> = (0..CELLS).collect();
        let mut slopes = vec![[[0.0; 2]; 4]; CELLS];
        for channel in 0..4 {
            for cell in &mut slopes {
                let mut pair = [0.0; 2];
                for v in &mut pair {
                    seed = next(seed);
                    *v = ((seed % (2 * CELLS as i64)) - CELLS as i64) as f64 / CELLS as f64;
                }
                let long = pair[0].hypot(pair[1]).max(1.0e-12);
                cell[channel] = pair.map(|v| v / long);
            }
        }
        for i in (1..CELLS).rev() {
            seed = next(seed);
            order.swap(i, (seed % CELLS as i64) as usize);
        }
        // The table goes on from its beginning.
        let more: Vec<usize> = order
            .iter()
            .chain(&order)
            .copied()
            .take(CELLS + 2)
            .collect();
        order.extend(more);
        let more: Vec<_> = slopes
            .iter()
            .chain(&slopes)
            .copied()
            .take(CELLS + 2)
            .collect();
        slopes.extend(more);
        Self { order, slopes }
    }

    /// One layer of noise for the four channels. With `wrap` the cells begin
    /// anew after so many, from a first one on.
    fn layer(&self, x: f64, y: f64, wrap: Option<[i64; 4]>) -> [f64; 4] {
        let cut = |v: f64| {
            let t = v + 4096.0;
            let whole = t.floor();
            (whole as i64, t - whole)
        };
        let ((mut x0, fx), (mut y0, fy)) = (cut(x), cut(y));
        let (mut x1, mut y1) = (x0 + 1, y0 + 1);
        if let Some([wide, high, from_x, from_y]) = wrap {
            for (v, size, from) in [
                (&mut x0, wide, from_x),
                (&mut x1, wide, from_x),
                (&mut y0, high, from_y),
                (&mut y1, high, from_y),
            ] {
                if *v >= from {
                    *v -= size;
                }
            }
        }
        let cell = |v: i64| v.rem_euclid(CELLS as i64) as usize;
        let (x0, x1, y0, y1) = (cell(x0), cell(x1), cell(y0), cell(y1));
        let (i, j) = (self.order[x0], self.order[x1]);
        let corners = [
            self.order[i + y0],
            self.order[j + y0],
            self.order[i + y1],
            self.order[j + y1],
        ];
        let soft = |t: f64| t * t * (3.0 - 2.0 * t);
        let (sx, sy) = (soft(fx), soft(fy));
        std::array::from_fn(|c| {
            let at = |k: usize, dx: f64, dy: f64| {
                let s = self.slopes[corners[k]][c];
                dx * s[0] + dy * s[1]
            };
            let above = at(0, fx, fy) + sx * (at(1, fx - 1.0, fy) - at(0, fx, fy));
            let low = at(2, fx, fy - 1.0);
            let below = low + sx * (at(3, fx - 1.0, fy - 1.0) - low);
            above + sy * (below - above)
        })
    }
}

/// What `feTurbulence` asks for.
#[derive(Debug, Clone, Copy)]
pub struct Grain {
    pub rate: (f64, f64),
    pub layers: u32,
    pub fractal: bool,
    /// The box whose edges are to fit together.
    pub stitch: Option<[f64; 4]>,
}

impl Film {
    /// Fills it with noise; `back` leads from its pixels to the numbers of
    /// the drawing. `late` is asked after every row.
    pub fn noise(
        &mut self,
        noise: &Noise,
        grain: Grain,
        back: &Matrix,
        late: &mut dyn FnMut() -> bool,
    ) {
        let mut rate = grain.rate;
        let mut wrap = None;
        if let Some([x, y, w, h]) = grain.stitch {
            // The rate is moved a little, so that whole cells fill the box.
            let fit = |rate: f64, long: f64| {
                if rate <= 0.0 || long <= 0.0 {
                    return rate;
                }
                let (low, high) = ((long * rate).floor() / long, (long * rate).ceil() / long);
                if low > 0.0 && rate / low < high / rate {
                    low
                } else {
                    high
                }
            };
            rate = (fit(rate.0, w), fit(rate.1, h));
            let cells = |v: f64| (v + 0.5).clamp(0.0, 1.0e9) as i64;
            let (wide, high) = (cells(w * rate.0), cells(h * rate.1));
            let from = |v: f64| v.clamp(-1.0e9, 1.0e9) as i64 + 4096;
            wrap = Some([wide, high, from(x * rate.0) + wide, from(y * rate.1) + high]);
        }
        let width = self.width.max(1);
        for (row, line) in self.data.chunks_exact_mut(width).enumerate() {
            if late() {
                return;
            }
            for (column, dot) in line.iter_mut().enumerate() {
                let (x, y) = back.apply(column as f64 + 0.5, row as f64 + 0.5);
                let (mut x, mut y) = (x * rate.0, y * rate.1);
                let mut sum = [0.0; 4];
                let mut share = 1.0;
                let mut wrap = wrap;
                for _ in 0..grain.layers {
                    // Beyond this the cells say nothing any more.
                    if !(x.abs() < 1.0e12 && y.abs() < 1.0e12) {
                        break;
                    }
                    let n = noise.layer(x, y, wrap);
                    for (s, n) in sum.iter_mut().zip(n) {
                        *s += if grain.fractal { n } else { n.abs() } / share;
                    }
                    (x, y, share) = (x * 2.0, y * 2.0, share * 2.0);
                    if let Some([w, h, fx, fy]) = &mut wrap {
                        *w = w.saturating_mul(2);
                        *h = h.saturating_mul(2);
                        *fx = fx.saturating_mul(2).saturating_sub(4096);
                        *fy = fy.saturating_mul(2).saturating_sub(4096);
                    }
                }
                let c = sum.map(|s| {
                    let v = if grain.fractal { (s + 1.0) / 2.0 } else { s };
                    v.clamp(0.0, 1.0) as f32
                });
                *dot = [c[0] * c[3], c[1] * c[3], c[2] * c[3], c[3]];
            }
        }
    }

    fn dot(&self, x: i64, y: i64) -> [f32; 4] {
        if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 {
            return [0.0; 4];
        }
        self.data[y as usize * self.width + x as usize]
    }

    /// Takes every pixel from where two channels of a map point to.
    pub fn displaced(&self, map: &Self, m: &Matrix, by: f64, channels: (usize, usize)) -> Self {
        let mut out = Self::new(self.width, self.height, self.linear);
        let [a, b, c, d, ..] = m.0;
        for (i, (to, p)) in out.data.iter_mut().zip(&map.data).enumerate() {
            let (x, y) = (i % self.width, i / self.width);
            let of = |c: usize| {
                let v = if c == 3 {
                    p[3]
                } else if p[3] > 0.0 {
                    (p[c] / p[3]).min(1.0)
                } else {
                    0.0
                };
                by * (f64::from(v) - 0.5)
            };
            let (dx, dy) = (of(channels.0), of(channels.1));
            let (sx, sy) = (
                x as f64 + 0.5 + a * dx + c * dy,
                y as f64 + 0.5 + b * dx + d * dy,
            );
            if sx.abs() < 1.0e9 && sy.abs() < 1.0e9 {
                *to = self.dot(sx.floor() as i64, sy.floor() as i64);
            }
        }
        out
    }

    /// Repeats a box of it over all.
    pub fn tiled(&self, [l, t, r, b]: [f64; 4]) -> Self {
        let cut = |v: f64, most: usize| v.round().clamp(0.0, most as f64) as usize;
        let (l, r) = (cut(l, self.width), cut(r, self.width));
        let (t, b) = (cut(t, self.height), cut(b, self.height));
        let mut out = Self::new(self.width, self.height, self.linear);
        if l >= r || t >= b {
            return out;
        }
        let near = |v: usize, from: usize, size: usize| {
            from + (v as i64 - from as i64).rem_euclid(size as i64) as usize
        };
        for (i, to) in out.data.iter_mut().enumerate() {
            let (x, y) = (
                near(i % self.width, l, r - l),
                near(i / self.width, t, b - t),
            );
            *to = self.data[y * self.width + x];
        }
        out
    }

    /// Sums of neighbours, each with its weight.
    pub fn convolved(&self, k: &Kernel, scale: (f64, f64), late: &mut dyn FnMut() -> bool) -> Self {
        let mut out = Self::new(self.width, self.height, self.linear);
        let (w, h) = (self.width as i64, self.height as i64);
        let (columns, rows) = k.size;
        let plain = |d: [f32; 4]| {
            if k.keep_alpha && d[3] > 0.0 {
                [d[0] / d[3], d[1] / d[3], d[2] / d[3], d[3]]
            } else {
                d
            }
        };
        for y in 0..h {
            if late() {
                break;
            }
            for x in 0..w {
                let mut sum = [0.0_f64; 4];
                for (i, weight) in k.weights.iter().enumerate() {
                    if *weight == 0.0 {
                        continue;
                    }
                    // The table stands on its head.
                    let (column, row) = (columns - 1 - i % columns, rows - 1 - i / columns);
                    let off = |v: usize, target: usize, scale: f64| {
                        ((v as f64 - target as f64) * scale)
                            .round()
                            .clamp(-1.0e9, 1.0e9) as i64
                    };
                    let mut sx = x + off(column, k.target.0, scale.0);
                    let mut sy = y + off(row, k.target.1, scale.1);
                    match k.edge {
                        Edge::Same => (sx, sy) = (sx.clamp(0, w - 1), sy.clamp(0, h - 1)),
                        Edge::Wrap => (sx, sy) = (sx.rem_euclid(w), sy.rem_euclid(h)),
                        Edge::None => {}
                    }
                    let d = plain(self.dot(sx, sy));
                    for (s, v) in sum.iter_mut().zip(d) {
                        *s += f64::from(v) * weight;
                    }
                }
                let own = self.dot(x, y)[3];
                let c = sum.map(|s| (s / k.divisor) as f32);
                out.data[(y * w + x) as usize] = if k.keep_alpha {
                    let f = |v: f32| (v + k.bias).clamp(0.0, 1.0) * own;
                    [f(c[0]), f(c[1]), f(c[2]), own]
                } else {
                    let a = (c[3] + k.bias * own).clamp(0.0, 1.0);
                    let f = |v: f32| (v + k.bias * own).clamp(0.0, a);
                    [f(c[0]), f(c[1]), f(c[2]), a]
                };
            }
        }
        out
    }

    /// Light that falls on the film, as if what is opaque stood out of it.
    /// `lead` leads from the numbers of the drawing to its pixels.
    pub fn lit(
        &self,
        light: &Light,
        lead: &Matrix,
        scale: f64,
        late: &mut dyn FnMut() -> bool,
    ) -> Self {
        let mut out = Self::new(self.width, self.height, self.linear);
        let (w, h) = (self.width as i64, self.height as i64);
        let back = lead.inverse().unwrap_or(Matrix::ONE);
        let alpha = |x: i64, y: i64| {
            let (x, y) = (x.clamp(0, w - 1), y.clamp(0, h - 1));
            f64::from(self.data[(y * w + x) as usize][3])
        };
        for y in 0..h {
            if late() {
                break;
            }
            for x in 0..w {
                // How steep it is: at the edges only what is there counts.
                let slope = |along: bool| {
                    let (at, most) = if along { (x, w) } else { (y, h) };
                    let (a, b) = ((at - 1).max(0), (at + 1).min(most - 1));
                    if a == b {
                        return 0.0;
                    }
                    let (side, sides) = if along { (y, h) } else { (x, w) };
                    let (mut sum, mut weights) = (0.0, 0.0);
                    for (o, weight) in [(-1, 1.0), (0, 2.0), (1, 1.0)] {
                        let s = side + o;
                        if s < 0 || s >= sides {
                            continue;
                        }
                        let of = |v: i64| if along { alpha(v, s) } else { alpha(s, v) };
                        sum += weight * (of(b) - of(a));
                        weights += weight;
                    }
                    sum / weights / (b - a) as f64
                };
                let n = unit([
                    -light.height * slope(true) * scale,
                    -light.height * slope(false) * scale,
                    1.0,
                ]);
                let (ux, uy) = back.apply(x as f64 + 0.5, y as f64 + 0.5);
                let here = [ux, uy, light.height * alpha(x, y)];
                let (to, strong) = light.from.at(here);
                let share = match light.gloss {
                    None => light.share * dot(n, to),
                    Some(power) => {
                        let half = unit([to[0], to[1], to[2] + 1.0]);
                        light.share * dot(n, half).max(0.0).powf(power)
                    }
                };
                let c = light
                    .color
                    .map(|c| (f64::from(c) * strong * share).clamp(0.0, 1.0) as f32);
                let a = if light.gloss.is_some() {
                    c[0].max(c[1]).max(c[2])
                } else {
                    1.0
                };
                out.data[(y * w + x) as usize] = [c[0], c[1], c[2], a];
            }
        }
        out
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let long = dot(v, v).sqrt();
    if long > 1.0e-12 {
        v.map(|c| c / long)
    } else {
        [0.0, 0.0, 1.0]
    }
}

/// What is done at the edge for neighbours that are not there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Edge {
    Same,
    Wrap,
    None,
}

/// What `feConvolveMatrix` asks for.
#[derive(Debug, Clone)]
pub struct Kernel {
    pub size: (usize, usize),
    pub weights: Vec<f64>,
    pub divisor: f64,
    pub bias: f32,
    pub target: (usize, usize),
    pub edge: Edge,
    pub keep_alpha: bool,
}

/// Where light comes from.
#[derive(Debug, Clone, Copy)]
pub enum Source {
    /// From far away: the direction towards it.
    Far([f64; 3]),
    Point([f64; 3]),
    Spot {
        at: [f64; 3],
        /// The direction it shines in.
        to: [f64; 3],
        focus: f64,
        /// The cosine of half its cone.
        cone: f64,
    },
}

impl Source {
    /// The direction towards it from a place, and how much arrives there.
    fn at(&self, here: [f64; 3]) -> ([f64; 3], f64) {
        let towards = |p: [f64; 3]| unit([p[0] - here[0], p[1] - here[1], p[2] - here[2]]);
        match *self {
            Self::Far(d) => (d, 1.0),
            Self::Point(p) => (towards(p), 1.0),
            Self::Spot {
                at,
                to,
                focus,
                cone,
            } => {
                let l = towards(at);
                let aside = -dot(l, to);
                let strong = if aside <= 0.0 || aside < cone {
                    0.0
                } else {
                    aside.powf(focus)
                };
                (l, strong)
            }
        }
    }
}

/// What `feDiffuseLighting` and `feSpecularLighting` ask for.
#[derive(Debug, Clone, Copy)]
pub struct Light {
    pub from: Source,
    pub height: f64,
    pub share: f64,
    /// How small the shine is; a dull surface has none.
    pub gloss: Option<f64>,
    pub color: [f32; 3],
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_row_of_numbers_is_the_one_prescribed() {
        // The definition names the number after ten thousand steps.
        let mut seed = 1;
        for _ in 0..10_000 {
            seed = next(seed);
        }
        assert_eq!(seed, 1_043_618_065);
    }

    #[test]
    fn noise_is_soft_and_stitched_tiles_fit() {
        let noise = Noise::new(3.0);
        let film = |stitch, at: f64| {
            let mut f = Film::new(40, 10, true);
            let grain = Grain {
                rate: (0.07, 0.07),
                layers: 2,
                fractal: true,
                stitch,
            };
            f.noise(&noise, grain, &Matrix::shift(at, 0.0), &mut || false);
            f
        };
        let a = film(None, 0.0);
        let steps = a.data.windows(2).take(39);
        assert!(steps.clone().all(|w| (w[0][3] - w[1][3]).abs() < 0.2));
        assert!(steps.clone().any(|w| w[0] != w[1]));
        // What follows on the right end of a tile is its left end.
        let tile = Some([0.0, 0.0, 40.0, 40.0]);
        let (a, b) = (film(tile, 0.0), film(tile, 39.0));
        let far = (b.data[0][3] - a.data[0][3]).abs();
        assert!(far < 0.15, "{far}");
    }

    #[test]
    fn light_falls_from_its_side() {
        // A step: opaque on the right.
        let mut f = Film::new(20, 20, true);
        for (i, d) in f.data.iter_mut().enumerate() {
            if i % 20 >= 10 {
                *d = [0.0, 0.0, 0.0, 1.0];
            }
        }
        let lit = |from| {
            let light = Light {
                from,
                height: 2.0,
                share: 1.0,
                gloss: None,
                color: [1.0; 3],
            };
            f.lit(&light, &Matrix::ONE, 1.0, &mut || false).data[10 * 20 + 10][0]
        };
        let (left, right) = (
            lit(Source::Far([-0.7, 0.0, 0.7])),
            lit(Source::Far([0.7, 0.0, 0.7])),
        );
        assert!(left > 0.8 && right < 0.1, "{left} {right}");
        let far = lit(Source::Spot {
            at: [0.0, 10.0, 5.0],
            to: [0.0, 0.0, -1.0],
            focus: 1.0,
            cone: 0.9,
        });
        assert_eq!(far, 0.0);
    }
}
