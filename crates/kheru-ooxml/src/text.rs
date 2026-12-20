//! DrawingML text: bodies, paragraphs and runs, as used in shapes, tables
//! and charts.

use crate::color::Color;
use crate::drawing::{Fill, Line};
use crate::units::Emu;
use crate::xml::XmlWriter;

/// A hyperlink on a run.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Hyperlink {
    /// The relationship to the target; empty if only an action is given.
    pub rel_id: String,
    /// An action such as `ppaction://hlinksldjump`.
    pub action: Option<String>,
    /// Text shown while the pointer rests on the link.
    pub tooltip: Option<String>,
}

/// Character properties. Whatever is `None` is inherited.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RunProps {
    /// The size in 100ths of a point.
    pub size: Option<i32>,
    /// Bold.
    pub bold: Option<bool>,
    /// Italic.
    pub italic: Option<bool>,
    /// Underline: `sng`, `dbl`, `heavy`, `dotted`, `dash`, `wavy` or `none`.
    pub underline: Option<&'static str>,
    /// Strike-through: `sngStrike`, `dblStrike` or `noStrike`.
    pub strike: Option<&'static str>,
    /// Raised or lowered, in 1000ths of a percent of the size; 30 000 is superscript.
    pub baseline: Option<i32>,
    /// Capitals: `small`, `all` or `none`.
    pub caps: Option<&'static str>,
    /// Extra space between characters in 100ths of a point.
    pub spacing: Option<i32>,
    /// The language as a tag such as `en-US`.
    pub lang: Option<String>,
    /// The fill of the glyphs, usually one colour.
    pub fill: Option<Fill>,
    /// An outline around the glyphs.
    pub outline: Option<Line>,
    /// A background colour behind the text.
    pub highlight: Option<Color>,
    /// The typeface for Latin text; `+mj-lt` and `+mn-lt` name the theme fonts.
    pub latin: Option<String>,
    /// The typeface for East Asian text.
    pub east_asian: Option<String>,
    /// The typeface for complex scripts.
    pub complex: Option<String>,
    /// A link.
    pub link: Option<Hyperlink>,
    /// Whether the spelling check skips the run.
    pub no_proof: bool,
}

impl RunProps {
    /// Properties with only a colour.
    pub fn colored(color: Color) -> Self {
        Self {
            fill: Some(Fill::Solid(color)),
            ..Self::default()
        }
    }

    /// Whether nothing is set.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Writes the properties under the given element name: `a:rPr`,
    /// `a:defRPr` or `a:endParaRPr`.
    pub fn write(&self, w: &mut XmlWriter, tag: &str) {
        w.start(tag);
        if let Some(lang) = self.lang.as_deref().filter(|l| is_lang(l)) {
            w.attr("lang", lang);
        }
        if let Some(size) = self.size {
            w.attr("sz", size.clamp(100, 400_000));
        }
        if let Some(b) = self.bold {
            w.attr("b", u8::from(b));
        }
        if let Some(i) = self.italic {
            w.attr("i", u8::from(i));
        }
        w.attr_opt("u", self.underline);
        w.attr_opt("strike", self.strike);
        w.attr_opt("cap", self.caps);
        if let Some(s) = self.spacing {
            w.attr("spc", s.clamp(-400_000, 400_000));
        }
        if let Some(b) = self.baseline {
            w.attr("baseline", b.clamp(-1_000_000, 1_000_000));
        }
        if self.no_proof {
            w.attr("noProof", 1);
        }
        if let Some(l) = &self.outline {
            l.write(w, "a:ln");
        }
        match &self.fill {
            // Text cannot carry a picture fill here.
            Some(Fill::Picture(_)) | None => {}
            Some(f) => f.write(w),
        }
        if let Some(h) = &self.highlight {
            w.start("a:highlight");
            h.write(w);
            w.end();
        }
        for (name, face) in [
            ("a:latin", &self.latin),
            ("a:ea", &self.east_asian),
            ("a:cs", &self.complex),
        ] {
            if let Some(f) = face {
                w.start(name).attr("typeface", f).end();
            }
        }
        if let Some(link) = &self.link {
            w.start("a:hlinkClick").attr("r:id", &link.rel_id);
            w.attr_opt("action", link.action.as_deref());
            w.attr_opt("tooltip", link.tooltip.as_deref());
            w.end();
        }
        w.end();
    }
}

