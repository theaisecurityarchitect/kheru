//! A sheet that lets through what is beneath it, and what it is painted with.

use std::cell::Cell;
use std::rc::Rc;

use crate::canvas::{Cover, Matrix};
use crate::pixels::Pixels;

/// Red, green, blue and how opaque, the colours multiplied by it.
pub type Dot = [u8; 4];

/// How many colours of a gradient are worked out.
const RAMP: usize = 1024;

/// What happens beyond the ends of a gradient.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spread {
    Pad,
    Reflect,
    Repeat,
}

/// What something is painted with. The matrices lead from the pixels back to
/// the measures of the paint.
pub enum Ink {
    Solid([u8; 4]),
    Linear {
        ramp: Vec<Dot>,
        spread: Spread,
        from: (f64, f64),
        to: (f64, f64),
        back: Matrix,
    },
    Radial {
        ramp: Vec<Dot>,
        spread: Spread,
        center: (f64, f64),
        r: f64,
        focus: (f64, f64),
        fr: f64,
        back: Matrix,
    },
    /// A tile, again and again; the matrix leads to its pixels.
    Tile {
        tile: Rc<Surface>,
        back: Matrix,
    },
    /// A picture, once.
    Picture {
        pixels: Rc<Pixels>,
        back: Matrix,
    },
}

pub fn multiplied(c: [u8; 4]) -> Dot {
    let f = |v: u8| ((u32::from(v) * u32::from(c[3]) + 127) / 255) as u8;
    [f(c[0]), f(c[1]), f(c[2]), c[3]]
}

/// The colours between the stops of a gradient.
pub fn ramp(stops: &[(f64, [u8; 4])]) -> Vec<Dot> {
    let along = |t: f64| {
        let Some(next) = stops.iter().position(|s| s.0 > t) else {
            return stops.last().map_or([0; 4], |s| s.1);
        };
        if next == 0 {
            return stops[0].1;
        }
        let ((a, x), (b, y)) = (stops[next - 1], stops[next]);
        let part = (t - a) / (b - a);
        std::array::from_fn(|i| {
            (f64::from(x[i]) + (f64::from(y[i]) - f64::from(x[i])) * part).round() as u8
        })
    };
    (0..=RAMP)
        .map(|i| multiplied(along(i as f64 / RAMP as f64)))
        .collect()
}

fn on(ramp: &[Dot], spread: Spread, t: f64) -> Dot {
    let t = match spread {
        Spread::Pad => t.clamp(0.0, 1.0),
        Spread::Repeat => t.rem_euclid(1.0),
        Spread::Reflect => {
            let t = t.rem_euclid(2.0);
            if t > 1.0 { 2.0 - t } else { t }
        }
    };
    let i = (t * RAMP as f64).round() as usize;
    ramp.get(i.min(RAMP)).copied().unwrap_or([0; 4])
}

impl Ink {
    fn at(&self, x: f64, y: f64) -> Dot {
        match self {
            Self::Solid(c) => multiplied(*c),
            Self::Linear {
                ramp,
                spread,
                from,
                to,
                back,
            } => {
                let (u, v) = back.apply(x, y);
                let (dx, dy) = (to.0 - from.0, to.1 - from.1);
                let t = ((u - from.0) * dx + (v - from.1) * dy) / (dx * dx + dy * dy);
                on(ramp, *spread, t)
            }
            Self::Radial {
                ramp,
                spread,
                center,
                r,
                focus,
                fr,
                back,
            } => {
                // The largest circle through the place, of those between the
                // focus and the edge and beyond.
                let (u, v) = back.apply(x, y);
                let (px, py) = (u - focus.0, v - focus.1);
                let (cx, cy) = (center.0 - focus.0, center.1 - focus.1);
                let dr = r - fr;
                let a = cx * cx + cy * cy - dr * dr;
                let b = px * cx + py * cy + fr * dr;
                let c = px * px + py * py - fr * fr;
                let found = if a.abs() < 1.0e-9 * r * r {
                    Some(c / (2.0 * b))
                } else {
                    let root = b * b - a * c;
                    if root < 0.0 {
                        None
                    } else {
                        let root = root.sqrt();
                        let (s, t) = ((b + root) / a, (b - root) / a);
                        let (low, high) = (s.min(t), s.max(t));
                        Some(if fr + high * dr >= 0.0 { high } else { low })
                    }
                };
                match found {
                    Some(t) if t.is_finite() && fr + t * dr >= 0.0 => on(ramp, *spread, t),
                    _ => [0; 4],
                }
            }
            Self::Tile { tile, back } => {
                let (u, v) = back.apply(x, y);
                tile.around(u, v)
            }
            Self::Picture { pixels, back } => {
                let (u, v) = back.apply(x, y);
                multiplied(pixels.sample(u, v))
            }
        }
    }
}

