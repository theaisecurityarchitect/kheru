//! Colours as DrawingML writes them: a direct value or a slot of the theme,
//! with optional changes of lightness and transparency.

use crate::ns;
use crate::xml::{Element, XmlWriter};

/// Red, green and blue, 0 to 255 each.
pub type Rgb = [u8; 3];

/// A slot of the colour scheme of a theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SchemeColor {
    /// Main dark colour, usually the text.
    Dk1,
    /// Main light colour, usually the background.
    Lt1,
    /// Second dark colour.
    Dk2,
    /// Second light colour.
    Lt2,
    /// Accent 1 to 6; the number is kept in the range.
    Accent(u8),
    /// Links.
    Hlink,
    /// Links that were followed.
    FolHlink,
    /// Text 1 as the colour map of a master assigns it.
    Tx1,
    /// Text 2.
    Tx2,
    /// Background 1.
    Bg1,
    /// Background 2.
    Bg2,
    /// The colour of the style that uses the theme entry (placeholder).
    PhClr,
}

impl SchemeColor {
    /// The name in XML.
    pub fn name(self) -> &'static str {
        match self {
            Self::Dk1 => "dk1",
            Self::Lt1 => "lt1",
            Self::Dk2 => "dk2",
            Self::Lt2 => "lt2",
            Self::Accent(n) => [
                "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
            ][usize::from(n.clamp(1, 6)) - 1],
            Self::Hlink => "hlink",
            Self::FolHlink => "folHlink",
            Self::Tx1 => "tx1",
            Self::Tx2 => "tx2",
            Self::Bg1 => "bg1",
            Self::Bg2 => "bg2",
            Self::PhClr => "phClr",
        }
    }

    /// The slot with this XML name.
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "dk1" => Self::Dk1,
            "lt1" => Self::Lt1,
            "dk2" => Self::Dk2,
            "lt2" => Self::Lt2,
            "accent1" => Self::Accent(1),
            "accent2" => Self::Accent(2),
            "accent3" => Self::Accent(3),
            "accent4" => Self::Accent(4),
            "accent5" => Self::Accent(5),
            "accent6" => Self::Accent(6),
            "hlink" => Self::Hlink,
            "folHlink" => Self::FolHlink,
            "tx1" => Self::Tx1,
            "tx2" => Self::Tx2,
            "bg1" => Self::Bg1,
            "bg2" => Self::Bg2,
            "phClr" => Self::PhClr,
            _ => return None,
        })
    }
}

/// Where a colour takes its value from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColorBase {
    /// A direct sRGB value.
    Rgb(Rgb),
    /// A slot of the theme, so the colour follows the theme.
    Scheme(SchemeColor),
}

/// A colour with its modifications. Amounts are in 1000ths of a percent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color {
    /// The value before modifications.
    pub base: ColorBase,
    /// Opacity: 100 000 is opaque.
    pub alpha: Option<u32>,
    /// Luminance is multiplied by this.
    pub lum_mod: Option<u32>,
    /// This is added to the luminance.
    pub lum_off: Option<u32>,
    /// Mixed with white: 100 000 leaves the colour, 0 gives white.
    pub tint: Option<u32>,
    /// Mixed with black: 100 000 leaves the colour, 0 gives black.
    pub shade: Option<u32>,
}

const FULL: u32 = 100_000;

fn frac(v: f64) -> u32 {
    if v.is_finite() {
        (v.clamp(0.0, 1.0) * f64::from(FULL)).round() as u32
    } else {
        FULL
    }
}

