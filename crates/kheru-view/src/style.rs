//! What the theme, the colour map and the style of a shape make of its
//! colours, fills and lines.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::rc::Rc;

use kheru_ooxml::theme::Theme;
use kheru_ooxml::{Element, ns};
use zeno::{Cap, Join};

use crate::canvas::{Alpha, Change, Pen, Rgba};
use crate::preset::Shade;
use crate::slide::Net;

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
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub fill: Fill,
    pub pen: Pen,
    pub head: Option<End>,
    pub tail: Option<End>,
}

/// How a shadow or a mirror image is pressed and leans, from a point that
/// stays where it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lean {
    pub scale: (f64, f64),
    /// How far it goes across for each step down, and down for each across.
    pub skew: (f64, f64),
    /// The point that stays, as shares of the box around the shape.
    pub at: (f64, f64),
    /// Whether all of it turns with the shape.
    pub turns: bool,
}

impl Lean {
    const NONE: Self = Self {
        scale: (1.0, 1.0),
        skew: (0.0, 0.0),
        at: (0.5, 1.0),
        turns: false,
    };

    pub fn read(e: &Element) -> Self {
        let size = |n: &str| share(e, n).unwrap_or(1.0).clamp(-100.0, 100.0);
        let skew = |n: &str| {
            let a = number(e, n).unwrap_or(0.0) / 60_000.0;
            a.clamp(-89.0, 89.0).to_radians().tan()
        };
        let side = e.attr("algn").unwrap_or("b");
        let of = |low: char, high: char| match side {
            "ctr" => 0.5,
            s if s.contains(low) => 0.0,
            s if s.contains(high) => 1.0,
            _ => 0.5,
        };
        Self {
            scale: (size("sx"), size("sy")),
            skew: (skew("kx"), skew("ky")),
            at: (of('l', 'r'), of('t', 'b')),
            turns: yes(e, "rotWithShape").unwrap_or(true),
        }
    }

    /// Whether the shape is only moved.
    pub fn is_plain(&self) -> bool {
        self.scale == (1.0, 1.0) && self.skew == (0.0, 0.0)
    }
}

/// A shadow or glow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Soft {
    pub lean: Lean,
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
    /// How far all of it is blurred.
    pub blur: f64,
    /// A colour that is laid over all of it.
    pub over: Option<(Rgba, Blend)>,
    /// Effects that work on each other, instead of all the others.
    pub net: Option<Rc<Net>>,
}

/// How a colour meets the one below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blend {
    Over,
    /// Darker where it is dark, lighter where it is light. Files call it
    /// "over".
    Overlay,
    Multiply,
    Screen,
    Darken,
    Lighten,
}

impl Blend {
    /// The one an effect names.
    pub fn of(e: &Element) -> Self {
        match e.attr("blend") {
            Some("mult") => Self::Multiply,
            Some("screen") => Self::Screen,
            Some("darken") => Self::Darken,
            Some("lighten") => Self::Lighten,
            _ => Self::Overlay,
        }
    }

    /// A colour with another one over it that covers so much. The ways are
    /// those of PowerPoint, also that a pale colour is a dark one when it is
    /// laid over.
    pub fn tint(self, below: u8, above: u8, on: u8) -> u8 {
        let times = |a: u8, b: u32| (u32::from(a) * b + 127) / 255;
        let on = u32::from(on);
        if self == Self::Overlay {
            return self.mix(below, times(above, on) as u8);
        }
        let v = u32::from(self.mix(below, above)) * on + u32::from(below) * (255 - on);
        ((v + 127) / 255) as u8
    }

    pub fn mix(self, below: u8, above: u8) -> u8 {
        let (b, a) = (u32::from(below), u32::from(above));
        let v = match self {
            Self::Over => a,
            Self::Overlay if b < 128 => 2 * a * b / 255,
            Self::Overlay => 255 - 2 * (255 - a) * (255 - b) / 255,
            Self::Multiply => a * b / 255,
            Self::Screen => 255 - (255 - a) * (255 - b) / 255,
            Self::Darken => a.min(b),
            Self::Lighten => a.max(b),
        };
        v as u8
    }
}

