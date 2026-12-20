//! How lengths, colours, fills and lines are written in JSON.

use kheru_ooxml::color::{Color, SchemeColor};
use kheru_ooxml::drawing::{Reflection, Shadow};
use kheru_ooxml::units::Emu;
use serde_json::{Value, json};

use crate::decode::{Cx, Decode, Defs, decode_map, object, suggest, words};
use crate::depth::ThreeDSpec;

/// The largest length accepted, in points. No slide is larger.
pub const MAX_PT: f64 = 4032.0;

fn split_unit(s: &str) -> Option<(f64, &str)> {
    let s = s.trim();
    let split = s
        .char_indices()
        .find(|(_, c)| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+')))
        .map_or(s.len(), |(i, _)| i);
    let n: f64 = s[..split].parse().ok()?;
    n.is_finite().then_some((n, s[split..].trim()))
}

fn points(n: f64, unit: &str) -> Option<f64> {
    Some(match unit {
        "" | "pt" => n,
        "mm" => n * 72.0 / 25.4,
        "cm" => n * 72.0 / 2.54,
        "in" => n * 72.0,
        "px" => n * 0.75,
        _ => return None,
    })
}

/// A length, held in points.
///
/// In JSON: a number of points, or text with a unit: `"12pt"`, `"1.5cm"`,
/// `"10mm"`, `"2in"`, `"16px"`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Length(pub f64);

impl Length {
    fn parse(v: &Value) -> Result<f64, String> {
        let pt = match v {
            Value::Number(n) => n.as_f64().filter(|n| n.is_finite()),
            Value::String(s) => {
                let Some((n, unit)) = split_unit(s) else {
                    return Err(format!("\"{s}\" does not start with a number"));
                };
                match points(n, unit) {
                    Some(pt) => Some(pt),
                    None => return Err(format!("\"{unit}\" is not a unit of length")),
                }
            }
            _ => None,
        };
        match pt {
            Some(pt) if pt.abs() <= MAX_PT => Ok(pt),
            Some(_) => Err(format!("lengths go up to {MAX_PT} points")),
            None => Err("expected a length such as 12, \"12pt\" or \"1.5cm\"".into()),
        }
    }
}

impl Decode for Length {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match Self::parse(v) {
            Ok(pt) => Some(Self(pt)),
            Err(m) => {
                cx.error(m, Some("use pt, mm, cm, in or px".into()));
                None
            }
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        defs.named("Length", |_| {
            json!({
                "description": "A length: a number of points, or text with a unit such as \"12pt\", \"1.5cm\", \"10mm\", \"2in\" or \"16px\".",
                "anyOf": [{ "type": "number" }, { "type": "string", "pattern": "^[-+]?[0-9.]+ ?(pt|mm|cm|in|px)?$" }]
            })
        })
    }
}

/// A position or size on the slide: a length, or a share of the slide.
///
/// In JSON: a length, or a percentage such as `"50%"` of the slide's width
/// (for `x` and `width`) or height (for `y` and `height`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Dim {
    /// In points.
    Pt(f64),
    /// As a fraction of the slide.
    Share(f64),
}

impl Dim {
    /// The value in points, given the full extent.
    pub fn resolve(self, full: f64) -> f64 {
        match self {
            Self::Pt(pt) => pt,
            Self::Share(s) => s * full,
        }
    }
}

impl Decode for Dim {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        if let Some((n, "%")) = v.as_str().and_then(split_unit) {
            if (-1000.0..=1000.0).contains(&n) {
                return Some(Self::Share(n / 100.0));
            }
            cx.error("percentages go from -1000% to 1000%", None);
            return None;
        }
        Length::decode(v, cx).map(|l| Self::Pt(l.0))
    }
    fn schema(defs: &mut Defs) -> Value {
        let length = Length::schema(defs);
        defs.named("Dim", |_| {
            json!({
                "description": "A position or size: a length, or a share of the slide such as \"50%\".",
                "anyOf": [length, { "type": "string", "pattern": "^[-+]?[0-9.]+ ?%$" }]
            })
        })
    }
}

