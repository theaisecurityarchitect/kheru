//! The properties of SVG elements, worked out from parent to child.

use std::rc::Rc;

use iteru::geom::Color;
use zeno::{Cap, Join};

use super::css::Property;
use super::path;
use super::surface::Blend;
use crate::canvas::Matrix;
use crate::text::Face;

/// What something is painted with, as it is written.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Spec<'a> {
    None,
    Color(Color),
    /// The colour of the text, whatever that is where it is used.
    Current,
    /// A gradient or a pattern, and what counts if it is not there.
    Part(&'a str, Other),
}

/// The colour instead of a gradient that is not there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Other {
    None,
    Current,
    Color(Color),
}

/// What goes from an element to those within.
#[derive(Debug, Clone)]
pub struct Style<'a> {
    pub fill: Spec<'a>,
    pub stroke: Spec<'a>,
    /// The fill and the stroke of the line a marker stands on.
    pub line: [Spec<'a>; 2],
    pub fill_opacity: f64,
    pub stroke_opacity: f64,
    pub even_odd: bool,
    pub clip_even_odd: bool,
    pub width: f64,
    pub cap: Cap,
    pub join: Join,
    pub miter: f64,
    pub dash: Rc<[f64]>,
    pub dash_at: f64,
    pub color: Color,
    pub size: f64,
    pub face: Face,
    pub bold: bool,
    pub italic: bool,
    /// The part of the text that lies before its place: 0, 0.5 or 1.
    pub anchor: f64,
    pub tracking: f64,
    pub underline: bool,
    pub strike: bool,
    pub hidden: bool,
    /// Where a line begins, where it has corners and where it ends.
    pub markers: [Option<&'a str>; 3],
    pub keep_space: bool,
    /// The measures shares refer to.
    pub view: (f64, f64),
    /// Whether filters count light.
    pub light: bool,
    pub stroke_first: bool,
    /// How far text is moved down, in sizes of its letters.
    pub drop: f64,
    /// How far it is moved down in all, by `baseline-shift`.
    pub shift: f64,
}

/// What an element has for itself.
#[derive(Debug, Clone)]
pub struct Own<'a> {
    pub m: Matrix,
    pub opacity: f64,
    pub clip: Option<&'a str>,
    pub mask: Option<&'a str>,
    pub filter: Option<&'a str>,
    pub blend: Blend,
    /// Not drawn, and nothing within.
    pub gone: bool,
    pub overflow: Option<bool>,
    pub stop: Color,
    pub flood: Color,
    /// The colour of light that falls on something.
    pub light: Color,
    /// Whether a mask goes by how opaque it is, not by how bright.
    pub by_alpha: bool,
    /// Whether a line keeps its width however the picture is scaled.
    pub still: bool,
    /// Something that is not drawn as it should be.
    pub strange: Option<&'static str>,
}

/// The name in `url(#name)`, and what comes after.
pub fn part(value: &str) -> Option<(&str, &str)> {
    let inner = value.trim().strip_prefix("url(")?;
    let (name, rest) = inner.split_once(')')?;
    let name = name.trim().trim_matches(['"', '\'']).trim();
    Some((name.strip_prefix('#')?, rest.trim()))
}

/// A length in the measures of the picture; `base` is what shares are of.
pub fn length(text: &str, base: f64, size: f64) -> Option<f64> {
    let t = text.trim();
    let mut n = path::Numbers::new(t);
    let v = n.number()?;
    let by = match n.rest().trim() {
        "" | "px" => 1.0,
        "%" => base / 100.0,
        "pt" => 96.0 / 72.0,
        "pc" => 16.0,
        "in" => 96.0,
        "mm" => 96.0 / 25.4,
        "cm" => 96.0 / 2.54,
        "em" => size,
        "rem" => 16.0,
        "ex" | "ch" => size / 2.0,
        _ => return None,
    };
    Some(v * by).filter(|v| v.is_finite())
}

/// A share: a number or so many percent.
pub fn share(text: &str) -> Option<f64> {
    length(text, 1.0, 1.0).map(|v| v.clamp(0.0, 1.0))
}

fn color(text: &str, current: Color) -> Option<Color> {
    if text.eq_ignore_ascii_case("currentcolor") {
        return Some(current);
    }
    Color::parse(text)
}