impl Effects {
    /// The same as PowerPoint draws them on letters of a size: what goes
    /// inwards is weaker on small ones, and mirror images of large ones are
    /// further away.
    pub fn on_letters(&self, size: f64) -> Self {
        let mut out = self.clone();
        if out.net.take().is_some_and(|n| !n.starts_with_shadow()) {
            // Measured with letters of 18, 36 and 54 points.
            let by = 0.5 + size / 50.0;
            out.soft.push(Soft {
                lean: Lean::NONE,
                color: [0, 0, 0, 82],
                blur: 0.0,
                dx: by,
                dy: by,
                grow: 0.0,
            });
        }
        let by = (size / 64.0).min(1.0);
        out.edge *= by;
        for s in &mut out.inner {
            (s.blur, s.dx, s.dy) = (s.blur * by, s.dx * by, s.dy * by);
        }
        for s in out.soft.iter_mut().filter(|s| s.grow > 0.0) {
            let by = (0.25 + size / 64.0).min(1.0);
            (s.blur, s.grow) = (s.blur * by, s.grow * by);
        }
        if let Some(m) = &mut out.mirror {
            let by = size / 18.0;
            m.gap = (m.gap.0 * by, m.gap.1 * by);
        }
        out
    }
}

/// A reflection, as a program draws it below a shape.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mirror {
    pub lean: Lean,
    /// The direction in which it fades, in degrees.
    pub fades: f64,
    /// How strong it is at the shape and where it ends, from 0 to 1.
    pub strong: (f64, f64),
    /// Where between the bottom and the top of the shape the fading begins
    /// and ends.
    pub reach: (f64, f64),
    pub gap: (f64, f64),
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