/// How the colours of two layers are mixed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blend {
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    Dodge,
    Burn,
    Hard,
    Soft,
    Difference,
    Exclusion,
    /// Of the colour above only the hue, how full it is, both, or how light.
    Hue,
    Fullness,
    Tint,
    Lightness,
    /// Bit by bit, as old drawings of Windows do; no SVG asks for it.
    Bits,
}

impl Blend {
    pub fn read(name: &str) -> Option<Self> {
        Some(match name {
            "normal" => Self::Normal,
            "multiply" => Self::Multiply,
            "screen" => Self::Screen,
            "overlay" => Self::Overlay,
            "darken" => Self::Darken,
            "lighten" => Self::Lighten,
            "color-dodge" => Self::Dodge,
            "color-burn" => Self::Burn,
            "hard-light" => Self::Hard,
            "soft-light" => Self::Soft,
            "difference" => Self::Difference,
            "exclusion" => Self::Exclusion,
            "hue" => Self::Hue,
            "saturation" => Self::Fullness,
            "color" => Self::Tint,
            "luminosity" => Self::Lightness,
            "x-xor" => Self::Bits,
            _ => return None,
        })
    }

    /// Of one channel, the colours not multiplied: what is beneath, what is
    /// above.
    fn mix(self, b: f32, s: f32) -> f32 {
        let hard = |b: f32, s: f32| {
            if s <= 0.5 {
                2.0 * b * s
            } else {
                1.0 - 2.0 * (1.0 - b) * (1.0 - s)
            }
        };
        match self {
            Self::Normal => s,
            Self::Multiply => b * s,
            Self::Screen => b + s - b * s,
            Self::Overlay => hard(s, b),
            Self::Darken => b.min(s),
            Self::Lighten => b.max(s),
            Self::Dodge if b <= 0.0 => 0.0,
            Self::Dodge if s >= 1.0 => 1.0,
            Self::Dodge => (b / (1.0 - s)).min(1.0),
            Self::Burn if b >= 1.0 => 1.0,
            Self::Burn if s <= 0.0 => 0.0,
            Self::Burn => 1.0 - ((1.0 - b) / s).min(1.0),
            Self::Hard => hard(b, s),
            Self::Soft if s <= 0.5 => b - (1.0 - 2.0 * s) * b * (1.0 - b),
            Self::Soft => {
                let d = if b <= 0.25 {
                    ((16.0 * b - 12.0) * b + 4.0) * b
                } else {
                    b.sqrt()
                };
                b + (2.0 * s - 1.0) * (d - b)
            }
            Self::Difference => (b - s).abs(),
            Self::Exclusion => b + s - 2.0 * b * s,
            // These look at all three at once, see `whole`.
            Self::Hue | Self::Fullness | Self::Tint | Self::Lightness => s,
            Self::Bits => {
                let of = |v: f32| (v * 255.0).round() as u8;
                f32::from(of(b) ^ of(s)) / 255.0
            }
        }
    }

