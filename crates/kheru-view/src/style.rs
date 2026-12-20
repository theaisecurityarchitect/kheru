//! What the theme, the colour map and the style of a shape make of its
//! colours, fills and lines.

use std::borrow::Cow;
use std::collections::BTreeSet;

use kheru_ooxml::theme::Theme;
use kheru_ooxml::{Element, ns};
use zeno::{Cap, Join};

use crate::canvas::{Change, Pen, Rgba};
use crate::preset::Shade;

/// A fill with its colours worked out.
#[derive(Debug, Clone, PartialEq)]
pub enum Fill {
    None,
    Solid(Rgba),
    Linear {
        stops: Vec<(f64, Rgba)>,
        angle: f64,
        scaled: bool,
    },
    Path {
        stops: Vec<(f64, Rgba)>,
        /// The point it starts at, as shares of the shape.
        center: (f64, f64),
        square: bool,
    },
    Pattern {
        tile: [u8; 8],
        fore: Rgba,
        back: Rgba,
    },
    /// A picture: the relationship, what is cut off each side and what is
    /// left free, as shares, and how opaque it is.
    Picture {
        id: String,
        crop: [f64; 4],
        inset: [f64; 4],
        opacity: f64,
        tile: Option<Tile>,
        changes: Vec<Change>,
        /// Whether the relationship is one of the theme.
        themed: bool,
    },
    /// The fill of the group around.
    Group,
}

/// How a picture is laid side by side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tile {
    /// How far the first one is moved, in points.
    pub shift: (f64, f64),
    /// Its size, as shares of the size the picture has by itself.
    pub scale: (f64, f64),
    /// Whether every second one is mirrored, across and down.
    pub mirror: (bool, bool),
    /// Where the first one lies in the shape: 0 left or top, 1 right or
    /// bottom.
    pub at: (f64, f64),
}

impl Fill {
    /// The same fill, lighter or darker. Pictures stay as they are.
    pub fn shaded(&self, shade: Shade) -> Cow<'_, Self> {
        if shade == Shade::None {
            return Cow::Borrowed(self);
        }
        let mut out = self.clone();
        match &mut out {
            Self::Solid(c) => *c = shade.of(*c),
            Self::Linear { stops, .. } | Self::Path { stops, .. } => {
                for (_, c) in stops {
                    *c = shade.of(*c);
                }
            }
            Self::Pattern { fore, back, .. } => {
                (*fore, *back) = (shade.of(*fore), shade.of(*back));
            }
            Self::None | Self::Picture { .. } | Self::Group => {}
        }
        Cow::Owned(out)
    }
}

/// How an end of a line looks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct End {
    pub kind: EndKind,
    /// How wide and long it is, in widths of the line.
    pub width: f64,
    pub length: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndKind {
    Triangle,
    Stealth,
    Arrow,
    Oval,
    Diamond,
}

/// A line around or through a shape.
#[derive(Debug, Clone)]
pub struct Line {
    pub fill: Fill,
    pub pen: Pen,
    pub head: Option<End>,
    pub tail: Option<End>,
}

/// A shadow or glow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Soft {
    pub color: Rgba,
    pub blur: f64,
    pub dx: f64,
    pub dy: f64,
    /// How much it is larger than the shape on every side.
    pub grow: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Effects {
    pub soft: Vec<Soft>,
    /// Shadows that fall into the shape.
    pub inner: Vec<Soft>,
    pub edge: f64,
    pub mirror: Option<Mirror>,
}

/// A reflection, as a program draws it below a shape.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mirror {
    /// How strong it is at the shape and where it ends, from 0 to 1.
    pub strong: (f64, f64),
    /// Where between the bottom and the top of the shape the fading begins
    /// and ends.
    pub reach: (f64, f64),
    pub gap: f64,
    pub blur: f64,
}

/// The theme of a slide and how its names are mapped.
pub struct Look {
    pub theme: Theme,
    /// The whole theme part, for its styles.
    root: Element,
    /// Which slot "tx1", "bg1" and the others mean.
    map: Vec<(String, String)>,
    pub notes: std::cell::RefCell<BTreeSet<String>>,
}