impl Color {
    /// A direct colour.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::new(ColorBase::Rgb([r, g, b]))
    }

    /// A slot of the theme.
    pub const fn scheme(slot: SchemeColor) -> Self {
        Self::new(ColorBase::Scheme(slot))
    }

    /// A colour without modifications.
    pub const fn new(base: ColorBase) -> Self {
        Self {
            base,
            alpha: None,
            lum_mod: None,
            lum_off: None,
            tint: None,
            shade: None,
        }
    }

    /// With this opacity, from 0 (invisible) to 1 (opaque).
    pub fn with_alpha(mut self, opacity: f64) -> Self {
        let a = frac(opacity);
        self.alpha = (a < FULL).then_some(a);
        self
    }

    /// Lighter by this share, from 0 (unchanged) to 1 (white), keeping the hue.
    pub fn lighter(mut self, by: f64) -> Self {
        let by = frac(by);
        self.lum_mod = Some(FULL - by);
        self.lum_off = Some(by);
        self
    }

    /// Darker by this share, from 0 (unchanged) to 1 (black), keeping the hue.
    pub fn darker(mut self, by: f64) -> Self {
        self.lum_mod = Some(FULL - frac(by));
        self.lum_off = None;
        self
    }

    /// Writes the colour element, `a:srgbClr` or `a:schemeClr`.
    pub fn write(&self, w: &mut XmlWriter) {
        match self.base {
            ColorBase::Rgb([r, g, b]) => {
                w.start("a:srgbClr")
                    .attr("val", format_args!("{r:02X}{g:02X}{b:02X}"));
            }
            ColorBase::Scheme(s) => {
                w.start("a:schemeClr").attr("val", s.name());
            }
        }
        for (name, v) in [
            ("a:tint", self.tint),
            ("a:shade", self.shade),
            ("a:lumMod", self.lum_mod),
            ("a:lumOff", self.lum_off),
            ("a:alpha", self.alpha),
        ] {
            if let Some(v) = v {
                w.val(name, v.min(FULL));
            }
        }
        w.end();
    }

    /// Writes `<a:solidFill>` with this colour.
    pub fn write_solid(&self, w: &mut XmlWriter) {
        w.start("a:solidFill");
        self.write(w);
        w.end();
    }

    /// Reads a colour element such as `a:srgbClr`, `a:schemeClr`, `a:sysClr`
    /// or `a:prstClr`. Unknown kinds and unknown preset names give `None`.
    pub fn parse(el: &Element) -> Option<Self> {
        if &*el.ns != ns::A {
            return None;
        }
        let base = match el.local() {
            "srgbClr" => ColorBase::Rgb(parse_hex(el.attr("val")?)?),
            "schemeClr" => ColorBase::Scheme(SchemeColor::from_name(el.attr("val")?)?),
            "sysClr" => ColorBase::Rgb(match el.attr("lastClr").and_then(parse_hex) {
                Some(c) => c,
                None => match el.attr("val")? {
                    "window" => [255, 255, 255],
                    _ => [0, 0, 0],
                },
            }),
            "prstClr" => ColorBase::Rgb(match el.attr("val")? {
                "black" => [0, 0, 0],
                "white" => [255, 255, 255],
                "red" => [255, 0, 0],
                "green" => [0, 128, 0],
                "blue" => [0, 0, 255],
                "yellow" => [255, 255, 0],
                "gray" | "grey" => [128, 128, 128],
                _ => return None,
            }),
            _ => return None,
        };
        let mut c = Self::new(base);
        for m in el.elements() {
            let v = m
                .attr("val")
                .and_then(|v| v.parse::<u32>().ok())
                .map(|v| v.min(FULL));
            match m.local() {
                "alpha" => c.alpha = v,
                "lumMod" => c.lum_mod = v,
                "lumOff" => c.lum_off = v,
                "tint" => c.tint = v,
                "shade" => c.shade = v,
                _ => {}
            }
        }
        Some(c)
    }

    /// The first colour among the children of `el`, as in `a:solidFill`.
    pub fn parse_child(el: &Element) -> Option<Self> {
        el.elements().find_map(Self::parse)
    }

    /// The sRGB value once modifications are applied. `lookup` gives the
    /// value of a theme slot.
    pub fn resolve(&self, lookup: impl Fn(SchemeColor) -> Rgb) -> Rgb {
        let mut rgb = match self.base {
            ColorBase::Rgb(c) => c,
            ColorBase::Scheme(s) => lookup(s),
        };
        if let Some(t) = self.tint {
            let t = f64::from(t.min(FULL)) / f64::from(FULL);
            rgb = rgb.map(|c| (f64::from(c) * t + 255.0 * (1.0 - t)).round() as u8);
        }
        if let Some(s) = self.shade {
            let s = f64::from(s.min(FULL)) / f64::from(FULL);
            rgb = rgb.map(|c| (f64::from(c) * s).round() as u8);
        }
        if self.lum_mod.is_some() || self.lum_off.is_some() {
            let (h, s, l) = rgb_to_hsl(rgb);
            let l = l * f64::from(self.lum_mod.unwrap_or(FULL)) / f64::from(FULL)
                + f64::from(self.lum_off.unwrap_or(0)) / f64::from(FULL);
            rgb = hsl_to_rgb(h, s, l.clamp(0.0, 1.0));
        }
        rgb
    }
}