/// A factor: a number, or a percentage such as `"120%"`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Factor(pub f64);

impl Decode for Factor {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        let n = match v {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => match split_unit(s) {
                Some((n, "%")) => Some(n / 100.0),
                Some((n, "")) => Some(n),
                _ => None,
            },
            _ => None,
        };
        match n.filter(|n| n.is_finite() && (0.0..=100.0).contains(n)) {
            Some(n) => Some(Self(n)),
            None => {
                cx.expected("a factor such as 1.2 or \"120%\"", v);
                None
            }
        }
    }
    fn schema(_: &mut Defs) -> Value {
        json!({ "anyOf": [{ "type": "number", "minimum": 0 }, { "type": "string", "pattern": "^[0-9.]+ ?%?$" }] })
    }
}

/// The names of the colours a theme defines, with what they stand for.
pub const THEME_COLORS: &[&str] = &[
    "text",
    "background",
    "text2",
    "background2",
    "accent",
    "accent1",
    "accent2",
    "accent3",
    "accent4",
    "accent5",
    "accent6",
    "link",
    "muted",
    "subtle",
    "surface",
    "good",
    "warning",
    "bad",
];

const NAMED: &[(&str, [u8; 3])] = &[
    ("black", [0, 0, 0]),
    ("white", [255, 255, 255]),
    ("gray", [128, 128, 128]),
    ("grey", [128, 128, 128]),
    ("silver", [192, 192, 192]),
    ("red", [220, 38, 38]),
    ("orange", [234, 88, 12]),
    ("yellow", [234, 179, 8]),
    ("green", [22, 163, 74]),
    ("teal", [13, 148, 136]),
    ("blue", [37, 99, 235]),
    ("navy", [30, 58, 138]),
    ("purple", [124, 58, 237]),
    ("pink", [219, 39, 119]),
    ("brown", [146, 64, 14]),
];

/// A colour.
///
/// In JSON: `"#rrggbb"`, `"#rgb"` or `"#rrggbbaa"`; a colour of the theme
/// (`"text"`, `"background"`, `"text2"`, `"background2"`, `"accent1"` to
/// `"accent6"`, `"link"`, and the shades `"muted"`, `"subtle"`, `"surface"`);
/// a signal colour (`"good"`, `"warning"`, `"bad"`); a plain name such as
/// `"black"`; or an object `{"base": ..., "lighter": 0.4, "opacity": 0.5}`.
/// Theme colours follow the theme when it is changed in PowerPoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Paint(pub Color);