pub fn number(el: &Element, name: &str) -> Option<f64> {
    el.attr(name)?
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

/// A percentage, in hundred-thousandths or written with a sign.
pub fn share(el: &Element, name: &str) -> Option<f64> {
    let v = el.attr(name)?.trim();
    let (v, by) = v.strip_suffix('%').map_or((v, 100_000.0), |v| (v, 100.0));
    v.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .map(|v| v / by)
}

/// A length in points.
pub fn length(el: &Element, name: &str) -> Option<f64> {
    number(el, name).map(|v| (v / 12_700.0).clamp(-1.0e6, 1.0e6))
}

pub fn yes(el: &Element, name: &str) -> Option<bool> {
    el.attr(name).map(|v| matches!(v, "1" | "true" | "on"))
}

const MAPPED: [&str; 12] = [
    "bg1", "tx1", "bg2", "tx2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    "hlink", "folHlink",
];

const FILLS: [&str; 6] = [
    "noFill",
    "solidFill",
    "gradFill",
    "pattFill",
    "blipFill",
    "grpFill",
];

/// The element that says how something is filled, if there is one.
pub fn fill_of(el: &Element) -> Option<&Element> {
    el.elements()
        .find(|e| &*e.ns == ns::A && FILLS.contains(&e.local()))
}

fn to_linear(v: f64) -> f64 {
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn from_linear(v: f64) -> f64 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

fn to_hsl([r, g, b]: [f64; 3]) -> [f64; 3] {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((max + min) / 2.0, max - min);
    if d <= 0.0 {
        return [0.0, 0.0, l];
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1.0e-9);
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h / 6.0, s, l]
}

fn from_hsl([h, s, l]: [f64; 3]) -> [f64; 3] {
    let (s, l) = (s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let h = h.rem_euclid(1.0) * 6.0;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    [r + m, g + m, b + m]
}

fn preset_color(name: &str) -> Option<[u8; 3]> {
    Some(match name {
        "black" => [0, 0, 0],
        "white" => [255, 255, 255],
        "red" => [255, 0, 0],
        "green" => [0, 128, 0],
        "lime" => [0, 255, 0],
        "blue" => [0, 0, 255],
        "yellow" => [255, 255, 0],
        "cyan" | "aqua" => [0, 255, 255],
        "magenta" | "fuchsia" => [255, 0, 255],
        "gray" | "grey" => [128, 128, 128],
        "dkGray" | "darkGray" | "dkGrey" | "darkGrey" => [169, 169, 169],
        "ltGray" | "lightGray" | "ltGrey" | "lightGrey" => [211, 211, 211],
        "silver" => [192, 192, 192],
        "maroon" => [128, 0, 0],
        "navy" => [0, 0, 128],
        "dkBlue" | "darkBlue" => [0, 0, 139],
        "olive" => [128, 128, 0],
        "purple" => [128, 0, 128],
        "teal" => [0, 128, 128],
        "orange" => [255, 165, 0],
        "gold" => [255, 215, 0],
        "pink" => [255, 192, 203],
        "brown" => [165, 42, 42],
        "darkRed" | "dkRed" => [139, 0, 0],
        "darkGreen" | "dkGreen" => [0, 100, 0],
        "lightBlue" | "ltBlue" => [173, 216, 230],
        "lightGreen" | "ltGreen" => [144, 238, 144],
        _ => return None,
    })
}

impl Look {
    pub fn new(theme: Theme, root: Element, maps: &[Option<&Element>]) -> Self {
        // The map of the slide goes before that of the layout and the master.
        let found = maps.iter().flatten().next();
        let map = MAPPED
            .iter()
            .map(|name| {
                let usual = match *name {
                    "bg1" => "lt1",
                    "tx1" => "dk1",
                    "bg2" => "lt2",
                    "tx2" => "dk2",
                    n => n,
                };
                let to = found.and_then(|m| m.attr(name)).unwrap_or(usual);
                ((*name).to_owned(), to.to_owned())
            })
            .collect();
        Self {
            theme,
            root,
            map,
            notes: Default::default(),
        }
    }

    /// Remembers something that is not drawn as it should be.
    pub fn note(&self, text: impl Into<String>) {
        let mut notes = self.notes.borrow_mut();
        if notes.len() < 50 {
            notes.insert(text.into());
        }
    }

    /// The colour of a slot of the theme.
    pub fn slot(&self, name: &str) -> Option<[u8; 3]> {
        let to = self
            .map
            .iter()
            .find(|(n, _)| n == name)
            .map_or(name, |(_, to)| to.as_str());
        let c = &self.theme.colors;
        Some(match to {
            "dk1" => c.dk1,
            "lt1" => c.lt1,
            "dk2" => c.dk2,
            "lt2" => c.lt2,
            "hlink" => c.hlink,
            "folHlink" => c.fol_hlink,
            _ => {
                let n: usize = to.strip_prefix("accent")?.parse().ok()?;
                *c.accents.get(n.checked_sub(1)?)?
            }
        })
    }

    /// Reads a colour element. `ph` is the colour a style is used with.
    pub fn color(&self, el: &Element, ph: Option<Rgba>) -> Option<Rgba> {
        if &*el.ns != ns::A {
            return None;
        }
        let mut alpha = 1.0;
        let hex = |v: &str| kheru_ooxml::color::parse_hex(v);
        let base = match el.local() {
            "srgbClr" => hex(el.attr("val")?)?,
            "schemeClr" => match el.attr("val")? {
                "phClr" => {
                    let c = ph?;
                    alpha = f64::from(c[3]) / 255.0;
                    [c[0], c[1], c[2]]
                }
                name => self.slot(name)?,
            },
            "sysClr" => match el.attr("lastClr").and_then(hex) {
                Some(c) => c,
                None if el.attr("val") == Some("window") => [255; 3],
                None => [0; 3],
            },
            "prstClr" => {
                let name = el.attr("val")?;
                preset_color(name).unwrap_or_else(|| {
                    self.note(format!("the colour \"{name}\" is shown as grey"));
                    [128; 3]
                })
            }
            "scrgbClr" => ["r", "g", "b"]
                .map(|n| (from_linear(share(el, n).unwrap_or(0.0)) * 255.0).round() as u8),
            "hslClr" => from_hsl([
                number(el, "hue").unwrap_or(0.0) / 21_600_000.0,
                share(el, "sat").unwrap_or(0.0),
                share(el, "lum").unwrap_or(0.0),
            ])
            .map(|v| (v * 255.0).round() as u8),
            _ => return None,
        };
        let mut rgb = base.map(|v| f64::from(v) / 255.0);
        for m in el.elements().take(32) {
            let v = share(m, "val").unwrap_or(1.0).clamp(-100.0, 100.0);
            let mut hsl = |f: &dyn Fn(&mut [f64; 3])| {
                let mut c = to_hsl(rgb);
                f(&mut c);
                c[1] = c[1].clamp(0.0, 1.0);
                c[2] = c[2].clamp(0.0, 1.0);
                rgb = from_hsl(c);
            };
            match m.local() {
                "alpha" => alpha = v,
                "alphaMod" => alpha *= v,
                "alphaOff" => alpha += v,
                "lumMod" => hsl(&|c| c[2] *= v),
                "lumOff" => hsl(&|c| c[2] += v),
                "lum" => hsl(&|c| c[2] = v),
                "satMod" => hsl(&|c| c[1] *= v),
                "satOff" => hsl(&|c| c[1] += v),
                "sat" => hsl(&|c| c[1] = v),
                "hueMod" => hsl(&|c| c[0] *= v),
                "hueOff" => {
                    let turn = number(m, "val").unwrap_or(0.0) / 21_600_000.0;
                    hsl(&|c| c[0] += turn);
                }
                "shade" => rgb = rgb.map(|c| from_linear(to_linear(c) * v)),
                "tint" => rgb = rgb.map(|c| from_linear(to_linear(c) * v + 1.0 - v)),
                "inv" => rgb = rgb.map(|c| from_linear(1.0 - to_linear(c))),
                "comp" => hsl(&|c| c[0] += 0.5),
                "gray" => {
                    let y = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
                    rgb = [y; 3];
                }
                _ => {}
            }
        }
        let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        Some([byte(rgb[0]), byte(rgb[1]), byte(rgb[2]), byte(alpha)])
    }

    /// The colour among the children of an element.
    pub fn color_in(&self, el: &Element, ph: Option<Rgba>) -> Option<Rgba> {
        el.elements().find_map(|e| self.color(e, ph))
    }

    /// Works out a fill element.
    pub fn fill(&self, el: &Element, ph: Option<Rgba>) -> Fill {
        match el.local() {
            "solidFill" => self.color_in(el, ph).map_or(Fill::None, Fill::Solid),
            "gradFill" => {
                let mut stops: Vec<(f64, Rgba)> = el
                    .child(ns::A, "gsLst")
                    .into_iter()
                    .flat_map(Element::elements)
                    .take(100)
                    .filter_map(|g| {
                        let at = share(g, "pos")?.clamp(0.0, 1.0);
                        Some((at, self.color_in(g, ph)?))
                    })
                    .collect();
                stops.sort_by(|a, b| a.0.total_cmp(&b.0));
                if stops.is_empty() {
                    return Fill::None;
                }
                if let Some(path) = el.child(ns::A, "path") {
                    let to = path.child(ns::A, "fillToRect");
                    let side = |n: &str| to.and_then(|t| share(t, n)).unwrap_or(0.0);
                    let (l, t, r, b) = (side("l"), side("t"), side("r"), side("b"));
                    return Fill::Path {
                        stops,
                        center: ((l + 1.0 - r) / 2.0, (t + 1.0 - b) / 2.0),
                        square: path.attr("path") != Some("circle"),
                    };
                }
                let lin = el.child(ns::A, "lin");
                Fill::Linear {
                    stops,
                    angle: lin.and_then(|l| number(l, "ang")).unwrap_or(0.0) / 60_000.0,
                    scaled: lin.and_then(|l| yes(l, "scaled")).unwrap_or(false),
                }
            }
            "pattFill" => {
                let side = |n: &str, usual: Rgba| {
                    el.child(ns::A, n)
                        .and_then(|c| self.color_in(c, ph))
                        .unwrap_or(usual)
                };
                Fill::Pattern {
                    tile: self.tile(el.attr("prst").unwrap_or("pct50")),
                    fore: side("fgClr", [0, 0, 0, 255]),
                    back: side("bgClr", [255; 4]),
                }
            }
            "blipFill" => self.picture_fill(el, ph).unwrap_or(Fill::None),
            "grpFill" => Fill::Group,
            _ => Fill::None,
        }
    }

    /// A picture as a fill, from `a:blipFill` or `p:blipFill`.
    pub fn picture_fill(&self, el: &Element, ph: Option<Rgba>) -> Option<Fill> {
        let blip = el.child(ns::A, "blip")?;
        // A drawing may have no bitmap beside it.
        let embed = |e: &Element| {
            let id = e.attr_ns(ns::R, "embed").filter(|id| !id.is_empty())?;
            Some(id.to_owned())
        };
        let id = embed(blip).or_else(|| {
            let more = blip.child(ns::A, "extLst")?;
            let all = more.elements().flat_map(Element::elements);
            all.filter(|e| e.local() == "svgBlip").find_map(embed)
        })?;
        let sides = |e: Option<&Element>| {
            ["l", "t", "r", "b"].map(|n| {
                e.and_then(|e| share(e, n))
                    .unwrap_or(0.0)
                    .clamp(-100.0, 0.999)
            })
        };
        let stretch = el.child(ns::A, "stretch");
        let mut changes = Vec::new();
        for e in blip.elements().take(20) {
            match e.local() {
                "duotone" => {
                    let mut two = e.elements().take(2).map(|c| self.color(c, ph));
                    if let (Some(Some(a)), Some(Some(b))) = (two.next(), two.next()) {
                        changes.push(Change::Two(a, b));
                    }
                }
                "lum" => changes.push(Change::Light {
                    bright: share(e, "bright").unwrap_or(0.0).clamp(-1.0, 1.0),
                    contrast: share(e, "contrast").unwrap_or(0.0).clamp(-1.0, 1.0),
                }),
                "grayscl" => changes.push(Change::Grey),
                "biLevel" => changes.push(Change::BlackWhite(share(e, "thresh").unwrap_or(0.5))),
                "clrChange" | "clrRepl" | "hsl" | "tint" => {
                    self.note("a picture is drawn in its own colours, not in changed ones");
                }
                _ => {}
            }
        }
        let tile = el.child(ns::A, "tile").map(|t| {
            let side = |n: &str| share(t, n).unwrap_or(1.0).abs().clamp(0.01, 100.0);
            let flip = t.attr("flip").unwrap_or("none");
            let at = t.attr("algn").unwrap_or("tl");
            let along = |first: char, last: char| {
                if at.contains(first) {
                    0.0
                } else if at.contains(last) {
                    1.0
                } else {
                    0.5
                }
            };
            Tile {
                shift: (
                    length(t, "tx").unwrap_or(0.0),
                    length(t, "ty").unwrap_or(0.0),
                ),
                scale: (side("sx"), side("sy")),
                mirror: (flip.contains('x'), flip.contains('y')),
                // "ctr" holds a t and an r, but means the middle.
                at: if at == "ctr" {
                    (0.5, 0.5)
                } else {
                    (along('l', 'r'), along('t', 'b'))
                },
            }
        });
        Some(Fill::Picture {
            id,
            crop: sides(el.child(ns::A, "srcRect")),
            inset: sides(stretch.and_then(|s| s.child(ns::A, "fillRect"))),
            opacity: blip
                .child(ns::A, "alphaModFix")
                .and_then(|a| share(a, "amt"))
                .unwrap_or(1.0)
                .clamp(0.0, 1.0),
            tile,
            changes,
            themed: false,
        })
    }

    /// The tile of a pattern.
    fn tile(&self, name: &str) -> [u8; 8] {
        match name {
            "horz" | "narHorz" => [255, 0, 255, 0, 255, 0, 255, 0],
            "ltHorz" | "dashHorz" => [255, 0, 0, 0, 255, 0, 0, 0],
            "dkHorz" => [255, 255, 0, 0, 255, 255, 0, 0],
            "vert" | "narVert" => [0xAA; 8],
            "ltVert" | "dashVert" => [0x88; 8],
            "dkVert" => [0xCC; 8],
            "ltDnDiag" | "dnDiag" | "dashDnDiag" => {
                [0x88, 0x44, 0x22, 0x11, 0x88, 0x44, 0x22, 0x11]
            }
            "ltUpDiag" | "upDiag" | "dashUpDiag" => {
                [0x11, 0x22, 0x44, 0x88, 0x11, 0x22, 0x44, 0x88]
            }
            "dkDnDiag" => [0xCC, 0x66, 0x33, 0x99, 0xCC, 0x66, 0x33, 0x99],
            "dkUpDiag" => [0x33, 0x66, 0xCC, 0x99, 0x33, 0x66, 0xCC, 0x99],
            "wdDnDiag" => [0xC1, 0xE0, 0x70, 0x38, 0x1C, 0x0E, 0x07, 0x83],
            "wdUpDiag" => [0x83, 0x07, 0x0E, 0x1C, 0x38, 0x70, 0xE0, 0xC1],
            "smGrid" | "cross" => [255, 0x88, 0x88, 0x88, 255, 0x88, 0x88, 0x88],
            "lgGrid" | "dotGrid" => [255, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80],
            "diagCross" | "openDmnd" | "dotDmnd" => {
                [0x81, 0x42, 0x24, 0x18, 0x18, 0x24, 0x42, 0x81]
            }
            "smCheck" => [0x99, 0x66, 0x66, 0x99, 0x99, 0x66, 0x66, 0x99],
            "lgCheck" => [0xF0, 0xF0, 0xF0, 0xF0, 0x0F, 0x0F, 0x0F, 0x0F],
            _ => {
                let Some(percent) = name.strip_prefix("pct").and_then(|n| n.parse::<u32>().ok())
                else {
                    self.note(format!("the pattern \"{name}\" is shown as dots"));
                    return [0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55];
                };
                // An ordered raster: as many of the 64 places as it takes.
                let count = (percent.min(100) * 64).div_ceil(100);
                std::array::from_fn(|y| {
                    (0..8u32).fold(0u8, |row, x| {
                        let y = y as u32;
                        let mut rank = 0;
                        for bit in 0..3 {
                            let (a, b) = (x >> bit & 1, y >> bit & 1);
                            rank = rank << 2 | ((a ^ b) << 1 | b);
                        }
                        row << 1 | u8::from(rank < count)
                    })
                })
            }
        }
    }

    /// The fill a style of the theme stands for.
    pub fn style_fill(&self, index: u32, ph: Option<Rgba>) -> Fill {
        let (list, at) = match index {
            0 | 1000 => return Fill::None,
            1..=999 => ("fillStyleLst", index - 1),
            _ => ("bgFillStyleLst", index - 1001),
        };
        let mut fill = self
            .style(list, at)
            .map_or(Fill::None, |el| self.fill(el, ph));
        if let Fill::Picture { themed, .. } = &mut fill {
            *themed = true;
        }
        fill
    }

    fn style(&self, list: &str, at: u32) -> Option<&Element> {
        self.root
            .path(ns::A, &["themeElements", "fmtScheme", list])?
            .elements()
            .nth(at as usize)
    }

    /// The style of the theme for the effects of a shape.
    pub fn effect_style(&self, at: u32) -> Option<&Element> {
        self.style("effectStyleLst", at.checked_sub(1)?)
    }

    /// The line of a shape: what its elements say, the first before the
    /// others, then the style of the theme.
    pub fn line(&self, own: &[&Element], style: Option<(u32, Option<Rgba>)>) -> Option<Line> {
        let themed = style.and_then(|(i, _)| self.style("lnStyleLst", i.checked_sub(1)?));
        let ph = style.and_then(|(_, c)| c);
        let all: Vec<&Element> = own.iter().copied().chain(themed).collect();
        let fill = all.iter().find_map(|l| fill_of(l))?;
        let fill = self.fill(fill, ph);
        if fill == Fill::None {
            return None;
        }
        let width = all.iter().find_map(|l| length(l, "w")).unwrap_or(0.75);
        let cap = match all.iter().find_map(|l| l.attr("cap")) {
            Some("rnd") => Cap::Round,
            Some("sq") => Cap::Square,
            _ => Cap::Butt,
        };
        let join = all
            .iter()
            .flat_map(|l| l.elements())
            .find_map(|e| match e.local() {
                "round" => Some(Join::Round),
                "bevel" => Some(Join::Bevel),
                "miter" => Some(Join::Miter),
                _ => None,
            })
            .unwrap_or(Join::Round);
        let dash = all.iter().flat_map(|l| l.elements()).find_map(|e| {
            let of = |v: &[f64]| Some(v.iter().map(|n| n * width.max(0.5)).collect());
            match e.local() {
                "prstDash" => match e.attr("val")? {
                    "dot" => of(&[1.0, 3.0]),
                    "sysDot" => of(&[1.0, 1.0]),
                    "dash" => of(&[4.0, 3.0]),
                    "sysDash" => of(&[3.0, 1.0]),
                    "lgDash" => of(&[8.0, 3.0]),
                    "dashDot" => of(&[4.0, 3.0, 1.0, 3.0]),
                    "sysDashDot" => of(&[3.0, 1.0, 1.0, 1.0]),
                    "lgDashDot" => of(&[8.0, 3.0, 1.0, 3.0]),
                    "lgDashDotDot" => of(&[8.0, 3.0, 1.0, 3.0, 1.0, 3.0]),
                    "sysDashDotDot" => of(&[3.0, 1.0, 1.0, 1.0, 1.0, 1.0]),
                    _ => of(&[]),
                },
                "custDash" => {
                    let list: Vec<f64> = e
                        .elements()
                        .take(20)
                        .flat_map(|d| ["d", "sp"].map(|n| share(d, n).unwrap_or(1.0).max(0.0)))
                        .collect();
                    of(&list)
                }
                _ => None,
            }
        });
        // Round and square ends reach over the dashes; PowerPoint draws the
        // dashes shorter by that.
        let mut dash: Vec<f64> = dash.unwrap_or_default();
        if !matches!(cap, Cap::Butt) {
            for (i, d) in dash.iter_mut().enumerate() {
                *d = if i % 2 == 0 {
                    (*d - width).max(0.01 * width)
                } else {
                    *d + width
                };
            }
        }
        if all
            .iter()
            .find_map(|l| l.attr("cmpd"))
            .is_some_and(|c| c != "sng")
        {
            self.note("double lines are drawn as one");
        }
        let end = |name: &str| -> Option<End> {
            let e = all.iter().find_map(|l| l.child(ns::A, name))?;
            let kind = match e.attr("type")? {
                "triangle" => EndKind::Triangle,
                "stealth" => EndKind::Stealth,
                "arrow" => EndKind::Arrow,
                "oval" => EndKind::Oval,
                "diamond" => EndKind::Diamond,
                _ => return None,
            };
            let size = |n: &str| match e.attr(n) {
                Some("sm") => 2.0,
                Some("lg") => 5.0,
                _ => 3.0,
            };
            Some(End {
                kind,
                width: size("w"),
                length: size("len"),
            })
        };
        Some(Line {
            fill,
            pen: Pen {
                width,
                dash,
                cap,
                join,
                miter: all
                    .iter()
                    .find_map(|l| number(l.child(ns::A, "miter")?, "lim"))
                    .map_or(8.0, |v| (v / 100_000.0).clamp(1.0, 1000.0)),
                ..Pen::default()
            },
            head: end("headEnd"),
            tail: end("tailEnd"),
        })
    }

    /// The effects of a shape.
    pub fn effects(&self, own: Option<&Element>, style: Option<(u32, Option<Rgba>)>) -> Effects {
        let mut out = Effects::default();
        let ph = style.and_then(|(_, c)| c);
        let themed = || {
            let (i, _) = style?;
            self.style("effectStyleLst", i.checked_sub(1)?)?
                .child(ns::A, "effectLst")
        };
        let Some(list) = own.or_else(themed) else {
            return out;
        };
        // Each kind stands there once.
        let mut seen = BTreeSet::new();
        for e in list.elements().take(20).filter(|e| seen.insert(e.local())) {
            match e.local() {
                "outerShdw" | "innerShdw" => {
                    let dist = length(e, "dist").unwrap_or(0.0);
                    let dir = number(e, "dir").unwrap_or(0.0) / 60_000.0;
                    let (s, c) = dir.to_radians().sin_cos();
                    let list = if e.local() == "innerShdw" {
                        &mut out.inner
                    } else {
                        &mut out.soft
                    };
                    list.push(Soft {
                        color: self.color_in(e, ph).unwrap_or([0, 0, 0, 100]),
                        blur: length(e, "blurRad").unwrap_or(0.0),
                        dx: dist * c,
                        dy: dist * s,
                        grow: 0.0,
                    });
                }
                "glow" => {
                    let r = length(e, "rad").unwrap_or(0.0);
                    out.soft.push(Soft {
                        color: self.color_in(e, ph).unwrap_or([0, 0, 0, 0]),
                        blur: r * 0.7,
                        dx: 0.0,
                        dy: 0.0,
                        grow: r * 0.4,
                    });
                }
                "softEdge" => out.edge = length(e, "rad").unwrap_or(0.0),
                // Others are turned or leaning, which is rare.
                "reflection" => {
                    let of = |n: &str, usual: f64| {
                        number(e, n)
                            .map_or(usual, |v| v / 100_000.0)
                            .clamp(0.0, 1.0)
                    };
                    if number(e, "sy").is_some_and(|v| v < 0.0) {
                        out.mirror = Some(Mirror {
                            strong: (of("stA", 1.0), of("endA", 0.0)),
                            reach: (of("stPos", 0.0), of("endPos", 1.0)),
                            gap: length(e, "dist").unwrap_or(0.0),
                            blur: length(e, "blurRad").unwrap_or(0.0),
                        });
                    } else {
                        self.note("a reflection that is no mirror image is not drawn");
                    }
                }
                "prstShdw" => self.note("a shadow of an old kind is not drawn"),
                _ => {}
            }
        }
        out
    }

    /// The name of the typeface behind a reference such as `+mn-lt`.
    pub fn typeface<'a>(&'a self, name: &'a str) -> &'a str {
        let fonts = &self.theme.fonts;
        match name {
            "+mj-lt" => &fonts.major.latin,
            "+mn-lt" => &fonts.minor.latin,
            "+mj-ea" => &fonts.major.east_asian,
            "+mn-ea" => &fonts.minor.east_asian,
            "+mj-cs" => &fonts.major.complex,
            "+mn-cs" => &fonts.minor.complex,
            n => n,
        }
    }

    /// The typeface a theme names for a script, such as `Arab`.
    pub fn script_face(&self, major: bool, script: &str) -> Option<&str> {
        let set = if major { "majorFont" } else { "minorFont" };
        self.root
            .child(ns::A, "themeElements")?
            .child(ns::A, "fontScheme")?
            .child(ns::A, set)?
            .elements()
            .find(|e| e.local() == "font" && e.attr("script") == Some(script))?
            .attr("typeface")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look() -> Look {
        let xml = include_bytes!("../tests/theme.xml");
        let limits = kheru_ooxml::Limits::default();
        let root = kheru_ooxml::xml::parse(xml, &limits).unwrap();
        Look::new(Theme::from_element(&root).unwrap(), root, &[])
    }

    fn el(xml: &str) -> Element {
        let xml = format!(r#"<a:x xmlns:a="{}">{xml}</a:x>"#, ns::A);
        kheru_ooxml::xml::parse(xml.as_bytes(), &Default::default()).unwrap()
    }

    #[test]
    fn colours_are_changed_step_by_step() {
        let l = look();
        let of = |xml: &str| l.color_in(&el(xml), Some([10, 20, 30, 255])).unwrap();
        assert_eq!(of(r#"<a:srgbClr val="336699"/>"#), [0x33, 0x66, 0x99, 255]);
        assert_eq!(
            of(
                r#"<a:srgbClr val="FF0000"><a:lumMod val="50000"/><a:alpha val="50000"/></a:srgbClr>"#
            ),
            [128, 0, 0, 128]
        );
        assert_eq!(of(r#"<a:schemeClr val="phClr"/>"#), [10, 20, 30, 255]);
        assert_eq!(
            of(r#"<a:srgbClr val="000000"><a:tint val="0"/></a:srgbClr>"#)[0],
            255
        );
        assert!(
            l.color_in(&el(r#"<a:schemeClr val="odd"/>"#), None)
                .is_none()
        );
    }

    #[test]
    fn hsl_goes_both_ways() {
        for c in [
            [0.2, 0.5, 0.9],
            [1.0, 0.0, 0.0],
            [0.3, 0.3, 0.3],
            [0.9, 0.8, 0.1],
        ] {
            let back = from_hsl(to_hsl(c));
            assert!(
                c.iter().zip(back).all(|(a, b)| (a - b).abs() < 1.0e-9),
                "{c:?}"
            );
        }
    }
}