/// Parses `RRGGBB`.
pub fn parse_hex(s: &str) -> Option<Rgb> {
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    let b = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    Some([b(0)?, b(2)?, b(4)?])
}

fn rgb_to_hsl([r, g, b]: Rgb) -> (f64, f64, f64) {
    let (r, g, b) = (
        f64::from(r) / 255.0,
        f64::from(g) / 255.0,
        f64::from(b) / 255.0,
    );
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d < 1e-9 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s.clamp(0.0, 1.0), l)
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> Rgb {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r, g, b].map(|v| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8)
}

/// The relative luminance of a colour as WCAG defines it, 0 to 1.
pub fn luminance(rgb: Rgb) -> f64 {
    let lin = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(rgb[0]) + 0.7152 * lin(rgb[1]) + 0.0722 * lin(rgb[2])
}

/// The contrast ratio of two colours as WCAG defines it, 1 to 21.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Limits;
    use crate::xml::parse;

    fn xml_of(c: Color) -> String {
        let mut w = XmlWriter::new();
        c.write(&mut w);
        w.finish()
    }

    #[test]
    fn colours_are_written_and_read_back() {
        let c = Color::rgb(0x1A, 0x2B, 0x3C).with_alpha(0.5);
        let xml = xml_of(c);
        assert_eq!(
            xml,
            r#"<a:srgbClr val="1A2B3C"><a:alpha val="50000"/></a:srgbClr>"#
        );
        let wrapped = format!(r#"<a:solidFill xmlns:a="{}">{xml}</a:solidFill>"#, ns::A);
        let el = parse(wrapped.as_bytes(), &Limits::default()).unwrap();
        assert_eq!(Color::parse_child(&el), Some(c));

        let s = Color::scheme(SchemeColor::Accent(2)).lighter(0.4);
        assert_eq!(
            xml_of(s),
            r#"<a:schemeClr val="accent2"><a:lumMod val="60000"/><a:lumOff val="40000"/></a:schemeClr>"#
        );
    }

    #[test]
    fn resolving_applies_modifications() {
        let look = |_| [0x44, 0x72, 0xC4];
        assert_eq!(
            Color::scheme(SchemeColor::Accent(1)).resolve(look),
            [0x44, 0x72, 0xC4]
        );
        assert_eq!(
            Color::rgb(0, 0, 0).lighter(1.0).resolve(look),
            [255, 255, 255]
        );
        assert_eq!(
            Color::rgb(200, 100, 50).darker(1.0).resolve(look),
            [0, 0, 0]
        );
        let half = Color::rgb(0, 0, 0).lighter(0.5).resolve(look);
        assert!(half[0] == half[1] && half[1] == half[2] && (126..=129).contains(&half[0]));
        // A hue survives a round trip through HSL.
        for c in [
            [255, 0, 0],
            [0, 255, 0],
            [0, 0, 255],
            [12, 200, 99],
            [250, 250, 1],
        ] {
            let (h, s, l) = rgb_to_hsl(c);
            assert_eq!(hsl_to_rgb(h, s, l), c);
        }
    }

    #[test]
    fn contrast_is_the_wcag_ratio() {
        assert!((contrast([0, 0, 0], [255, 255, 255]) - 21.0).abs() < 1e-9);
        assert!((contrast([255, 255, 255], [255, 255, 255]) - 1.0).abs() < 1e-9);
        assert!((contrast([0x76, 0x76, 0x76], [255, 255, 255]) - 4.54).abs() < 0.02);
    }

    #[test]
    fn bad_colour_values_give_none() {
        assert_eq!(parse_hex("12345"), None);
        assert_eq!(parse_hex("12345G"), None);
        assert_eq!(parse_hex("äää"), None);
    }
}