impl Paint {
    /// Parses the text form.
    pub fn parse(s: &str) -> Result<Color, String> {
        let t = s.trim();
        if let Some(hex) = t.strip_prefix('#') {
            let bad = || format!("\"{s}\" is not a hexadecimal colour such as #1a2b3c");
            if !hex.is_ascii() {
                return Err(bad());
            }
            let digit = |i: usize| u8::from_str_radix(&hex[i..=i], 16).ok().map(|d| d * 17);
            let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
            let (r, g, b, a) = match hex.len() {
                3 | 4 => (
                    digit(0),
                    digit(1),
                    digit(2),
                    if hex.len() == 4 { digit(3) } else { Some(255) },
                ),
                6 | 8 => (
                    byte(0),
                    byte(2),
                    byte(4),
                    if hex.len() == 8 { byte(6) } else { Some(255) },
                ),
                _ => return Err(bad()),
            };
            let (Some(r), Some(g), Some(b), Some(a)) = (r, g, b, a) else {
                return Err(bad());
            };
            return Ok(Color::rgb(r, g, b).with_alpha(f64::from(a) / 255.0));
        }
        let name = t.to_lowercase().replace(['-', ' ', '_'], "");
        let scheme = Color::scheme;
        Ok(match name.as_str() {
            "text" | "text1" => scheme(SchemeColor::Tx1),
            "background" | "background1" => scheme(SchemeColor::Bg1),
            "text2" => scheme(SchemeColor::Tx2),
            "background2" | "surface" => scheme(SchemeColor::Bg2),
            "accent" | "accent1" => scheme(SchemeColor::Accent(1)),
            "accent2" => scheme(SchemeColor::Accent(2)),
            "accent3" => scheme(SchemeColor::Accent(3)),
            "accent4" => scheme(SchemeColor::Accent(4)),
            "accent5" => scheme(SchemeColor::Accent(5)),
            "accent6" => scheme(SchemeColor::Accent(6)),
            "link" => scheme(SchemeColor::Hlink),
            // Shades of the text colour, see-through so that they work on
            // light and on dark backgrounds alike.
            "muted" => scheme(SchemeColor::Tx1).with_alpha(0.65),
            "subtle" => scheme(SchemeColor::Tx1).with_alpha(0.12),
            "good" => Color::rgb(0x15, 0x80, 0x3D),
            "warning" => Color::rgb(0xB4, 0x53, 0x09),
            "bad" => Color::rgb(0xB9, 0x1C, 0x1C),
            other => match NAMED.iter().find(|(n, _)| *n == other) {
                Some((_, [r, g, b])) => Color::rgb(*r, *g, *b),
                None => {
                    let mut all: Vec<&str> = THEME_COLORS.to_vec();
                    all.extend(NAMED.iter().map(|(n, _)| *n));
                    let hint = crate::decode::closest(t, all.iter().copied())
                        .map(|c| format!(" (did you mean \"{c}\"?)"))
                        .unwrap_or_default();
                    return Err(format!("\"{s}\" is not a colour{hint}"));
                }
            },
        })
    }
}

object! {
    /// A colour with changes.
    pub struct PaintParts {
        /// The colour that is changed.
        pub base: String,
        /// How much lighter, from 0 to 1 (white).
        pub lighter: Option<f64>,
        /// How much darker, from 0 to 1 (black).
        pub darker: Option<f64>,
        /// How opaque, from 0 (invisible) to 1.
        pub opacity: Option<f64>,
    }
    required(base)
}

impl Decode for Paint {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::String(s) => match Self::parse(s) {
                Ok(c) => Some(Self(c)),
                Err(m) => {
                    cx.error(
                        m,
                        Some("use #rrggbb or a theme colour such as \"accent1\"".into()),
                    );
                    None
                }
            },
            Value::Object(m) => {
                let parts: PaintParts = decode_map(m, cx, &[]);
                let mut c = match Self::parse(&parts.base) {
                    Ok(c) => c,
                    Err(e) => {
                        if !parts.base.is_empty() {
                            cx.key("base", |cx| cx.error(e, None));
                        }
                        return None;
                    }
                };
                let unit = |cx: &mut Cx, key: &str, v: Option<f64>| -> Option<f64> {
                    let v = v?;
                    if (0.0..=1.0).contains(&v) {
                        Some(v)
                    } else {
                        cx.key(key, |cx| cx.error("expected a number from 0 to 1", None));
                        None
                    }
                };
                if let Some(l) = unit(cx, "lighter", parts.lighter) {
                    c = c.lighter(l);
                }
                if let Some(d) = unit(cx, "darker", parts.darker) {
                    c = c.darker(d);
                }
                if let Some(o) = unit(cx, "opacity", parts.opacity) {
                    c = c.with_alpha(o);
                }
                Some(Self(c))
            }
            other => {
                cx.expected("a colour", other);
                None
            }
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        let parts = PaintParts::schema(defs);
        defs.named("Color", |_| {
            json!({
                "description": "A colour: \"#rrggbb\"; a theme colour (text, background, text2, background2, accent1 to accent6, link, muted, subtle, surface); a signal colour (good, warning, bad); a plain name such as \"black\"; or an object with base, lighter, darker and opacity. Prefer theme colours: they follow the theme.",
                "anyOf": [{ "type": "string" }, parts]
            })
        })
    }
}

