//! Goes through the steps of a filter.

use std::collections::HashMap;

use super::filter::{Curve, Film, Join, color_matrix};
use super::path::numbers;
use super::rare::{Edge, Grain, Kernel, Light, Noise, Source};
use super::style::{Own, Style, length};
use super::surface::{Blend, Surface};
use super::{Area, MAX_FILMS, Painter, around, bounds, shares_of};
use crate::canvas::Matrix;

/// The most neighbours that are summed up for a pixel.
const MAX_WEIGHTS: usize = 625;

impl<'a> Painter<'a, '_> {
    /// Changes a sheet by a filter.
    pub fn filter(
        &mut self,
        at: usize,
        area: Option<Area>,
        style: &Style<'a>,
        m: &Matrix,
        sheet: &mut Surface,
    ) {
        let book = self.book;
        let outer = Style {
            view: style.view,
            ..book.natural(at)
        };
        let region = self.region(at, "filterUnits", area, &outer);
        let pixels = region.and_then(|r| bounds(&around(r).moved(m)));
        let Some(b) = pixels else {
            sheet.clear();
            return;
        };
        let cut = |v: f64, most: usize| v.clamp(0.0, most as f64) as usize;
        let (l, t) = (
            cut(b[0].floor(), sheet.width),
            cut(b[1].floor(), sheet.height),
        );
        let (r, b) = (
            cut(b[2].ceil(), sheet.width),
            cut(b[3].ceil(), sheet.height),
        );
        if l >= r || t >= b {
            sheet.clear();
            return;
        }
        let (w, h) = (r - l, b - t);
        let whole = Film::of(sheet, l, t, w, h);
        // Measures within the filter may be shares of the box of the element.
        let shares = book.get(at, "primitiveUnits") == Some("objectBoundingBox");
        let unit = match area {
            Some(a) if shares => shares_of(a),
            _ => Matrix::ONE,
        };
        let lead = Matrix::shift(-(l as f64), -(t as f64))
            .then_inner(*m)
            .then_inner(unit);
        let [a, c, d, e, ..] = lead.0;
        let scale = (a.hypot(c), d.hypot(e));
        let steps = &book.nodes[at].below;
        // Only what a later step asks for by name is kept.
        let mut asked: HashMap<&str, usize> = HashMap::new();
        for (i, n) in steps.iter().enumerate() {
            let below = book.nodes[*n].below.iter();
            for el in below.chain([n]).map(|n| book.nodes[*n].el) {
                for name in ["in", "in2"].iter().filter_map(|k| el.attr(k)) {
                    asked.insert(name.trim(), i);
                }
            }
        }
        let mut kept: HashMap<&str, Film> = HashMap::new();
        let mut last: Option<Film> = None;
        for (i, n) in steps.iter().enumerate() {
            if self.late() {
                break;
            }
            if (kept.len() + 4) * w * h > MAX_FILMS {
                self.note("a filter with too many steps");
                break;
            }
            let (s, own) = book.style(*n, &outer);
            let get = |key: &str| book.get(*n, key);
            let input = |el: usize, key: &str, linear: bool| -> Film {
                let name = book.nodes[el].el.attr(key).map(str::trim);
                let film = match name {
                    Some("SourceGraphic") => whole.clone(),
                    Some("SourceAlpha") => whole.clone().alpha(),
                    Some(name) if kept.contains_key(name) => kept[name].clone(),
                    _ => last.clone().unwrap_or_else(|| whole.clone()),
                };
                film.with(linear)
            };
            let side = |key: &str, base: f64| {
                get(key).and_then(|v| length(v, if shares { 1.0 } else { base }, s.size))
            };
            let sides = (
                side("x", s.view.0),
                side("y", s.view.1),
                side("width", s.view.0),
                side("height", s.view.1),
            );
            let out = match book.name(*n) {
                "feMerge" => {
                    let mut sum = Film::new(w, h, s.light);
                    for node in &book.nodes[*n].below {
                        if self.late() {
                            break;
                        }
                        sum = input(*node, "in", s.light).joined(&sum, Join::Over);
                    }
                    Some(sum)
                }
                "feFlood" => Some(flood(w, h, &own, s.light)),
                "feGaussianBlur" => {
                    let (x, y) = pair(get("stdDeviation"), 0.0);
                    let film = input(*n, "in", s.light);
                    Some(if x < 0.0 || y < 0.0 {
                        film
                    } else {
                        film.blurred(x * scale.0, y * scale.1)
                    })
                }
                "feOffset" | "feDropShadow" => {
                    let usual = if book.name(*n) == "feOffset" {
                        0.0
                    } else {
                        2.0
                    };
                    let one = |key| get(key).and_then(|v| length(v, 1.0, 1.0));
                    let (dx, dy) = (one("dx").unwrap_or(usual), one("dy").unwrap_or(usual));
                    let (x, y) = (a * dx + d * dy, c * dx + e * dy);
                    let film = input(*n, "in", s.light);
                    if book.name(*n) == "feOffset" {
                        Some(film.moved(x, y))
                    } else {
                        let (sx, sy) = pair(get("stdDeviation"), 2.0);
                        let soft = film.clone().alpha();
                        let soft = soft.blurred(sx * scale.0, sy * scale.1).moved(x, y);
                        let shadow = flood(w, h, &own, s.light).joined(&soft, Join::In);
                        Some(film.joined(&shadow, Join::Over))
                    }
                }
                "feComposite" => {
                    let k = |key| {
                        let v = get(key).and_then(|v| v.parse::<f32>().ok());
                        v.filter(|v| v.is_finite()).unwrap_or(0.0)
                    };
                    let how = match get("operator").unwrap_or("over") {
                        "in" => Join::In,
                        "out" => Join::Out,
                        "atop" => Join::Atop,
                        "xor" => Join::Xor,
                        "lighter" => Join::Lighter,
                        "arithmetic" => Join::Sum([k("k1"), k("k2"), k("k3"), k("k4")]),
                        _ => Join::Over,
                    };
                    let below = input(*n, "in2", s.light);
                    Some(input(*n, "in", s.light).joined(&below, how))
                }
                "feBlend" => Blend::read(get("mode").unwrap_or("normal")).map(|how| {
                    let below = input(*n, "in2", s.light);
                    input(*n, "in", s.light).blended(&below, how)
                }),
                "feColorMatrix" => {
                    let values = numbers(get("values").unwrap_or_default());
                    let film = input(*n, "in", s.light);
                    Some(
                        match color_matrix(get("type").unwrap_or("matrix"), &values) {
                            Some(m) => film.recolored(&m),
                            None => film,
                        },
                    )
                }
                "feComponentTransfer" => {
                    let mut curves = [const { Curve::Same }; 4];
                    for f in &book.nodes[*n].below {
                        let which = match book.name(*f) {
                            "feFuncR" => 0,
                            "feFuncG" => 1,
                            "feFuncB" => 2,
                            "feFuncA" => 3,
                            _ => continue,
                        };
                        curves[which] = self.curve(*f);
                    }
                    Some(input(*n, "in", s.light).curved(&curves))
                }
                "feMorphology" => {
                    let (x, y) = pair(get("radius"), 0.0);
                    let film = input(*n, "in", s.light);
                    let thicker = get("operator") == Some("dilate");
                    Some(if x < 0.0 || y < 0.0 || (x == 0.0 && y == 0.0) {
                        film
                    } else {
                        film.grown(x * scale.0, y * scale.1, thicker)
                    })
                }
                "feTurbulence" => {
                    let rate = pair(get("baseFrequency"), 0.0);
                    let seed = numbers(get("seed").unwrap_or_default());
                    let layers = numbers(get("numOctaves").unwrap_or("1"));
                    let back = lead.inverse().unwrap_or(Matrix::ONE);
                    let grain = Grain {
                        rate: (rate.0.max(0.0), rate.1.max(0.0)),
                        // Finer ones are smaller than what can be shown.
                        layers: layers.first().map_or(1.0, |n| n.clamp(0.0, 12.0)) as u32,
                        fractal: get("type") == Some("fractalNoise"),
                        stitch: (get("stitchTiles") == Some("stitch")).then(|| {
                            let (x, y, wide, high) = sides;
                            let (p, q) = (back.apply(0.0, 0.0), back.apply(w as f64, h as f64));
                            let (x, y) = (x.unwrap_or(p.0), y.unwrap_or(p.1));
                            [
                                x,
                                y,
                                wide.unwrap_or((q.0 - x).abs()),
                                high.unwrap_or((q.1 - y).abs()),
                            ]
                        }),
                    };
                    let noise = Noise::new(seed.first().copied().unwrap_or(0.0));
                    let mut film = Film::new(w, h, s.light);
                    film.noise(&noise, grain, &back, &mut || self.late());
                    Some(film)
                }
                "feDisplacementMap" => {
                    let by = numbers(get("scale").unwrap_or_default());
                    let channel = |key| match get(key) {
                        Some("R") => 0,
                        Some("G") => 1,
                        Some("B") => 2,
                        _ => 3,
                    };
                    let map = input(*n, "in2", s.light);
                    let channels = (channel("xChannelSelector"), channel("yChannelSelector"));
                    let by = by.first().copied().unwrap_or(0.0);
                    Some(input(*n, "in", s.light).displaced(&map, &lead, by, channels))
                }
                "feTile" => {
                    let film = input(*n, "in", s.light);
                    let part = film.part.unwrap_or([0.0, 0.0, w as f64, h as f64]);
                    Some(film.tiled(part))
                }
                "feConvolveMatrix" => {
                    let film = input(*n, "in", s.light);
                    match kernel(&get) {
                        Some(k) if k.weights.len() <= MAX_WEIGHTS => {
                            Some(film.convolved(&k, scale, &mut || self.late()))
                        }
                        Some(_) => None,
                        // A step that is wrong lets nothing through.
                        None => Some(Film::new(w, h, s.light)),
                    }
                }
                "feDiffuseLighting" | "feSpecularLighting" => {
                    let one = |key, usual: f64| {
                        let n = numbers(get(key).unwrap_or_default());
                        n.first().copied().unwrap_or(usual)
                    };
                    let shines = book.name(*n) == "feSpecularLighting";
                    let from = book.nodes[*n].below.iter().find_map(|at| self.source(*at));
                    let c = Film::one(
                        [own.light.r, own.light.g, own.light.b].map(|v| f32::from(v) / 255.0),
                        s.light,
                    );
                    from.map(|from| {
                        let light = Light {
                            from,
                            height: one("surfaceScale", 1.0),
                            share: one(
                                if shines {
                                    "specularConstant"
                                } else {
                                    "diffuseConstant"
                                },
                                1.0,
                            )
                            .max(0.0),
                            gloss: shines.then(|| one("specularExponent", 1.0).clamp(1.0, 128.0)),
                            color: c,
                        };
                        let film = input(*n, "in", s.light);
                        let by = f64::midpoint(scale.0, scale.1);
                        film.lit(&light, &lead, by, &mut || self.late())
                    })
                }
                "feImage" => {
                    let back = lead.inverse().unwrap_or(Matrix::ONE);
                    let (p, q) = (back.apply(0.0, 0.0), back.apply(w as f64, h as f64));
                    let (x, y, wide, high) = sides;
                    let (x, y) = (x.unwrap_or(p.0.min(q.0)), y.unwrap_or(p.1.min(q.1)));
                    let frame = [
                        x,
                        y,
                        wide.unwrap_or(p.0.max(q.0) - x),
                        high.unwrap_or(p.1.max(q.1) - y),
                    ];
                    self.pixels(*n).map(|pixels| {
                        let mut sheet = self.room.sheet(w, h);
                        if frame[2] > 0.0 && frame[3] > 0.0 {
                            self.lay(*n, pixels, frame, &lead, &mut sheet);
                        }
                        Film::of(&sheet, 0, 0, w, h).with(s.light)
                    })
                }
                _ => None,
            };
            let mut out = out.unwrap_or_else(|| {
                self.note("a rarer step of a filter");
                input(*n, "in", s.light)
            });
            // A step may be about a part only.
            let (x, y, wide, high) = sides;
            out.part = None;
            if [x, y, wide, high].iter().any(Option::is_some)
                && let Some(back) = lead.inverse()
            {
                let (p, q) = (back.apply(0.0, 0.0), back.apply(w as f64, h as f64));
                let (x, y) = (x.unwrap_or(p.0.min(q.0)), y.unwrap_or(p.1.min(q.1)));
                let right = wide.map_or(p.0.max(q.0), |v| x + v);
                let low = high.map_or(p.1.max(q.1), |v| y + v);
                if let Some(b) = bounds(&around([x, y, right, low]).moved(&lead)) {
                    out.within(b);
                }
            }
            if let Some(name) = book.nodes[*n].el.attr("result").map(str::trim)
                && asked.get(name).is_some_and(|until| *until > i)
            {
                kept.insert(name, out.clone());
            }
            kept.retain(|name, _| asked.get(name).is_some_and(|until| *until > i));
            last = Some(out);
        }
        sheet.clear();
        if let Some(film) = last {
            film.onto(sheet, l, t);
        }
    }

    /// A source of light.
    fn source(&self, at: usize) -> Option<Source> {
        let one = |key: &str, usual: f64| {
            let n = numbers(self.book.get(at, key).unwrap_or_default());
            n.first().copied().unwrap_or(usual)
        };
        let place = || [one("x", 0.0), one("y", 0.0), one("z", 0.0)];
        Some(match self.book.name(at) {
            "feDistantLight" => {
                let (s, c) = one("azimuth", 0.0).to_radians().sin_cos();
                let (up, along) = one("elevation", 0.0).to_radians().sin_cos();
                Source::Far([c * along, s * along, up])
            }
            "fePointLight" => Source::Point(place()),
            "feSpotLight" => {
                let at = place();
                let to = [
                    one("pointsAtX", 0.0) - at[0],
                    one("pointsAtY", 0.0) - at[1],
                    one("pointsAtZ", 0.0) - at[2],
                ];
                let long = (to[0] * to[0] + to[1] * to[1] + to[2] * to[2]).sqrt();
                Source::Spot {
                    at,
                    to: to.map(|v| v / long.max(1.0e-12)),
                    focus: one("specularExponent", 1.0).clamp(0.0, 128.0),
                    cone: one("limitingConeAngle", 90.0)
                        .abs()
                        .min(90.0)
                        .to_radians()
                        .cos(),
                }
            }
            _ => return None,
        })
    }

    /// What one of the `feFunc` elements does.
    fn curve(&self, at: usize) -> Curve {
        let get = |key: &str| self.book.get(at, key);
        let one = |key: &str, usual: f32| {
            let v = get(key).and_then(|v| v.parse::<f32>().ok());
            v.filter(|v| v.is_finite()).unwrap_or(usual)
        };
        let table = || -> Vec<f32> {
            let n = numbers(get("tableValues").unwrap_or_default());
            n.into_iter().map(|v| v as f32).collect()
        };
        match get("type").unwrap_or("identity") {
            "table" => Curve::Table(table()),
            "discrete" => Curve::Steps(table()),
            "linear" => Curve::Line(one("slope", 1.0), one("intercept", 0.0)),
            "gamma" => Curve::Power(
                one("amplitude", 1.0),
                one("exponent", 1.0),
                one("offset", 0.0),
            ),
            _ => Curve::Same,
        }
    }
}