/// Whether `s` looks like a language tag such as `de`, `en-US` or `zh-Hans-CN`.
pub fn is_lang(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 35
        && s.split('-')
            .all(|p| (1..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// The marker before a paragraph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bullet {
    /// None, even if the level would have one.
    None,
    /// A character.
    Char(String),
    /// Numbering by a scheme such as `arabicPeriod`, `alphaLcParenR` or
    /// `romanUcPeriod`, starting at a number.
    Number(&'static str, u32),
    /// A picture: the relationship to it.
    Picture(String),
}

/// Space between lines or paragraphs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spacing {
    /// In 1000ths of a percent of the line height.
    Percent(u32),
    /// In 100ths of a point.
    Points(u32),
}

impl Spacing {
    fn write(self, w: &mut XmlWriter, tag: &str) {
        w.start(tag);
        match self {
            Self::Percent(p) => w.val("a:spcPct", p.min(13_200_000)),
            Self::Points(p) => w.val("a:spcPts", p.min(158_400)),
        };
        w.end();
    }
}

/// Paragraph properties. Whatever is `None` is inherited.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParaProps {
    /// The alignment: `l`, `ctr`, `r`, `just` or `dist`.
    pub align: Option<&'static str>,
    /// The list level, 0 to 8.
    pub level: Option<u8>,
    /// The left margin.
    pub margin_left: Option<Emu>,
    /// The indent of the first line relative to the margin; negative hangs.
    pub indent: Option<Emu>,
    /// Right-to-left.
    pub rtl: Option<bool>,
    /// The space between lines.
    pub line_spacing: Option<Spacing>,
    /// The space above.
    pub space_before: Option<Spacing>,
    /// The space below.
    pub space_after: Option<Spacing>,
    /// The colour of the marker.
    pub bullet_color: Option<Color>,
    /// The size of the marker in 1000ths of a percent of the text.
    pub bullet_size: Option<u32>,
    /// The typeface of the marker.
    pub bullet_font: Option<String>,
    /// The marker.
    pub bullet: Option<Bullet>,
    /// The default character properties, used in list styles.
    pub default_run: Option<RunProps>,
}

impl ParaProps {
    /// Whether nothing is set.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Writes the properties under the given element name: `a:pPr`, or
    /// `a:lvl1pPr` and so on in a list style.
    pub fn write(&self, w: &mut XmlWriter, tag: &str) {
        const MARGIN: i64 = 51_206_400;
        w.start(tag);
        if let Some(m) = self.margin_left {
            w.attr("marL", m.0.clamp(0, MARGIN));
        }
        if let Some(l) = self.level.filter(|_| tag == "a:pPr") {
            w.attr("lvl", l.min(8));
        }
        if let Some(i) = self.indent {
            w.attr("indent", i.0.clamp(-MARGIN, MARGIN));
        }
        w.attr_opt("algn", self.align);
        if let Some(r) = self.rtl {
            w.attr("rtl", u8::from(r));
        }
        if let Some(s) = self.line_spacing {
            s.write(w, "a:lnSpc");
        }
        if let Some(s) = self.space_before {
            s.write(w, "a:spcBef");
        }
        if let Some(s) = self.space_after {
            s.write(w, "a:spcAft");
        }
        if let Some(c) = &self.bullet_color {
            w.start("a:buClr");
            c.write(w);
            w.end();
        }
        if let Some(s) = self.bullet_size {
            w.val("a:buSzPct", s.clamp(25_000, 400_000));
        }
        if let Some(f) = &self.bullet_font {
            w.start("a:buFont").attr("typeface", f).end();
        }
        match &self.bullet {
            None => {}
            Some(Bullet::None) => {
                w.start("a:buNone").end();
            }
            Some(Bullet::Char(c)) => {
                w.start("a:buChar").attr("char", c).end();
            }
            Some(Bullet::Number(scheme, start)) => {
                w.start("a:buAutoNum").attr("type", scheme);
                if *start != 1 {
                    w.attr("startAt", (*start).clamp(1, 32_767));
                }
                w.end();
            }
            Some(Bullet::Picture(rel_id)) => {
                w.start("a:buBlip");
                w.start("a:blip").attr("r:embed", rel_id).end();
                w.end();
            }
        }
        if let Some(r) = &self.default_run {
            r.write(w, "a:defRPr");
        }
        w.end();
    }
}

/// A piece of a paragraph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Run {
    /// Text with its properties.
    Text(RunProps, String),
    /// A line break inside the paragraph.
    Break,
    /// A field the application fills in, such as the slide number: the kind
    /// (`slidenum`, `datetime1`, ...), properties and the text shown until
    /// the field is updated.
    Field(&'static str, RunProps, String),
    /// A formula, written already: an `a14:m` element. The shape has to
    /// stand in a choice that requires `a14`.
    Math(String),
}

/// A paragraph.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Paragraph {
    /// The paragraph properties.
    pub props: ParaProps,
    /// The content.
    pub runs: Vec<Run>,
    /// Properties of the paragraph mark; they set the size of an empty paragraph.
    pub end: Option<RunProps>,
}