words! {
    /// The kind of a gradient.
    pub enum GradientKind { Linear = "linear", Radial = "radial" }
}

object! {
    /// A gradient.
    pub struct GradientSpec {
        /// How the gradient runs.
        pub kind: GradientKind,
        /// The colours in order, evenly spread.
        pub stops: Vec<Paint>,
        /// The direction of a linear gradient in degrees: 0 runs left to right, 90 top to bottom.
        pub angle: f64,
    }
    required(stops)
}

/// How an area is filled.
///
/// In JSON: a colour, `"none"`, or a gradient object
/// `{"kind": "linear", "stops": ["accent1", "accent2"], "angle": 90}`.
#[derive(Debug, Clone, PartialEq)]
pub enum FillSpec {
    /// Not filled.
    None,
    /// One colour.
    Solid(Color),
    /// A gradient.
    Gradient(GradientSpec),
}

impl Decode for FillSpec {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::String(s) if s.trim().eq_ignore_ascii_case("none") => Some(Self::None),
            Value::Object(m) if m.contains_key("stops") => {
                let g: GradientSpec = decode_map(m, cx, &[]);
                if !(2..=16).contains(&g.stops.len()) {
                    cx.key("stops", |cx| {
                        cx.error("a gradient has 2 to 16 colours", None)
                    });
                    return None;
                }
                Some(Self::Gradient(g))
            }
            other => Paint::decode(other, cx).map(|p| Self::Solid(p.0)),
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        let (paint, gradient) = (Paint::schema(defs), GradientSpec::schema(defs));
        defs.named("Fill", |_| {
            json!({
                "description": "A fill: a colour, \"none\", or a gradient.",
                "anyOf": [paint, { "const": "none" }, gradient]
            })
        })
    }
}

words! {
    /// The pattern of a line.
    pub enum Dash {
        Solid = "solid",
        Dotted = "dotted",
        Dashed = "dashed",
        DashDotted = "dash_dotted",
        LongDashed = "long_dashed",
    }
}

impl Dash {
    /// The preset name in DrawingML.
    pub fn preset(self) -> &'static str {
        match self {
            Self::Solid => "solid",
            Self::Dotted => "sysDot",
            Self::Dashed => "dash",
            Self::DashDotted => "dashDot",
            Self::LongDashed => "lgDash",
        }
    }
}

object! {
    /// A line with its settings.
    pub struct StrokeParts {
        /// The colour.
        pub paint: Option<Paint>,
        /// The width.
        pub thickness: Option<Length>,
        /// The pattern.
        pub dash: Option<Dash>,
    }
}

/// A line around a shape, or a line itself.
///
/// In JSON: a colour, `"none"`, a width such as `"2pt"`, or an object
/// `{"paint": "accent1", "thickness": "2pt", "dash": "dashed"}`.
#[derive(Debug, Clone, PartialEq)]
pub enum StrokeSpec {
    /// No line.
    None,
    /// A line; what is not set comes from the theme.
    Line(StrokeParts),
}

impl Decode for StrokeSpec {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        let parts = match v {
            Value::String(s) if s.trim().eq_ignore_ascii_case("none") => return Some(Self::None),
            Value::Bool(false) => return Some(Self::None),
            Value::Number(_) => StrokeParts {
                thickness: Some(Length::decode(v, cx)?),
                ..StrokeParts::default()
            },
            Value::String(s) if split_unit(s).is_some() => StrokeParts {
                thickness: Some(Length::decode(v, cx)?),
                ..StrokeParts::default()
            },
            Value::Object(m) if !m.contains_key("base") => decode_map(m, cx, &[]),
            other => StrokeParts {
                paint: Some(Paint::decode(other, cx)?),
                ..StrokeParts::default()
            },
        };
        if let Some(t) = parts.thickness
            && !(0.0..=200.0).contains(&t.0)
        {
            cx.error("a line is 0 to 200 points wide", None);
            return None;
        }
        Some(Self::Line(parts))
    }
    fn schema(defs: &mut Defs) -> Value {
        let (paint, length, parts) = (
            Paint::schema(defs),
            Length::schema(defs),
            StrokeParts::schema(defs),
        );
        defs.named("Stroke", |_| {
            json!({
                "description": "A line: a colour, \"none\", a width, or an object with paint, thickness and dash.",
                "anyOf": [paint, { "const": "none" }, length, parts]
            })
        })
    }
}