fn spec(text: &str) -> Option<Spec<'_>> {
    if let Some((name, rest)) = part(text) {
        let other = match rest {
            "" | "none" => Other::None,
            t if t.eq_ignore_ascii_case("currentcolor") => Other::Current,
            t => Color::parse(t).map_or(Other::None, Other::Color),
        };
        return Some(Spec::Part(name, other));
    }
    Some(match text {
        "none" => Spec::None,
        t if t.eq_ignore_ascii_case("currentcolor") => Spec::Current,
        t => Spec::Color(Color::parse(t)?),
    })
}

impl Style<'_> {
    pub fn new(view: (f64, f64)) -> Self {
        Self {
            fill: Spec::Color(Color::BLACK),
            stroke: Spec::None,
            line: [Spec::None; 2],
            fill_opacity: 1.0,
            stroke_opacity: 1.0,
            even_odd: false,
            clip_even_odd: false,
            width: 1.0,
            cap: Cap::Butt,
            join: Join::Miter,
            miter: 4.0,
            dash: Rc::new([]),
            dash_at: 0.0,
            color: Color::BLACK,
            size: 16.0,
            face: Face::ARIAL,
            bold: false,
            italic: false,
            anchor: 0.0,
            tracking: 0.0,
            underline: false,
            strike: false,
            hidden: false,
            markers: [None; 3],
            keep_space: false,
            view,
            light: true,
            stroke_first: false,
            drop: 0.0,
            shift: 0.0,
        }
    }

    /// What shares of lengths in no direction are of.
    pub fn slope(&self) -> f64 {
        self.view.0.hypot(self.view.1) / std::f64::consts::SQRT_2
    }
}