    /// Of a whole colour, for the kinds that need it.
    fn whole(self, b: [f32; 3], s: [f32; 3]) -> Option<[f32; 3]> {
        let light = |c: [f32; 3]| 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
        let ends = |c: [f32; 3]| (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
        let full = |c: [f32; 3]| ends(c).1 - ends(c).0;
        // As light as asked, kept within what can be shown.
        let lit = |c: [f32; 3], l: f32| {
            let d = l - light(c);
            let mut c = c.map(|v| v + d);
            let (low, high) = ends(c);
            if low < 0.0 {
                c = c.map(|v| l + (v - l) * l / (l - low));
            }
            if high > 1.0 {
                c = c.map(|v| l + (v - l) * (1.0 - l) / (high - l));
            }
            c
        };
        let filled = |c: [f32; 3], f: f32| {
            let (low, high) = ends(c);
            if high > low {
                c.map(|v| (v - low) * f / (high - low))
            } else {
                [0.0; 3]
            }
        };
        Some(match self {
            Self::Hue => lit(filled(s, full(b)), light(b)),
            Self::Fullness => lit(filled(b, full(s)), light(b)),
            Self::Tint => lit(s, light(b)),
            Self::Lightness => lit(b, light(s)),
            _ => return None,
        })
    }

    /// Two dots, multiplied by how opaque they are, from 0 to 1.
    pub fn dots(self, below: [f32; 4], above: [f32; 4]) -> [f32; 4] {
        let (ab, a) = (below[3], above[3]);
        let whole = (a > 0.0 && ab > 0.0)
            .then(|| {
                let of = |d: [f32; 4], a: f32| [0, 1, 2].map(|i| (d[i] / a).min(1.0));
                self.whole(of(below, ab), of(above, a))
            })
            .flatten();
        std::array::from_fn(|i| {
            if i == 3 {
                return a + ab * (1.0 - a);
            }
            let rest = below[i] * (1.0 - a) + above[i] * (1.0 - ab);
            if self == Self::Normal || a <= 0.0 || ab <= 0.0 {
                return above[i] + below[i] * (1.0 - a);
            }
            if let Some(c) = whole {
                return rest + a * ab * c[i].clamp(0.0, 1.0);
            }
            rest + a * ab * self.mix((below[i] / ab).min(1.0), (above[i] / a).min(1.0))
        })
    }
}

/// A sheet. It knows the box outside of which nothing was painted, so that
/// many layers with little on them stay cheap.
#[derive(Debug)]
pub struct Surface {
    pub width: usize,
    pub height: usize,
    pub data: Vec<Dot>,
    /// From the left, from the top, to the right, to the bottom.
    pub used: [usize; 4],
    _held: Option<Held>,
}

/// How many dots there may still be in all sheets together.
pub struct Room(Rc<Cell<usize>>);

impl Room {
    pub fn new(dots: usize) -> Self {
        Self(Rc::new(Cell::new(dots)))
    }

    pub fn has(&self, dots: usize) -> bool {
        self.0.get() >= dots
    }

    /// An empty sheet that gives its room back when it is no longer needed.
    pub fn sheet(&self, width: usize, height: usize) -> Surface {
        let dots = (width * height).min(self.0.get());
        self.0.set(self.0.get() - dots);
        Surface {
            _held: Some(Held(Rc::clone(&self.0), dots)),
            ..Surface::new(width, height)
        }
    }
}

#[derive(Debug)]
struct Held(Rc<Cell<usize>>, usize);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.set(self.0.get() + self.1);
    }
}

const NOTHING: [usize; 4] = [usize::MAX, usize::MAX, 0, 0];