/// The longest blur, glow or soft edge, in points.
const MAX_SOFT: f64 = 100.0;

pub(crate) fn within(v: Option<Length>, key: &str, max: f64, cx: &mut Cx) -> bool {
    let ok = v.is_none_or(|l| (0.0..=max).contains(&l.0));
    if !ok {
        cx.key(key, |cx| cx.error(format!("0 to {max} points"), None));
    }
    ok
}

object! {
    /// How a shadow looks.
    pub struct ShadowParts {
        /// The colour, best with some opacity. Black, barely seen, by default.
        pub paint: Option<Paint>,
        /// How soft the edge of the shadow is, up to 100 points.
        pub blur: Option<Length>,
        /// How far the shadow is moved, up to 200 points.
        pub distance: Option<Length>,
        /// Where it is moved to, in degrees: 0 to the right, 90 down.
        pub angle: Option<f64>,
        /// Whether the shadow falls into the element instead of behind it.
        pub inner: Option<bool>,
    }
}

/// A shadow.
///
/// In JSON: `true` for the one of the theme, `false` for none, or an object
/// `{"paint": {"base": "black", "opacity": 0.3}, "blur": 8, "distance": 4, "angle": 45}`.
#[derive(Debug, Clone, PartialEq)]
pub enum ShadowSpec {
    /// No shadow.
    None,
    /// The shadow of the theme.
    Theme,
    /// A shadow of its own; what is not set is as in the theme.
    Own(ShadowParts),
}

impl Decode for ShadowSpec {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::Bool(true) => Some(Self::Theme),
            Value::Bool(false) => Some(Self::None),
            Value::String(s) if s.trim().eq_ignore_ascii_case("none") => Some(Self::None),
            Value::Object(m) => {
                let p: ShadowParts = decode_map(m, cx, &[]);
                let mut ok = within(p.blur, "blur", MAX_SOFT, cx);
                ok &= within(p.distance, "distance", 200.0, cx);
                if p.angle.is_some_and(|a| !(-360.0..=360.0).contains(&a)) {
                    cx.key("angle", |cx| {
                        cx.error("an angle goes from -360 to 360 degrees", None)
                    });
                    ok = false;
                }
                ok.then_some(Self::Own(p))
            }
            other => {
                cx.expected("true, false or a shadow", other);
                None
            }
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        let parts = ShadowParts::schema(defs);
        defs.named("Shadow", |_| {
            json!({
                "description": "A shadow: true for the one of the theme, false or \"none\" for none, or an object with paint, blur, distance, angle and inner.",
                "anyOf": [{ "type": "boolean" }, { "const": "none" }, parts]
            })
        })
    }
}

/// The shadow meant by `spec`, where `theme` is the one of the theme.
pub(crate) fn shadow_of(spec: &ShadowSpec, theme: Option<Shadow>) -> Option<Shadow> {
    match spec {
        ShadowSpec::None => None,
        ShadowSpec::Theme => theme,
        ShadowSpec::Own(p) => Some(theme.unwrap_or_else(Shadow::soft)).map(|theme| Shadow {
            color: p.paint.map_or(theme.color, |c| c.0),
            blur: p.blur.map_or(theme.blur, |l| Emu::from_pt(l.0)),
            distance: p.distance.map_or(theme.distance, |l| Emu::from_pt(l.0)),
            direction: p.angle.map_or(theme.direction, |a| {
                (a.rem_euclid(360.0) * 60_000.0).round() as i32
            }),
            inner: p.inner.unwrap_or(theme.inner),
        }),
    }
}