impl<'a> Style<'a> {
    /// The style of an element within one of this style.
    pub fn with(&self, props: &[Property<'a>]) -> (Self, Own<'a>) {
        let mut s = self.clone();
        let mut own = Own {
            m: Matrix::ONE,
            opacity: 1.0,
            clip: None,
            mask: None,
            filter: None,
            blend: Blend::Normal,
            gone: false,
            overflow: None,
            stop: Color::BLACK,
            flood: Color::BLACK,
            light: Color::parse("white").unwrap_or(Color::BLACK),
            by_alpha: false,
            still: false,
            strange: None,
        };
        // Other lengths may be in sizes of the letters, and other colours
        // may be that of the text.
        for (name, value) in props {
            match *name {
                "font-size" => s.font_size(value, self.size),
                "font" => s.font(value, self.size, &mut own),
                "color" => s.color = color(value, self.color).unwrap_or(self.color),
                _ => {}
            }
        }
        let (mut stop_opacity, mut flood_opacity) = (1.0, 1.0);
        for &(name, value) in props {
            if matches!(value, "inherit" | "unset") {
                match name {
                    "fill" => s.fill = self.fill,
                    "stroke" => s.stroke = self.stroke,
                    _ => {}
                }
                continue;
            }
            if let "context-fill" | "context-stroke" = value {
                let of = self.line[usize::from(value == "context-stroke")];
                match name {
                    "fill" => s.fill = of,
                    "stroke" => s.stroke = of,
                    _ => {}
                }
                continue;
            }
            let long = |base: f64| length(value, base, s.size);
            match name {
                "fill" => s.fill = spec(value).unwrap_or(s.fill),
                "stroke" => s.stroke = spec(value).unwrap_or(s.stroke),
                "fill-opacity" => s.fill_opacity = share(value).unwrap_or(s.fill_opacity),
                "stroke-opacity" => s.stroke_opacity = share(value).unwrap_or(s.stroke_opacity),
                "fill-rule" => s.even_odd = value == "evenodd",
                "clip-rule" => s.clip_even_odd = value == "evenodd",
                "stroke-width" => {
                    s.width = long(s.slope()).filter(|w| *w >= 0.0).unwrap_or(s.width);
                }
                "stroke-linecap" => {
                    s.cap = match value {
                        "round" => Cap::Round,
                        "square" => Cap::Square,
                        _ => Cap::Butt,
                    }
                }
                "stroke-linejoin" => {
                    s.join = match value {
                        "round" => Join::Round,
                        "bevel" => Join::Bevel,
                        _ => Join::Miter,
                    }
                }
                "stroke-miterlimit" => {
                    s.miter = value.parse().ok().filter(|v| *v >= 1.0).unwrap_or(s.miter);
                }
                "stroke-dasharray" => {
                    // One value that is none makes the whole list none.
                    let one = |t: &str| length(t, s.slope(), s.size).filter(|v| *v >= 0.0);
                    let list: Option<Vec<f64>> = if value == "none" {
                        Some(Vec::new())
                    } else {
                        let parts = value.split(',').flat_map(|part| {
                            let empty = part.trim().is_empty().then_some("");
                            part.split_whitespace().chain(empty)
                        });
                        parts.take(1000).map(one).collect()
                    };
                    if let Some(list) = list {
                        // An odd number of dashes is gone through twice.
                        let twice = if list.len() % 2 == 1 { 2 } else { 1 };
                        s.dash = list.repeat(twice).into();
                    }
                }
                "stroke-dashoffset" => s.dash_at = long(s.slope()).unwrap_or(0.0),
                "paint-order" => {
                    let at = |w: &str| value.find(w).unwrap_or(usize::MAX);
                    s.stroke_first = at("stroke") < at("fill");
                }
                "font-family" => s.family(value, &mut own),
                "font-weight" => s.weight(value),
                "font-style" => {
                    s.italic = value.starts_with("italic") || value.starts_with("oblique")
                }
                "text-anchor" => {
                    s.anchor = match value {
                        "middle" => 0.5,
                        "end" => 1.0,
                        _ => 0.0,
                    }
                }
                "letter-spacing" => s.tracking = long(s.size).unwrap_or(0.0),
                "word-spacing" | "textLength" | "writing-mode" | "font-variant"
                    if !matches!(value, "normal" | "0" | "lr-tb" | "horizontal-tb") =>
                {
                    own.strange = Some("the spacing or the direction of letters");
                }
                "text-decoration" | "text-decoration-line" => {
                    s.underline |= value.contains("underline");
                    s.strike |= value.contains("line-through");
                }
                "dominant-baseline" | "alignment-baseline" => {
                    // Shares of the size, measured in Liberation Sans.
                    s.drop = match value {
                        "middle" => 0.264,
                        "central" => 0.346,
                        "hanging" => 0.72,
                        "mathematical" => 0.45,
                        "text-before-edge" | "text-top" | "before-edge" | "top" => 0.905,
                        "text-after-edge" | "text-bottom" | "after-edge" | "ideographic"
                        | "bottom" => -0.212,
                        _ => 0.0,
                    }
                }
                "baseline-shift" => {
                    s.shift = self.shift
                        + match value {
                            "super" => -0.33 * self.size,
                            "sub" => 0.2 * self.size,
                            _ => -long(s.size).unwrap_or(0.0),
                        }
                }
                "visibility" => s.hidden = value != "visible",
                "marker" | "marker-start" | "marker-mid" | "marker-end" => {
                    let which = part(value).map(|p| p.0);
                    match name {
                        "marker" => s.markers = [which; 3],
                        "marker-start" => s.markers[0] = which,
                        "marker-mid" => s.markers[1] = which,
                        _ => s.markers[2] = which,
                    }
                }
                "color-interpolation-filters" => s.light = value != "sRGB",
                "white-space" => s.keep_space = value.starts_with("pre"),
                "transform" => match path::matrix(value) {
                    Some(m) => own.m = m,
                    None => own.strange = Some("a transformation that cannot be read"),
                },
                "transform-origin" | "transform-box" => {
                    own.strange = Some("the origin of a transformation");
                }
                "opacity" => own.opacity = share(value).unwrap_or(1.0),
                "clip-path" | "mask" | "filter" if value != "none" => {
                    let named = part(value);
                    if named.is_none() {
                        own.strange = Some("a filter or a cut that is written as a function");
                    }
                    let name_of = named.map(|p| p.0);
                    match name {
                        "clip-path" => own.clip = name_of,
                        "mask" => own.mask = name_of,
                        _ => own.filter = name_of,
                    }
                }
                "clip-path" => own.clip = None,
                "mask" => own.mask = None,
                "filter" => own.filter = None,
                "mix-blend-mode" => match Blend::read(value) {
                    Some(b) => own.blend = b,
                    None => own.strange = Some("a way of mixing colours"),
                },
                "display" => own.gone = value == "none",
                "overflow" => own.overflow = Some(matches!(value, "visible" | "auto")),
                "stop-color" => own.stop = color(value, s.color).unwrap_or(Color::BLACK),
                "stop-opacity" => stop_opacity = share(value).unwrap_or(1.0),
                "flood-color" => own.flood = color(value, s.color).unwrap_or(Color::BLACK),
                "lighting-color" => own.light = color(value, s.color).unwrap_or(own.light),
                "flood-opacity" => flood_opacity = share(value).unwrap_or(1.0),
                "mask-type" => own.by_alpha = value == "alpha",
                "vector-effect" => own.still = value == "non-scaling-stroke",
                _ => {}
            }
        }
        own.stop = own.stop.with_alpha(own.stop.alpha() * stop_opacity);
        own.flood = own.flood.with_alpha(own.flood.alpha() * flood_opacity);
        (s, own)
    }

    fn font_size(&mut self, value: &str, outer: f64) {
        let named = match value {
            "xx-small" => Some(9.0),
            "x-small" => Some(10.0),
            "small" => Some(13.0),
            "medium" => Some(16.0),
            "large" => Some(18.0),
            "x-large" => Some(24.0),
            "xx-large" => Some(32.0),
            "smaller" => Some(outer / 1.2),
            "larger" => Some(outer * 1.2),
            _ => length(value, outer, outer),
        };
        self.size = named.unwrap_or(self.size).clamp(0.0, 1.0e6);
    }

    fn weight(&mut self, value: &str) {
        self.bold = match value {
            "bold" | "bolder" => true,
            "normal" | "lighter" => false,
            v => v.parse::<f64>().map_or(self.bold, |v| v >= 600.0),
        };
    }

    fn family(&mut self, value: &str, own: &mut Own<'a>) {
        let first = value.split(',').next().unwrap_or_default();
        let name = first.trim().trim_matches(['"', '\'']).trim();
        let lower = name.to_ascii_lowercase();
        self.face = Face::of(match lower.as_str() {
            "serif" => "Times New Roman",
            "monospace" | "ui-monospace" => "Courier New",
            n => n,
        });
        let own_font = matches!(
            lower.as_str(),
            "" | "arial"
                | "helvetica"
                | "helvetica neue"
                | "liberation sans"
                | "sans-serif"
                | "system-ui"
                | "ui-sans-serif"
                | "arimo"
        );
        if !own_font && crate::fonts::family(&lower).is_none() {
            own.strange = Some("another font than Arial");
        }
    }

    /// The short form: style and weight, the size, and the family.
    fn font(&mut self, value: &str, outer: f64, own: &mut Own<'a>) {
        let mut rest = value.trim();
        while let Some((word, after)) = rest.split_once(char::is_whitespace) {
            let size = word.split('/').next().unwrap_or_default();
            let digit = size.starts_with(|c: char| c.is_ascii_digit() || c == '.');
            let weight = size.len() == 3 && size.ends_with("00");
            if digit && !weight {
                self.font_size(size, outer);
                self.family(after, own);
                return;
            }
            match word {
                "italic" | "oblique" => self.italic = true,
                w => self.weight(w),
            }
            rest = after.trim_start();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_and_names_are_read() {
        assert_eq!(length("50%", 30.0, 10.0), Some(15.0));
        assert_eq!(length("2em", 30.0, 10.0), Some(20.0));
        assert_eq!(length("1e1px", 30.0, 10.0), Some(10.0));
        assert_eq!(length("3furlongs", 30.0, 10.0), None);
        assert_eq!(part("url( '#a' ) red"), Some(("a", "red")));
        assert_eq!(spec("url(#a) none"), Some(Spec::Part("a", Other::None)));
    }

    #[test]
    fn styles_go_from_parent_to_child() {
        let top = Style::new((100.0, 100.0));
        let (g, own) = top.with(&[
            ("stroke-width", "0.5em"),
            ("font-size", "20"),
            ("opacity", "40%"),
            ("stroke-dasharray", "1 2, 3"),
        ]);
        assert_eq!((g.width, own.opacity), (10.0, 0.4));
        assert_eq!(&*g.dash, [1.0, 2.0, 3.0, 1.0, 2.0, 3.0]);
        let (t, own) = g.with(&[
            ("font", "italic 700 50%/1.2 Times, serif"),
            ("fill", "what"),
        ]);
        assert_eq!((t.size, t.bold, t.italic), (10.0, true, true));
        assert_eq!((own.opacity, t.fill), (1.0, Spec::Color(Color::BLACK)));
    }
}
