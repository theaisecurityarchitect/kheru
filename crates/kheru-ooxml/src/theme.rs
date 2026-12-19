//! Themes: the colours, fonts and line and fill styles a document refers to.

use crate::color::{Color, ColorBase, Rgb, SchemeColor};
use crate::drawing::{Effects, Shadow};
use crate::error::{Error, Limits, Result};
use crate::ns;
use crate::xml::{self, Element, XmlWriter};

/// The twelve colours of a theme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColorScheme {
    /// The name shown in the application.
    pub name: String,
    /// Main dark colour.
    pub dk1: Rgb,
    /// Main light colour.
    pub lt1: Rgb,
    /// Second dark colour.
    pub dk2: Rgb,
    /// Second light colour.
    pub lt2: Rgb,
    /// The six accent colours.
    pub accents: [Rgb; 6],
    /// Links.
    pub hlink: Rgb,
    /// Links that were followed.
    pub fol_hlink: Rgb,
}

impl ColorScheme {
    /// The value of a slot. Text and background follow the usual colour map
    /// (text 1 is dark 1, background 1 is light 1).
    pub fn get(&self, slot: SchemeColor) -> Rgb {
        match slot {
            SchemeColor::Dk1 | SchemeColor::Tx1 | SchemeColor::PhClr => self.dk1,
            SchemeColor::Lt1 | SchemeColor::Bg1 => self.lt1,
            SchemeColor::Dk2 | SchemeColor::Tx2 => self.dk2,
            SchemeColor::Lt2 | SchemeColor::Bg2 => self.lt2,
            SchemeColor::Accent(n) => self.accents[usize::from(n.clamp(1, 6)) - 1],
            SchemeColor::Hlink => self.hlink,
            SchemeColor::FolHlink => self.fol_hlink,
        }
    }

    /// The sRGB value of a colour under this scheme.
    pub fn resolve(&self, color: &Color) -> Rgb {
        color.resolve(|s| self.get(s))
    }
}

/// The typefaces of headings or of body text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FontSet {
    /// For Latin text.
    pub latin: String,
    /// For East Asian text; empty lets the application choose.
    pub east_asian: String,
    /// For complex scripts such as Arabic; empty lets the application choose.
    pub complex: String,
}

impl FontSet {
    /// A set with only a Latin typeface.
    pub fn latin(name: &str) -> Self {
        Self {
            latin: name.to_owned(),
            ..Self::default()
        }
    }
}

/// The fonts of a theme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontScheme {
    /// The name shown in the application.
    pub name: String,
    /// For headings.
    pub major: FontSet,
    /// For body text.
    pub minor: FontSet,
}

/// A theme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    /// The name shown in the application.
    pub name: String,
    /// The colours.
    pub colors: ColorScheme,
    /// The fonts.
    pub fonts: FontScheme,
    /// The shadow in the third effect style. `None` in a theme that was read:
    /// its effects are its own.
    pub shadow: Option<Shadow>,
}

fn write_rgb(w: &mut XmlWriter, name: &str, [r, g, b]: Rgb) {
    w.start(name);
    w.val("a:srgbClr", format_args!("{r:02X}{g:02X}{b:02X}"));
    w.end();
}

fn write_fonts(w: &mut XmlWriter, name: &str, f: &FontSet) {
    w.start(name);
    w.start("a:latin").attr("typeface", &f.latin).end();
    w.start("a:ea").attr("typeface", &f.east_asian).end();
    w.start("a:cs").attr("typeface", &f.complex).end();
    w.end();
}