impl Paragraph {
    /// A paragraph of plain text.
    pub fn plain(text: &str) -> Self {
        Self {
            runs: vec![Run::Text(RunProps::default(), text.to_owned())],
            ..Self::default()
        }
    }

    /// Writes `a:p`.
    pub fn write(&self, w: &mut XmlWriter) {
        w.start("a:p");
        if !self.props.is_empty() {
            self.props.write(w, "a:pPr");
        }
        for (i, run) in self.runs.iter().enumerate() {
            match run {
                Run::Text(props, text) => {
                    w.start("a:r");
                    if !props.is_empty() {
                        props.write(w, "a:rPr");
                    }
                    w.text_elem("a:t", text);
                    w.end();
                }
                Run::Math(xml) => {
                    w.raw(xml);
                }
                Run::Break => {
                    w.start("a:br").end();
                }
                Run::Field(kind, props, text) => {
                    // The identifier only has to be unique in its paragraph.
                    w.start("a:fld")
                        .attr(
                            "id",
                            format_args!("{{B6F15528-21DE-4FAA-801E-{:012X}}}", i + 1),
                        )
                        .attr("type", kind);
                    if !props.is_empty() {
                        props.write(w, "a:rPr");
                    }
                    w.text_elem("a:t", text);
                    w.end();
                }
            }
        }
        if let Some(end) = &self.end {
            end.write(w, "a:endParaRPr");
        }
        w.end();
    }
}

/// How text that does not fit is treated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Autofit {
    /// The text may overflow.
    None,
    /// The application shrinks the text: font scale and reduction of line
    /// spacing in 1000ths of a percent, as last computed.
    Shrink(u32, u32),
    /// The shape grows with the text.
    Grow,
}

/// Properties of a text body. Whatever is `None` is inherited.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BodyProps {
    /// The space inside the shape: left, top, right, bottom.
    pub insets: Option<[Emu; 4]>,
    /// The vertical position: `t`, `ctr` or `b`.
    pub anchor: Option<&'static str>,
    /// Whether lines wrap at the edge of the shape.
    pub wrap: Option<bool>,
    /// What happens when the text does not fit.
    pub autofit: Option<Autofit>,
    /// The number of columns and the space between them.
    pub columns: Option<(u8, Emu)>,
    /// The direction of the lines: `horz`, `vert`, `vert270`, `eaVert` or `wordArtVert`.
    pub vertical: Option<&'static str>,
    /// Whether columns run right to left.
    pub rtl_columns: bool,
    /// How far the text is turned inside its shape, clockwise in 60 000ths
    /// of a degree.
    pub turn: i32,
    /// How the letters stand in space.
    pub space: Option<crate::space::Space>,
}

impl BodyProps {
    /// Writes `a:bodyPr`.
    pub fn write(&self, w: &mut XmlWriter) {
        w.start("a:bodyPr");
        if self.turn != 0 {
            w.attr("rot", self.turn);
        }
        w.attr_opt("vert", self.vertical);
        if let Some(wrap) = self.wrap {
            w.attr("wrap", if wrap { "square" } else { "none" });
        }
        if let Some([l, t, r, b]) = self.insets {
            let c = |v: Emu| v.0.clamp(0, Emu::MAX);
            w.attr("lIns", c(l))
                .attr("tIns", c(t))
                .attr("rIns", c(r))
                .attr("bIns", c(b));
        }
        if let Some((n, gap)) = self.columns {
            w.attr("numCol", n.clamp(1, 16))
                .attr("spcCol", gap.0.clamp(0, Emu::MAX));
        }
        if self.rtl_columns {
            w.attr("rtlCol", 1);
        }
        w.attr_opt("anchor", self.anchor);
        match self.autofit {
            None => {}
            Some(Autofit::None) => {
                w.start("a:noAutofit").end();
            }
            Some(Autofit::Shrink(scale, reduction)) => {
                w.start("a:normAutofit");
                if scale < 100_000 {
                    w.attr("fontScale", scale.clamp(1_000, 100_000));
                }
                if reduction > 0 {
                    w.attr("lnSpcReduction", reduction.min(13_200_000));
                }
                w.end();
            }
            Some(Autofit::Grow) => {
                w.start("a:spAutoFit").end();
            }
        }
        if let Some(space) = &self.space {
            space.write(w);
        }
        w.end();
    }
}