object! {
    /// How a glow looks.
    pub struct GlowParts {
        /// The colour. The theme's first accent colour by default.
        pub paint: Option<Paint>,
        /// How far it reaches, up to 100 points. 8 by default.
        pub radius: Option<Length>,
    }
}

impl GlowParts {
    /// No glow.
    fn none() -> Self {
        Self {
            radius: Some(Length(0.0)),
            ..Self::default()
        }
    }
}

/// A glow around an element.
///
/// In JSON: a colour, or an object `{"paint": "accent2", "radius": 12}`.
#[derive(Debug, Clone, PartialEq)]
pub struct GlowSpec(pub GlowParts);

impl Decode for GlowSpec {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        let parts = match v {
            Value::Bool(false) => return Some(Self(GlowParts::none())),
            Value::String(s) if s.trim().eq_ignore_ascii_case("none") => {
                return Some(Self(GlowParts::none()));
            }
            Value::Object(m) if !m.contains_key("base") => decode_map(m, cx, &[]),
            other => GlowParts {
                paint: Some(Paint::decode(other, cx)?),
                ..GlowParts::default()
            },
        };
        within(parts.radius, "radius", MAX_SOFT, cx).then_some(Self(parts))
    }
    fn schema(defs: &mut Defs) -> Value {
        let (paint, parts) = (Paint::schema(defs), GlowParts::schema(defs));
        defs.named("Glow", |_| {
            json!({
                "description": "A glow: a colour, an object with paint and radius, or false or \"none\" for none.",
                "anyOf": [paint, parts, { "enum": [false, "none"] }]
            })
        })
    }
}

object! {
    /// How a reflection looks.
    pub struct ReflectionParts {
        /// How much of the element is seen in it, from 0 to 1. 0.35 by
        /// default.
        pub size: Option<f64>,
        /// How strong it begins, from 0 to 1. 0.5 by default.
        pub opacity: Option<f64>,
        /// The gap between the element and its reflection, up to 100
        /// points. None by default.
        pub distance: Option<Length>,
        /// How soft it is, up to 100 points. 0.5 by default.
        pub blur: Option<Length>,
    }
}

/// A reflection below an element.
///
/// In JSON: `true`, `false`, or an object `{"size": 0.35, "opacity": 0.5}`.
#[derive(Debug, Clone, PartialEq)]
pub struct ReflectionSpec(pub Option<ReflectionParts>);

impl Decode for ReflectionSpec {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::Bool(true) => Some(Self(Some(ReflectionParts::default()))),
            Value::Bool(false) => Some(Self(None)),
            Value::String(s) if s.trim().eq_ignore_ascii_case("none") => Some(Self(None)),
            Value::Object(m) => {
                let p: ReflectionParts = decode_map(m, cx, &[]);
                let mut ok = within(p.distance, "distance", MAX_SOFT, cx);
                ok &= within(p.blur, "blur", MAX_SOFT, cx);
                for (key, v) in [("size", p.size), ("opacity", p.opacity)] {
                    if v.is_some_and(|v| !(0.0..=1.0).contains(&v)) {
                        cx.key(key, |cx| cx.error("a share goes from 0 to 1", None));
                        ok = false;
                    }
                }
                ok.then_some(Self(Some(p)))
            }
            other => {
                cx.expected("true, false or a reflection", other);
                None
            }
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        let parts = ReflectionParts::schema(defs);
        defs.named("Reflection", |_| {
            json!({
                "description": "A reflection below the element: true, false or \"none\", or an object with size, opacity, distance and blur.",
                "anyOf": [{ "type": "boolean" }, { "const": "none" }, parts]
            })
        })
    }
}