/// The line, fill and effect styles every theme written here carries: three
/// plain steps each, all taking the colour of whatever uses them. The third
/// effect style, at `{effect}`, is the shadow of the theme.
const FORMAT_SCHEME: &str = concat!(
    r#"<a:fmtScheme name="Kheru">"#,
    r#"<a:fillStyleLst>"#,
    r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#,
    r#"<a:solidFill><a:schemeClr val="phClr"><a:lumMod val="110000"/></a:schemeClr></a:solidFill>"#,
    r#"<a:solidFill><a:schemeClr val="phClr"><a:lumMod val="90000"/></a:schemeClr></a:solidFill>"#,
    r#"</a:fillStyleLst>"#,
    r#"<a:lnStyleLst>"#,
    r#"<a:ln w="6350" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:prstDash val="solid"/><a:miter lim="800000"/></a:ln>"#,
    r#"<a:ln w="12700" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:prstDash val="solid"/><a:miter lim="800000"/></a:ln>"#,
    r#"<a:ln w="19050" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:prstDash val="solid"/><a:miter lim="800000"/></a:ln>"#,
    r#"</a:lnStyleLst>"#,
    r#"<a:effectStyleLst>"#,
    r#"<a:effectStyle><a:effectLst/></a:effectStyle>"#,
    r#"<a:effectStyle><a:effectLst/></a:effectStyle>"#,
    "{effect}",
    r#"</a:effectStyleLst>"#,
    r#"<a:bgFillStyleLst>"#,
    r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#,
    r#"<a:solidFill><a:schemeClr val="phClr"><a:lumMod val="95000"/></a:schemeClr></a:solidFill>"#,
    r#"<a:solidFill><a:schemeClr val="phClr"><a:lumMod val="85000"/></a:schemeClr></a:solidFill>"#,
    r#"</a:bgFillStyleLst>"#,
    r#"</a:fmtScheme>"#,
);

impl Theme {
    /// The theme as the XML of a theme part.
    pub fn to_xml(&self) -> String {
        let c = &self.colors;
        let mut w = XmlWriter::document();
        w.start("a:theme")
            .attr("xmlns:a", ns::A)
            .attr("name", &self.name);
        w.start("a:themeElements");
        w.start("a:clrScheme").attr("name", &c.name);
        write_rgb(&mut w, "a:dk1", c.dk1);
        write_rgb(&mut w, "a:lt1", c.lt1);
        write_rgb(&mut w, "a:dk2", c.dk2);
        write_rgb(&mut w, "a:lt2", c.lt2);
        for (i, a) in c.accents.iter().enumerate() {
            write_rgb(
                &mut w,
                SchemeColor::Accent(i as u8 + 1)
                    .name()
                    .replace("accent", "a:accent")
                    .as_str(),
                *a,
            );
        }
        write_rgb(&mut w, "a:hlink", c.hlink);
        write_rgb(&mut w, "a:folHlink", c.fol_hlink);
        w.end();
        w.start("a:fontScheme").attr("name", &self.fonts.name);
        write_fonts(&mut w, "a:majorFont", &self.fonts.major);
        write_fonts(&mut w, "a:minorFont", &self.fonts.minor);
        w.end();
        let mut effect = XmlWriter::new();
        effect.start("a:effectStyle");
        Effects {
            shadow: self.shadow,
            ..Effects::default()
        }
        .write(&mut effect);
        effect.end();
        w.raw(&FORMAT_SCHEME.replace("{effect}", &effect.finish()));
        w.end();
        w.start("a:objectDefaults").end();
        w.start("a:extraClrSchemeLst").end();
        w.finish()
    }

    /// Reads the colours and fonts of a theme part. Everything else in the
    /// part is left to whoever copies it.
    pub fn parse(data: &[u8], limits: &Limits) -> Result<Self> {
        let root = xml::parse(data, limits)?;
        Self::from_element(&root)
    }