/// The text of a shape.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TextBody {
    /// The properties of the body.
    pub props: BodyProps,
    /// Defaults per list level, written as `a:lstStyle`. Level 1 comes first.
    pub list_style: Vec<ParaProps>,
    /// The paragraphs. An empty body is written with one empty paragraph,
    /// as the format demands.
    pub paragraphs: Vec<Paragraph>,
}

/// Writes list levels as `a:lvl1pPr` and so on, at most nine.
pub fn write_levels(w: &mut XmlWriter, levels: &[ParaProps]) {
    const NAMES: [&str; 9] = [
        "a:lvl1pPr",
        "a:lvl2pPr",
        "a:lvl3pPr",
        "a:lvl4pPr",
        "a:lvl5pPr",
        "a:lvl6pPr",
        "a:lvl7pPr",
        "a:lvl8pPr",
        "a:lvl9pPr",
    ];
    for (name, level) in NAMES.iter().zip(levels) {
        level.write(w, name);
    }
}

impl TextBody {
    /// A body of plain paragraphs.
    pub fn plain(lines: &[&str]) -> Self {
        Self {
            paragraphs: lines.iter().map(|l| Paragraph::plain(l)).collect(),
            ..Self::default()
        }
    }

    /// Writes the body under the given element name: `p:txBody`, `a:txBody`,
    /// `c:rich` or `c:txPr`.
    pub fn write(&self, w: &mut XmlWriter, tag: &str) {
        w.start(tag);
        self.props.write(w);
        w.start("a:lstStyle");
        write_levels(w, &self.list_style);
        w.end();
        if self.paragraphs.is_empty() {
            w.start("a:p").end();
        }
        for p in &self.paragraphs {
            p.write(w);
        }
        w.end();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::SchemeColor;

    #[test]
    fn a_body_is_written_in_schema_order() {
        let body = TextBody {
            props: BodyProps {
                insets: Some([Emu(1), Emu(2), Emu(3), Emu(4)]),
                anchor: Some("ctr"),
                wrap: Some(true),
                autofit: Some(Autofit::Shrink(90_000, 10_000)),
                ..BodyProps::default()
            },
            list_style: Vec::new(),
            paragraphs: vec![Paragraph {
                props: ParaProps {
                    align: Some("ctr"),
                    level: Some(1),
                    bullet: Some(Bullet::Char("•".into())),
                    space_before: Some(Spacing::Points(600)),
                    ..ParaProps::default()
                },
                runs: vec![
                    Run::Text(
                        RunProps {
                            size: Some(1800),
                            bold: Some(true),
                            fill: Some(Fill::Solid(Color::scheme(SchemeColor::Tx1))),
                            latin: Some("+mj-lt".into()),
                            ..RunProps::default()
                        },
                        "A & B".into(),
                    ),
                    Run::Break,
                    Run::Field("slidenum", RunProps::default(), "1".into()),
                ],
                end: Some(RunProps::default()),
            }],
        };
        let mut w = XmlWriter::new();
        body.write(&mut w, "p:txBody");
        assert_eq!(
            w.finish(),
            concat!(
                r#"<p:txBody><a:bodyPr wrap="square" lIns="1" tIns="2" rIns="3" bIns="4" anchor="ctr">"#,
                r#"<a:normAutofit fontScale="90000" lnSpcReduction="10000"/></a:bodyPr><a:lstStyle/>"#,
                r#"<a:p><a:pPr lvl="1" algn="ctr"><a:spcBef><a:spcPts val="600"/></a:spcBef><a:buChar char="•"/></a:pPr>"#,
                r#"<a:r><a:rPr sz="1800" b="1"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mj-lt"/></a:rPr><a:t>A &amp; B</a:t></a:r>"#,
                r#"<a:br/><a:fld id="{B6F15528-21DE-4FAA-801E-000000000003}" type="slidenum"><a:t>1</a:t></a:fld>"#,
                r#"<a:endParaRPr/></a:p></p:txBody>"#
            )
        );
    }

    #[test]
    fn an_empty_body_still_has_a_paragraph() {
        let mut w = XmlWriter::new();
        TextBody::default().write(&mut w, "a:txBody");
        assert_eq!(
            w.finish(),
            "<a:txBody><a:bodyPr/><a:lstStyle/><a:p/></a:txBody>"
        );
    }

    #[test]
    fn language_tags_are_checked() {
        assert!(is_lang("de"));
        assert!(is_lang("en-US"));
        assert!(is_lang("zh-Hans-CN"));
        assert!(!is_lang(""));
        assert!(!is_lang("en_US"));
        assert!(!is_lang("x\" onload=\""));
    }
}