/// The reflection meant by `spec`; none if nothing of it would be seen.
pub(crate) fn reflection_of(spec: &ReflectionSpec) -> Option<Reflection> {
    let p = spec.0.as_ref()?;
    let share = |v: Option<f64>, usual: f64| (v.unwrap_or(usual) * 100_000.0).round() as i32;
    let length = |v: Option<Length>, usual: f64| Emu::from_pt(v.map_or(usual, |l| l.0));
    let made = Reflection {
        size: share(p.size, 0.35),
        opacity: share(p.opacity, 0.5),
        distance: length(p.distance, 0.0),
        blur: length(p.blur, 0.5),
    };
    (made.size > 0 && made.opacity > 0).then_some(made)
}

object! {
    /// How an element stands out from what is behind it.
    pub struct Finish {
        /// A shadow: `true` for the one of the theme, or one of its own.
        pub shadow: Option<ShadowSpec>,
        /// A glow around the element.
        pub glow: Option<GlowSpec>,
        /// A reflection below the element: `true`, or how it looks.
        pub reflection: Option<ReflectionSpec>,
        /// Edges that fade out over this distance, up to 100 points.
        pub soft_edge: Option<Length>,
        /// The element in space: `true` for a round edge, or an object with
        /// bevel, depth, material, light and how it is turned.
        pub three_d: Option<ThreeDSpec>,
    }
}

object! {
    /// How what a chart draws stands out from what is behind it.
    pub struct ChartFinish {
        /// A shadow below bars, slices, areas and lines: `true` for the one
        /// of the theme, or one of its own.
        pub shadow: Option<ShadowSpec>,
        /// A glow around them.
        pub glow: Option<GlowSpec>,
        /// Edges that fade out over this distance, up to 100 points.
        pub soft_edge: Option<Length>,
        /// Round or cut edges, a material and light: `true`, or an object
        /// with bevel, material and light. What a chart draws is never
        /// turned and has no depth.
        pub three_d: Option<ThreeDSpec>,
    }
}

/// A font weight: a number from 100 to 900, or a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Weight(pub u16);

const WEIGHTS: &[(&str, u16)] = &[
    ("thin", 100),
    ("light", 300),
    ("regular", 400),
    ("normal", 400),
    ("medium", 500),
    ("semibold", 600),
    ("bold", 700),
    ("black", 900),
];

impl Weight {
    /// Whether the weight is written as bold. Slides know two weights.
    pub fn is_bold(self) -> bool {
        self.0 >= 600
    }
}

impl Decode for Weight {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::Number(n) => match n.as_u64().filter(|n| (100..=900).contains(n)) {
                Some(n) => Some(Self(n as u16)),
                None => {
                    cx.error("a weight is a number from 100 to 900", None);
                    None
                }
            },
            Value::String(s) => match WEIGHTS
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(s.trim()))
            {
                Some((_, w)) => Some(Self(*w)),
                None => {
                    let names: Vec<&str> = WEIGHTS.iter().map(|(n, _)| *n).collect();
                    cx.error(format!("\"{s}\" is not a font weight"), suggest(s, &names));
                    None
                }
            },
            other => {
                cx.expected("a font weight such as \"bold\" or 700", other);
                None
            }
        }
    }
    fn schema(_: &mut Defs) -> Value {
        let names: Vec<&str> = WEIGHTS.iter().map(|(n, _)| *n).collect();
        json!({
            "description": "A font weight. Slides show two: 600 and above is bold.",
            "anyOf": [{ "type": "integer", "minimum": 100, "maximum": 900 }, { "enum": names }]
        })
    }
}

/// One value, or an array of values.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OneOrMany<T>(pub Vec<T>);

impl<T: Decode> Decode for OneOrMany<T> {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::Array(_) => Vec::<T>::decode(v, cx).map(Self),
            other => T::decode(other, cx).map(|x| Self(vec![x])),
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        let item = T::schema(defs);
        json!({ "anyOf": [item, { "type": "array", "items": item }] })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read<T: Decode>(v: Value) -> Result<T, String> {
        let mut cx = Cx::new(8);
        let out = T::decode(&v, &mut cx);
        let problems = cx.finish();
        match (out, problems.first()) {
            (Some(x), None) => Ok(x),
            (_, Some(p)) => Err(p.to_string()),
            (None, None) => Err("nothing".into()),
        }
    }