pub fn to_linear(v: f64) -> f64 {
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

pub fn from_linear(v: f64) -> f64 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

pub fn to_hsl([r, g, b]: [f64; 3]) -> [f64; 3] {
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

pub fn from_hsl([h, s, l]: [f64; 3]) -> [f64; 3] {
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

/// The colours with names of their own, in the order of the alphabet. The
/// same names stand in web pages.
#[rustfmt::skip]
const NAMED: [(&str, u32); 140] = [
    ("aliceblue", 0xF0F8FF), ("antiquewhite", 0xFAEBD7), ("aqua", 0x00FFFF),
    ("aquamarine", 0x7FFFD4), ("azure", 0xF0FFFF), ("beige", 0xF5F5DC),
    ("bisque", 0xFFE4C4), ("black", 0x000000), ("blanchedalmond", 0xFFEBCD),
    ("blue", 0x0000FF), ("blueviolet", 0x8A2BE2), ("brown", 0xA52A2A),
    ("burlywood", 0xDEB887), ("cadetblue", 0x5F9EA0), ("chartreuse", 0x7FFF00),
    ("chocolate", 0xD2691E), ("coral", 0xFF7F50), ("cornflowerblue", 0x6495ED),
    ("cornsilk", 0xFFF8DC), ("crimson", 0xDC143C), ("cyan", 0x00FFFF),
    ("darkblue", 0x00008B), ("darkcyan", 0x008B8B), ("darkgoldenrod", 0xB8860B),
    ("darkgray", 0xA9A9A9), ("darkgreen", 0x006400), ("darkkhaki", 0xBDB76B),
    ("darkmagenta", 0x8B008B), ("darkolivegreen", 0x556B2F), ("darkorange", 0xFF8C00),
    ("darkorchid", 0x9932CC), ("darkred", 0x8B0000), ("darksalmon", 0xE9967A),
    ("darkseagreen", 0x8FBC8F), ("darkslateblue", 0x483D8B), ("darkslategray", 0x2F4F4F),
    ("darkturquoise", 0x00CED1), ("darkviolet", 0x9400D3), ("deeppink", 0xFF1493),
    ("deepskyblue", 0x00BFFF), ("dimgray", 0x696969), ("dodgerblue", 0x1E90FF),
    ("firebrick", 0xB22222), ("floralwhite", 0xFFFAF0), ("forestgreen", 0x228B22),
    ("fuchsia", 0xFF00FF), ("gainsboro", 0xDCDCDC), ("ghostwhite", 0xF8F8FF),
    ("gold", 0xFFD700), ("goldenrod", 0xDAA520), ("gray", 0x808080),
    ("green", 0x008000), ("greenyellow", 0xADFF2F), ("honeydew", 0xF0FFF0),
    ("hotpink", 0xFF69B4), ("indianred", 0xCD5C5C), ("indigo", 0x4B0082),
    ("ivory", 0xFFFFF0), ("khaki", 0xF0E68C), ("lavender", 0xE6E6FA),
    ("lavenderblush", 0xFFF0F5), ("lawngreen", 0x7CFC00), ("lemonchiffon", 0xFFFACD),
    ("lightblue", 0xADD8E6), ("lightcoral", 0xF08080), ("lightcyan", 0xE0FFFF),
    ("lightgoldenrodyellow", 0xFAFAD2), ("lightgray", 0xD3D3D3), ("lightgreen", 0x90EE90),
    ("lightpink", 0xFFB6C1), ("lightsalmon", 0xFFA07A), ("lightseagreen", 0x20B2AA),
    ("lightskyblue", 0x87CEFA), ("lightslategray", 0x778899), ("lightsteelblue", 0xB0C4DE),
    ("lightyellow", 0xFFFFE0), ("lime", 0x00FF00), ("limegreen", 0x32CD32),
    ("linen", 0xFAF0E6), ("magenta", 0xFF00FF), ("maroon", 0x800000),
    ("mediumaquamarine", 0x66CDAA), ("mediumblue", 0x0000CD), ("mediumorchid", 0xBA55D3),
    ("mediumpurple", 0x9370DB), ("mediumseagreen", 0x3CB371), ("mediumslateblue", 0x7B68EE),
    ("mediumspringgreen", 0x00FA9A), ("mediumturquoise", 0x48D1CC), ("mediumvioletred", 0xC71585),
    ("midnightblue", 0x191970), ("mintcream", 0xF5FFFA), ("mistyrose", 0xFFE4E1),
    ("moccasin", 0xFFE4B5), ("navajowhite", 0xFFDEAD), ("navy", 0x000080),
    ("oldlace", 0xFDF5E6), ("olive", 0x808000), ("olivedrab", 0x6B8E23),
    ("orange", 0xFFA500), ("orangered", 0xFF4500), ("orchid", 0xDA70D6),
    ("palegoldenrod", 0xEEE8AA), ("palegreen", 0x98FB98), ("paleturquoise", 0xAFEEEE),
    ("palevioletred", 0xDB7093), ("papayawhip", 0xFFEFD5), ("peachpuff", 0xFFDAB9),
    ("peru", 0xCD853F), ("pink", 0xFFC0CB), ("plum", 0xDDA0DD),
    ("powderblue", 0xB0E0E6), ("purple", 0x800080), ("red", 0xFF0000),
    ("rosybrown", 0xBC8F8F), ("royalblue", 0x4169E1), ("saddlebrown", 0x8B4513),
    ("salmon", 0xFA8072), ("sandybrown", 0xF4A460), ("seagreen", 0x2E8B57),
    ("seashell", 0xFFF5EE), ("sienna", 0xA0522D), ("silver", 0xC0C0C0),
    ("skyblue", 0x87CEEB), ("slateblue", 0x6A5ACD), ("slategray", 0x708090),
    ("snow", 0xFFFAFA), ("springgreen", 0x00FF7F), ("steelblue", 0x4682B4),
    ("tan", 0xD2B48C), ("teal", 0x008080), ("thistle", 0xD8BFD8),
    ("tomato", 0xFF6347), ("turquoise", 0x40E0D0), ("violet", 0xEE82EE),
    ("wheat", 0xF5DEB3), ("white", 0xFFFFFF), ("whitesmoke", 0xF5F5F5),
    ("yellow", 0xFFFF00), ("yellowgreen", 0x9ACD32),
];

/// A colour by its name, where PowerPoint shortens dark, light and medium.
fn preset_color(name: &str) -> Option<[u8; 3]> {
    if name.len() > 30 {
        return None;
    }
    let whole = [("dk", "dark"), ("lt", "light"), ("med", "medium")]
        .into_iter()
        .find_map(|(short, long)| {
            let rest = name.strip_prefix(short)?;
            rest.starts_with(|c: char| c.is_ascii_uppercase())
                .then(|| format!("{long}{rest}"))
        })
        .unwrap_or_else(|| name.to_owned())
        .to_ascii_lowercase()
        .replace("grey", "gray");
    let at = NAMED.binary_search_by_key(&whole.as_str(), |n| n.0).ok()?;
    let [_, r, g, b] = NAMED.get(at)?.1.to_be_bytes();
    Some([r, g, b])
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
                    tile: tile(el.attr("prst").unwrap_or("pct50")).unwrap_or_else(|| {
                        self.note("an unknown pattern is shown as dots".to_owned());
                        [0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55]
                    }),
                    fore: side("fgClr", [0, 0, 0, 255]),
                    back: side("bgClr", [255; 4]),
                }
            }
            "blipFill" => self.picture_fill(el, ph).unwrap_or(Fill::None),
            "grpFill" => Fill::Group,
            _ => Fill::None,
        }
    }

    /// A change to the colours of a picture or of a shape.
    pub fn change(&self, e: &Element, ph: Option<Rgba>) -> Option<Change> {
        let hue = || number(e, "hue").unwrap_or(0.0) / 21_600_000.0;
        Some(match e.local() {
            "duotone" => {
                let mut two = e.elements().take(2).map(|c| self.color(c, ph));
                Change::Two(two.next()??, two.next()??)
            }
            "lum" => Change::Light {
                bright: share(e, "bright").unwrap_or(0.0).clamp(-1.0, 1.0),
                contrast: share(e, "contrast").unwrap_or(0.0).clamp(-1.0, 1.0),
            },
            "grayscl" => Change::Grey,
            "biLevel" => Change::BlackWhite(share(e, "thresh").unwrap_or(0.5)),
            "clrChange" => {
                let side = |n| self.color_in(e.child(ns::A, n)?, ph);
                Change::Swap(side("clrFrom")?, side("clrTo")?)
            }
            "clrRepl" => Change::All(self.color_in(e, ph)?),
            "hsl" => {
                let of = |n| share(e, n).unwrap_or(1.0).clamp(0.0, 100.0);
                Change::Hsl(hue(), of("sat"), of("lum"))
            }
            "tint" => Change::Tint(hue(), share(e, "amt").unwrap_or(0.0)),
            "alphaInv" => Change::Alpha(Alpha::Inverse),
            "alphaFloor" => Change::Alpha(Alpha::Floor),
            "alphaCeiling" => Change::Alpha(Alpha::Ceiling),
            "alphaBiLevel" => Change::Alpha(Alpha::Step(share(e, "thresh").unwrap_or(0.5))),
            "alphaRepl" => {
                let a = share(e, "a").unwrap_or(1.0).clamp(0.0, 1.0);
                Change::Alpha(Alpha::All(a))
            }
            "fillOverlay" => match self.fill(fill_of(e)?, ph) {
                Fill::Solid(c) => Change::Over(c, Blend::of(e)),
                _ => return None,
            },
            _ => return None,
        })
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
        let changes = blip
            .elements()
            .take(20)
            .filter_map(|e| self.change(e, ph))
            .collect();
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
        let third = 1.0 / 3.0;
        let bands: &[(f64, f64)] = match all.iter().find_map(|l| l.attr("cmpd")) {
            Some("dbl") => &[(0.0, third), (2.0 * third, 1.0)],
            Some("thickThin") => &[(0.0, 0.6), (0.8, 1.0)],
            Some("thinThick") => &[(0.0, 0.2), (0.4, 1.0)],
            Some("tri") => &[
                (0.0, third / 2.0),
                (third, 2.0 * third),
                (1.0 - third / 2.0, 1.0),
            ],
            _ => &[],
        };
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
                bands: bands.to_vec(),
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
        if list.local() == "effectDag" {
            let net = Net::read(list, self, ph);
            out.net = net.map(Rc::new);
            return out;
        }
        // Each kind stands there once.
        let mut seen = BTreeSet::new();
        for e in list.elements().take(20).filter(|e| seen.insert(e.local())) {
            self.effect(e, ph, &mut out);
        }
        out
    }

    /// Reads one effect. Nothing else is one.
    pub fn effect(&self, e: &Element, ph: Option<Rgba>, out: &mut Effects) -> bool {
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
                    lean: Lean::read(e),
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
                    lean: Lean::NONE,
                    blur: r * 0.7,
                    dx: 0.0,
                    dy: 0.0,
                    grow: r * 0.4,
                });
            }
            "softEdge" => out.edge = length(e, "rad").unwrap_or(0.0),
            "reflection" => {
                let of = |n: &str, usual: f64| {
                    number(e, n)
                        .map_or(usual, |v| v / 100_000.0)
                        .clamp(0.0, 1.0)
                };
                let dir = number(e, "dir").unwrap_or(0.0) / 60_000.0;
                let (s, c) = dir.to_radians().sin_cos();
                let dist = length(e, "dist").unwrap_or(0.0);
                out.mirror = Some(Mirror {
                    lean: Lean::read(e),
                    fades: number(e, "fadeDir").map_or(90.0, |v| v / 60_000.0),
                    strong: (of("stA", 1.0), of("endA", 0.0)),
                    reach: (of("stPos", 0.0), of("endPos", 1.0)),
                    gap: (dist * c, dist * s),
                    blur: length(e, "blurRad").unwrap_or(0.0),
                });
            }
            "prstShdw" => self.old_shadow(e, ph, &mut out.soft),
            "blur" => out.blur = length(e, "rad").unwrap_or(0.0),
            "fillOverlay" => {
                let color = fill_of(e).and_then(|f| match self.fill(f, ph) {
                    Fill::Solid(c) => Some(c),
                    Fill::None => None,
                    _ => {
                        self.note("an effect that lays more than a colour over a shape");
                        None
                    }
                });
                out.over = color.map(|c| (c, Blend::of(e)));
            }
            _ => return false,
        }
        true
    }

    /// One of the twenty shadows of old, as PowerPoint draws them today.
    fn old_shadow(&self, e: &Element, ph: Option<Rgba>, out: &mut Vec<Soft>) {
        let dist = length(e, "dist").unwrap_or(0.0);
        let dir = number(e, "dir").unwrap_or(0.0) / 60_000.0;
        let (s, c) = dir.to_radians().sin_cos();
        let color = self.color_in(e, ph).unwrap_or([0, 0, 0, 255]);
        let one = |scale, skew, at, by: f64, color| Soft {
            lean: Lean {
                scale,
                skew: (skew, 0.0),
                at,
                turns: true,
            },
            color,
            blur: 0.0,
            dx: dist * c * by,
            dy: dist * s * by,
            grow: 0.0,
        };
        let low = (0.5, 1.0);
        let pale = [
            color[0],
            color[1],
            color[2],
            (u32::from(color[3]) * 69 / 100) as u8,
        ];
        let n = e.attr("prst").and_then(|p| p.strip_prefix("shdw"));
        let (scale, skew, at) = match n {
            Some("3" | "11") => ((1.0, 0.5), 0.866, low),
            Some("4" | "12") => ((1.0, 0.5), -0.866, low),
            Some("7" | "15") => ((1.0, -0.5), 0.866, low),
            Some("8" | "16") => ((1.0, -0.5), -0.866, low),
            Some("9") => ((0.75, 0.75), 0.0, (0.0, 0.0)),
            Some("10") => ((1.25, 1.25), 0.0, (1.0, 1.0)),
            Some("19") => ((1.0, 0.5), 0.0, low),
            Some("20") => ((1.0, -1.0), 0.0, low),
            _ => ((1.0, 1.0), 0.0, low),
        };
        // Some have a paler one behind them.
        match n {
            Some("13") => out.push(one(scale, skew, at, 2.0, pale)),
            Some("17" | "18") => out.push(one(scale, skew, at, -1.0, pale)),
            _ => {}
        }
        out.push(one(scale, skew, at, 1.0, color));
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

/// The tile of a pattern: eight rows of eight places, hung up at the corner
/// of the slide.
fn tile(name: &str) -> Option<[u8; 8]> {
    Some(match name {
        "pct5" => [0x80, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00],
        "pct10" => [0x80, 0x00, 0x08, 0x00, 0x80, 0x00, 0x08, 0x00],
        "pct20" => [0x88, 0x00, 0x22, 0x00, 0x88, 0x00, 0x22, 0x00],
        "pct25" => [0x88, 0x22, 0x88, 0x22, 0x88, 0x22, 0x88, 0x22],
        "pct30" => [0xAA, 0x44, 0xAA, 0x11, 0xAA, 0x44, 0xAA, 0x11],
        "pct40" => [0xAA, 0x55, 0xAA, 0x51, 0xAA, 0x55, 0xAA, 0x15],
        "pct50" => [0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55],
        "pct60" => [0xEE, 0x55, 0xBB, 0x55, 0xEE, 0x55, 0xBB, 0x55],
        "pct70" => [0x77, 0xDD, 0x77, 0xDD, 0x77, 0xDD, 0x77, 0xDD],
        "pct75" => [0x77, 0xFF, 0xDD, 0xFF, 0x77, 0xFF, 0xDD, 0xFF],
        "pct80" => [0xEF, 0xFF, 0xFE, 0xFF, 0xEF, 0xFF, 0xFE, 0xFF],
        "pct90" => [0xFF, 0xFF, 0xFF, 0xF7, 0xFF, 0xFF, 0xFF, 0x7F],
        "horz" => [0xFF, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
        "vert" => [0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80],
        "ltHorz" => [0xFF, 0x00, 0x00, 0x00, 0xFF, 0x00, 0x00, 0x00],
        "ltVert" => [0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88, 0x88],
        "dkHorz" => [0xFF, 0xFF, 0x00, 0x00, 0xFF, 0xFF, 0x00, 0x00],
        "dkVert" => [0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC],
        "narHorz" => [0xFF, 0x00, 0xFF, 0x00, 0xFF, 0x00, 0xFF, 0x00],
        "narVert" => [0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55, 0x55],
        "dashHorz" => [0xF0, 0x00, 0x00, 0x00, 0x0F, 0x00, 0x00, 0x00],
        "dashVert" => [0x80, 0x80, 0x80, 0x80, 0x08, 0x08, 0x08, 0x08],
        "cross" => [0xFF, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80],
        "dnDiag" => [0x80, 0x40, 0x20, 0x10, 0x08, 0x04, 0x02, 0x01],
        "upDiag" => [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80],
        "ltDnDiag" => [0x88, 0x44, 0x22, 0x11, 0x88, 0x44, 0x22, 0x11],
        "ltUpDiag" => [0x11, 0x22, 0x44, 0x88, 0x11, 0x22, 0x44, 0x88],
        "dkDnDiag" => [0xCC, 0x66, 0x33, 0x99, 0xCC, 0x66, 0x33, 0x99],
        "dkUpDiag" => [0x33, 0x66, 0xCC, 0x99, 0x33, 0x66, 0xCC, 0x99],
        "wdDnDiag" => [0xC1, 0xE0, 0x70, 0x38, 0x1C, 0x0E, 0x07, 0x83],
        "wdUpDiag" => [0x83, 0x07, 0x0E, 0x1C, 0x38, 0x70, 0xE0, 0xC1],
        "dashDnDiag" => [0x00, 0x00, 0x88, 0x44, 0x22, 0x11, 0x00, 0x00],
        "dashUpDiag" => [0x00, 0x00, 0x11, 0x22, 0x44, 0x88, 0x00, 0x00],
        "diagCross" => [0x81, 0x42, 0x24, 0x18, 0x18, 0x24, 0x42, 0x81],
        "smCheck" => [0x99, 0x66, 0x66, 0x99, 0x99, 0x66, 0x66, 0x99],
        "lgCheck" => [0xF0, 0xF0, 0xF0, 0xF0, 0x0F, 0x0F, 0x0F, 0x0F],
        "smGrid" => [0xFF, 0x88, 0x88, 0x88, 0xFF, 0x88, 0x88, 0x88],
        "lgGrid" => [0xFF, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80],
        "dotGrid" => [0xAA, 0x00, 0x80, 0x00, 0x80, 0x00, 0x80, 0x00],
        "smConfetti" => [0x80, 0x08, 0x40, 0x02, 0x10, 0x01, 0x20, 0x04],
        "lgConfetti" => [0xB1, 0x30, 0x03, 0x1B, 0xD8, 0xC0, 0x0C, 0x8D],
        "horzBrick" => [0xFF, 0x80, 0x80, 0x80, 0xFF, 0x08, 0x08, 0x08],
        "diagBrick" => [0x01, 0x02, 0x04, 0x08, 0x18, 0x24, 0x42, 0x81],
        "solidDmnd" => [0x10, 0x38, 0x7C, 0xFE, 0x7C, 0x38, 0x10, 0x00],
        "openDmnd" => [0x82, 0x44, 0x28, 0x10, 0x28, 0x44, 0x82, 0x01],
        "dotDmnd" => [0x80, 0x00, 0x22, 0x00, 0x08, 0x00, 0x22, 0x00],
        "plaid" => [0xAA, 0x55, 0xAA, 0x55, 0xF0, 0xF0, 0xF0, 0xF0],
        "sphere" => [0x77, 0x89, 0x8F, 0x8F, 0x77, 0x98, 0xF8, 0xF8],
        "weave" => [0x88, 0x54, 0x22, 0x45, 0x88, 0x14, 0x22, 0x51],
        "divot" => [0x00, 0x10, 0x08, 0x10, 0x00, 0x80, 0x01, 0x80],
        "shingle" => [0x03, 0x84, 0x48, 0x30, 0x0C, 0x02, 0x01, 0x01],
        "wave" => [0x00, 0x18, 0x25, 0xC0, 0x00, 0x18, 0x25, 0xC0],
        "trellis" => [0xFF, 0x66, 0xFF, 0x99, 0xFF, 0x66, 0xFF, 0x99],
        "zigZag" => [0x81, 0x42, 0x24, 0x18, 0x81, 0x42, 0x24, 0x18],
        _ => return None,
    })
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