    /// Reads the colours and fonts from a parsed `a:theme`.
    pub fn from_element(root: &Element) -> Result<Self> {
        let bad = |what: &str| Error::Package(format!("the theme has no {what}"));
        if !root.is(ns::A, "theme") {
            return Err(bad("a:theme root element"));
        }
        let elements = root
            .child(ns::A, "themeElements")
            .ok_or_else(|| bad("theme elements"))?;
        let clr = elements
            .child(ns::A, "clrScheme")
            .ok_or_else(|| bad("colour scheme"))?;
        let slot = |name: &str| -> Result<Rgb> {
            let c = clr
                .child(ns::A, name)
                .and_then(Color::parse_child)
                .ok_or_else(|| bad(&format!("colour {name}")))?;
            match c.base {
                ColorBase::Rgb(_) => Ok(c.resolve(|_| [0, 0, 0])),
                ColorBase::Scheme(_) => Err(bad(&format!("direct value for the colour {name}"))),
            }
        };
        let colors = ColorScheme {
            name: clr.attr("name").unwrap_or_default().to_owned(),
            dk1: slot("dk1")?,
            lt1: slot("lt1")?,
            dk2: slot("dk2")?,
            lt2: slot("lt2")?,
            accents: [
                slot("accent1")?,
                slot("accent2")?,
                slot("accent3")?,
                slot("accent4")?,
                slot("accent5")?,
                slot("accent6")?,
            ],
            hlink: slot("hlink")?,
            fol_hlink: slot("folHlink")?,
        };
        let fonts_el = elements
            .child(ns::A, "fontScheme")
            .ok_or_else(|| bad("font scheme"))?;
        let set = |name: &str| -> FontSet {
            let face = |el: Option<&Element>, tag: &str| {
                el.and_then(|e| e.child(ns::A, tag))
                    .and_then(|e| e.attr("typeface"))
                    .unwrap_or_default()
                    .to_owned()
            };
            let el = fonts_el.child(ns::A, name);
            FontSet {
                latin: face(el, "latin"),
                east_asian: face(el, "ea"),
                complex: face(el, "cs"),
            }
        };
        Ok(Self {
            name: root.attr("name").unwrap_or_default().to_owned(),
            colors,
            fonts: FontScheme {
                name: fonts_el.attr("name").unwrap_or_default().to_owned(),
                major: set("majorFont"),
                minor: set("minorFont"),
            },
            shadow: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Theme {
        Theme {
            name: "Test & <Theme>".into(),
            colors: ColorScheme {
                name: "Colours".into(),
                dk1: [0x11, 0x18, 0x27],
                lt1: [255, 255, 255],
                dk2: [0x1F, 0x2A, 0x44],
                lt2: [0xF3, 0xF4, 0xF6],
                accents: [
                    [1, 2, 3],
                    [4, 5, 6],
                    [7, 8, 9],
                    [10, 11, 12],
                    [13, 14, 15],
                    [16, 17, 18],
                ],
                hlink: [0, 0, 255],
                fol_hlink: [128, 0, 128],
            },
            fonts: FontScheme {
                name: "Fonts".into(),
                major: FontSet::latin("Georgia"),
                minor: FontSet {
                    latin: "Arial".into(),
                    east_asian: "Yu Gothic".into(),
                    complex: "Arial".into(),
                },
            },
            shadow: Some(Shadow::soft()),
        }
    }

    #[test]
    fn a_theme_is_written_and_read_back() {
        let t = sample();
        let xml = t.to_xml();
        assert!(xml.contains(r#"<a:outerShdw blurRad="152400""#), "{xml}");
        // Effects are written but not read.
        let read = Theme::parse(xml.as_bytes(), &Limits::default()).unwrap();
        assert_eq!(
            read,
            Theme {
                shadow: None,
                ..t.clone()
            }
        );
        assert_eq!(t.colors.get(SchemeColor::Accent(3)), [7, 8, 9]);
        assert_eq!(t.colors.get(SchemeColor::Bg1), [255, 255, 255]);
    }

    #[test]
    fn system_colours_are_understood() {
        let xml = t_with_sys();
        let t = Theme::parse(xml.as_bytes(), &Limits::default()).unwrap();
        assert_eq!(t.colors.dk1, [0x12, 0x34, 0x56]);
        assert_eq!(t.colors.lt1, [255, 255, 255]);
    }

    fn t_with_sys() -> String {
        sample()
            .to_xml()
            .replace(
                r#"<a:dk1><a:srgbClr val="111827"/></a:dk1>"#,
                r#"<a:dk1><a:sysClr val="windowText" lastClr="123456"/></a:dk1>"#,
            )
            .replace(
                r#"<a:lt1><a:srgbClr val="FFFFFF"/></a:lt1>"#,
                r#"<a:lt1><a:sysClr val="window"/></a:lt1>"#,
            )
    }

    #[test]
    fn an_incomplete_theme_is_an_error() {
        let xml = sample().to_xml().replace("a:accent4", "a:other");
        assert!(Theme::parse(xml.as_bytes(), &Limits::default()).is_err());
        assert!(Theme::parse(b"<a/>", &Limits::default()).is_err());
    }
}