    #[test]
    fn lengths_take_units() {
        assert_eq!(read::<Length>(json!(12)).unwrap().0, 12.0);
        assert_eq!(read::<Length>(json!("1in")).unwrap().0, 72.0);
        assert!((read::<Length>(json!("2.54 cm")).unwrap().0 - 72.0).abs() < 1e-9);
        assert_eq!(read::<Length>(json!("16px")).unwrap().0, 12.0);
        assert!(
            read::<Length>(json!("12 parsecs"))
                .unwrap_err()
                .contains("not a unit")
        );
        assert!(read::<Length>(json!("1e9pt")).is_err());
        assert!(
            read::<Length>(json!(99999))
                .unwrap_err()
                .contains("go up to")
        );
        assert_eq!(read::<Dim>(json!("50%")).unwrap(), Dim::Share(0.5));
        assert_eq!(read::<Dim>(json!("1in")).unwrap(), Dim::Pt(72.0));
        assert_eq!(read::<Factor>(json!("120%")).unwrap().0, 1.2);
    }

    #[test]
    fn colours_come_in_many_forms() {
        assert_eq!(
            read::<Paint>(json!("#1a2B3c")).unwrap().0,
            Color::rgb(0x1A, 0x2B, 0x3C)
        );
        assert_eq!(
            read::<Paint>(json!("#fff")).unwrap().0,
            Color::rgb(255, 255, 255)
        );
        assert_eq!(
            read::<Paint>(json!("#00000080")).unwrap().0.alpha,
            Some(50_196)
        );
        assert_eq!(
            read::<Paint>(json!("Accent 2")).unwrap().0,
            Color::scheme(SchemeColor::Accent(2))
        );
        let c = read::<Paint>(json!({ "base": "accent1", "lighter": 0.4, "opacity": 0.5 }))
            .unwrap()
            .0;
        assert_eq!((c.lum_off, c.alpha), (Some(40_000), Some(50_000)));
        assert!(
            read::<Paint>(json!("acent1"))
                .unwrap_err()
                .contains("did you mean \"accent1\"")
        );
        assert!(read::<Paint>(json!("#12345")).is_err());
        assert!(read::<Paint>(json!("#ääää")).is_err());
        assert!(read::<Paint>(json!({ "base": "text", "lighter": 7 })).is_err());
    }

    #[test]
    fn fills_and_strokes() {
        assert_eq!(read::<FillSpec>(json!("none")).unwrap(), FillSpec::None);
        assert!(matches!(
            read::<FillSpec>(json!("accent3")).unwrap(),
            FillSpec::Solid(_)
        ));
        let g = read::<FillSpec>(json!({ "stops": ["accent1", "#000"], "angle": 90 })).unwrap();
        assert!(matches!(g, FillSpec::Gradient(ref g) if g.stops.len() == 2 && g.angle == 90.0));
        assert!(read::<FillSpec>(json!({ "stops": ["accent1"] })).is_err());
        assert_eq!(read::<StrokeSpec>(json!("none")).unwrap(), StrokeSpec::None);
        let s = read::<StrokeSpec>(json!("2pt")).unwrap();
        assert!(matches!(s, StrokeSpec::Line(ref p) if p.thickness == Some(Length(2.0))));
        let s = read::<StrokeSpec>(json!({ "paint": "text", "dash": "dashed" })).unwrap();
        assert!(
            matches!(s, StrokeSpec::Line(ref p) if p.dash == Some(Dash::Dashed) && p.paint.is_some())
        );
        assert!(read::<StrokeSpec>(json!("900pt")).is_err());
        assert_eq!(read::<Weight>(json!("Bold")).unwrap().0, 700);
        assert!(read::<Weight>(json!(50)).is_err());
    }
}