fn flood(w: usize, h: usize, own: &Own, linear: bool) -> Film {
    let c = own.flood;
    let mut film = Film::new(w, h, false);
    film.flood([c.r, c.g, c.b, c.a].map(|v| f32::from(v) / 255.0));
    film.with(linear)
}

/// The table of `feConvolveMatrix`, unless it is wrong.
fn kernel<'s>(get: &dyn Fn(&str) -> Option<&'s str>) -> Option<Kernel> {
    let order = pair(Some(get("order").unwrap_or("3")), 3.0);
    let whole = |v: f64| ((1.0..=1000.0).contains(&v) && v.fract() == 0.0).then_some(v as usize);
    let size = (whole(order.0)?, whole(order.1)?);
    let weights = numbers(get("kernelMatrix")?);
    if weights.len() != size.0 * size.1 {
        return None;
    }
    let one = |key: &str| numbers(get(key).unwrap_or_default()).first().copied();
    let sum: f64 = weights.iter().sum();
    let target = |key: &str, size: usize| match one(key) {
        Some(v) => (v >= 0.0 && v < size as f64).then_some(v as usize),
        None => Some(size / 2),
    };
    Some(Kernel {
        size,
        divisor: one("divisor")
            .filter(|d| *d != 0.0)
            .unwrap_or(if sum == 0.0 { 1.0 } else { sum }),
        bias: one("bias").unwrap_or(0.0) as f32,
        target: (target("targetX", size.0)?, target("targetY", size.1)?),
        edge: match get("edgeMode") {
            Some("wrap") => Edge::Wrap,
            Some("none") => Edge::None,
            _ => Edge::Same,
        },
        keep_alpha: get("preserveAlpha") == Some("true"),
        weights,
    })
}

/// One number for both directions, or one for each.
fn pair(text: Option<&str>, usual: f64) -> (f64, f64) {
    let n = numbers(text.unwrap_or_default());
    let x = n.first().copied().unwrap_or(usual);
    (x, n.get(1).copied().unwrap_or(x))
}