impl Surface {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            data: vec![[0; 4]; width * height],
            used: NOTHING,
            _held: None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.used[0] >= self.used[2] || self.used[1] >= self.used[3]
    }

    pub fn clear(&mut self) {
        self.outside([0; 4]);
        self.used = NOTHING;
    }

    /// Takes away what lies outside of a box.
    pub fn outside(&mut self, keep: [usize; 4]) {
        if self.is_empty() {
            return;
        }
        let [l, t, r, b] = self.used;
        for y in t..b {
            let row = &mut self.data[y * self.width + l..y * self.width + r];
            if y < keep[1] || y >= keep[3] || keep[0] >= keep[2] {
                row.fill([0; 4]);
                continue;
            }
            let to = keep[0].clamp(l, r) - l;
            let from = keep[2].clamp(l, r) - l;
            row[..to].fill([0; 4]);
            row[from..].fill([0; 4]);
        }
        self.used = [
            l.max(keep[0]),
            t.max(keep[1]),
            r.min(keep[2]),
            b.min(keep[3]),
        ];
        if self.is_empty() {
            self.used = NOTHING;
        }
    }

    /// Notes that something in this box changes.
    pub fn touch(&mut self, [l, t, r, b]: [usize; 4]) {
        let u = self.used;
        self.used = [u[0].min(l), u[1].min(t), u[2].max(r), u[3].max(b)];
    }

    /// The box of a cover on this sheet.
    fn box_of(&self, c: &Cover) -> Option<[usize; 4]> {
        let cut = |from: i64, size: usize, most: usize| {
            let a = from.clamp(0, most as i64) as usize;
            let b = (from + size as i64).clamp(0, most as i64) as usize;
            (a, b)
        };
        let (l, r) = cut(c.left, c.width, self.width);
        let (t, b) = cut(c.top, c.height, self.height);
        (l < r && t < b).then_some([l, t, r, b])
    }

    pub fn paint(&mut self, cover: &Cover, ink: &Ink, opacity: f64) {
        let Some([l, t, r, b]) = self.box_of(cover) else {
            return;
        };
        self.touch([l, t, r, b]);
        let opacity = (opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
        let solid = match ink {
            Ink::Solid(c) => Some(multiplied(*c)),
            _ => None,
        };
        for y in t..b {
            let line = (y as i64 - cover.top) as usize * cover.width;
            let skip = (l as i64 - cover.left) as usize;
            let alphas = &cover.alpha[line + skip..line + skip + (r - l)];
            let row = &mut self.data[y * self.width + l..y * self.width + r];
            for (i, (to, a)) in row.iter_mut().zip(alphas).enumerate() {
                if *a == 0 {
                    continue;
                }
                let dot = solid.unwrap_or_else(|| ink.at((l + i) as f64 + 0.5, y as f64 + 0.5));
                over(to, dot, (u32::from(*a) * opacity + 127) / 255);
            }
        }
    }

    /// Lays another sheet of the same size over this one.
    pub fn lay(&mut self, other: &Self, opacity: f64, blend: Blend) {
        if other.is_empty() {
            return;
        }
        let [l, t, r, b] = other.used;
        self.touch(other.used);
        let by = (opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
        for y in t..b {
            let range = y * self.width + l..y * self.width + r;
            for (to, dot) in self.data[range.clone()].iter_mut().zip(&other.data[range]) {
                if dot[3] == 0 {
                    continue;
                }
                if blend == Blend::Normal {
                    over(to, *dot, by);
                } else {
                    let f = |d: Dot| d.map(|v| f32::from(v) / 255.0);
                    let above = f(*dot).map(|v| v * by as f32 / 255.0);
                    *to = blend.dots(f(*to), above).map(|v| (v * 255.0).round() as u8);
                }
            }
        }
    }

    /// Keeps of every pixel as much as a function says, from 0 to 255.
    pub fn keep(&mut self, share: impl Fn(usize) -> u8) {
        if self.is_empty() {
            return;
        }
        let [l, t, r, b] = self.used;
        for y in t..b {
            for i in y * self.width + l..y * self.width + r {
                let s = u32::from(share(i));
                self.data[i] = self.data[i].map(|v| ((u32::from(v) * s + 127) / 255) as u8);
            }
        }
    }

    /// Keeps what a cover covers.
    pub fn keep_cover(&mut self, cover: Option<&Cover>) {
        let Some((c, at)) = cover.and_then(|c| Some((c, self.box_of(c)?))) else {
            self.clear();
            return;
        };
        self.outside(at);
        let width = self.width;
        self.keep(|i| {
            let (x, y) = ((i % width) as i64 - c.left, (i / width) as i64 - c.top);
            c.alpha[y as usize * c.width + x as usize]
        });
    }

    /// The dot at a place between the pixels, as if the sheet went on and on.
    fn around(&self, u: f64, v: f64) -> Dot {
        if !(u.is_finite() && v.is_finite()) {
            return [0; 4];
        }
        let (u, v) = (u - 0.5, v - 0.5);
        let (fx, fy) = (u - u.floor(), v - v.floor());
        let at = |dx: f64, dy: f64| {
            let x = (u.floor() + dx).rem_euclid(self.width as f64) as usize;
            let y = (v.floor() + dy).rem_euclid(self.height as f64) as usize;
            self.data[y.min(self.height - 1) * self.width + x.min(self.width - 1)]
        };
        let (a, b, c, d) = (at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0), at(1.0, 1.0));
        std::array::from_fn(|i| {
            let top = f64::from(a[i]) * (1.0 - fx) + f64::from(b[i]) * fx;
            let low = f64::from(c[i]) * (1.0 - fx) + f64::from(d[i]) * fx;
            (top * (1.0 - fy) + low * fy).round() as u8
        })
    }
}

/// One dot over another, weakened to so many parts of 255.
fn over(to: &mut Dot, dot: Dot, by: u32) {
    let rest = 65_025 - u32::from(dot[3]) * by;
    for (t, d) in to.iter_mut().zip(dot) {
        *t = ((u32::from(d) * by * 255 + u32::from(*t) * rest + 32_512) / 65_025).min(255) as u8;
    }
}
