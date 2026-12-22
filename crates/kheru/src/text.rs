//! Text as it is laid out: every run with its full style, so that it can be
//! measured, checked and drawn; and the way back to DrawingML, where only
//! what differs from the placeholder's own style is written.

use kheru_ooxml::color::Color;
use kheru_ooxml::drawing::Fill;
use kheru_ooxml::text as dml;
use kheru_ooxml::units::Emu;

use crate::metrics::{SANS, Table};
use crate::model::{Align, Fit, VAlign};

/// The font of program code, unless the theme names one. It comes with
/// Office on every system.
pub const CODE_FONT: &str = "Consolas";

/// What stands in the file where an icon is laid over the text.
pub(crate) const GAP_SIGN: char = '\u{B7}';

/// Which font a run uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FontRef {
    /// The heading font of the theme.
    Heading,
    /// The body font of the theme.
    Body,
    /// A font by name.
    Named(String),
}

impl FontRef {
    /// From the word in JSON.
    pub fn from_name(name: &str) -> Self {
        match name.trim().to_lowercase().as_str() {
            "heading" => Self::Heading,
            "body" => Self::Body,
            _ => Self::Named(name.trim().to_owned()),
        }
    }

    /// The typeface as DrawingML names it.
    pub fn typeface(&self) -> &str {
        match self {
            Self::Heading => "+mj-lt",
            Self::Body => "+mn-lt",
            Self::Named(n) => n,
        }
    }
}

/// The complete style of a run of text.
#[derive(Debug, Clone, PartialEq)]
pub struct CharStyle {
    /// The font.
    pub font: FontRef,
    /// The size in points.
    pub size: f64,
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// The colour.
    pub color: Color,
    /// Whether the author chose the colour.
    pub chosen: bool,
    /// The colour of the outline a template gives its letters, if any.
    pub outline: Option<Color>,
    /// Underlined.
    pub underline: bool,
    /// Struck through.
    pub strike: bool,
    /// All capitals.
    pub upper: bool,
    /// Small capitals.
    pub smallcaps: bool,
    /// Extra space between characters in points.
    pub tracking: f64,
    /// Raised (positive) or lowered, in 1000ths of a percent.
    pub baseline: i32,
    /// A background colour.
    pub highlight: Option<Color>,
    /// The language.
    pub lang: Option<String>,
}

/// The marker of a paragraph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Marker {
    /// None.
    None,
    /// A character.
    Char(String),
    /// A number by a DrawingML scheme, starting at a value.
    Number(&'static str, u32),
    /// A picture, as an index into the scene's media.
    Picture(usize),
}

/// The complete style of a paragraph.
#[derive(Debug, Clone, PartialEq)]
pub struct ParaStyle {
    /// The alignment.
    pub align: Align,
    /// The left margin in points.
    pub margin: f64,
    /// The indent of the first line relative to the margin; negative hangs.
    pub indent: f64,
    /// The marker.
    pub marker: Marker,
    /// The colour of the marker; the text colour if none.
    pub marker_color: Option<Color>,
    /// The space above in points.
    pub before: f64,
    /// The space below in points.
    pub after: f64,
    /// The line spacing as a factor of single spacing.
    pub leading: f64,
    /// Whether that spacing is written in points, so that every program
    /// puts the lines in the same places, whatever its font measures say.
    pub exact: bool,
    /// Right-to-left.
    pub rtl: bool,
}

/// What one list level of a placeholder gives its text.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelStyle {
    /// The character style.
    pub chars: CharStyle,
    /// The paragraph style.
    pub para: ParaStyle,
}

/// Where a link leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkTarget {
    /// An address outside the presentation.
    Url(String),
    /// A slide, counting from 0.
    Slide(usize),
    /// A relative jump: `nextslide`, `previousslide`, `firstslide`, `lastslide`.
    Jump(&'static str),
}

/// What a run is.
#[derive(Debug, Clone, PartialEq)]
pub enum RunKind {
    /// Text.
    Text,
    /// A line break.
    Break,
    /// The slide number.
    SlideNumber,
    /// The date of the day the slides are shown, as the kind of field a
    /// file has for it. The text of the run is the date it showed last.
    Date(&'static str),
    /// A formula. The text of the run is what it says in plain characters.
    Math(std::sync::Arc<crate::math::Formula>),
    /// A gap an icon is laid over.
    Icon(Box<crate::inline::InlineIcon>),
}

/// A run of text.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// What the run is.
    pub kind: RunKind,
    /// The text.
    pub text: String,
    /// The style.
    pub style: CharStyle,
    /// A link, with an optional tooltip.
    pub link: Option<(LinkTarget, Option<String>)>,
}

/// A paragraph.
#[derive(Debug, Clone, PartialEq)]
pub struct Para {
    /// The list level, 0 for the top.
    pub level: u8,
    /// How deep the paragraph lies below a list item, however that is
    /// written: more than 0 means it belongs to the item before it.
    pub depth: u8,
    /// The style.
    pub style: ParaStyle,
    /// The runs.
    pub runs: Vec<Run>,
    /// What the placeholder gives this level; only differences are written.
    pub base: LevelStyle,
}

impl Para {
    /// The largest size in the paragraph.
    pub fn largest(&self) -> f64 {
        let sizes = self.runs.iter().map(|r| r.style.size);
        sizes.max_by(f64::total_cmp).unwrap_or(self.base.chars.size)
    }
}

/// The text of a shape.
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    /// The paragraphs.
    pub paras: Vec<Para>,
    /// The space inside the shape: left, top, right, bottom, in points.
    pub insets: [f64; 4],
    /// What the placeholder gives as insets, if the text sits in one.
    pub base_insets: Option<[f64; 4]>,
    /// The vertical position.
    pub anchor: VAlign,
    /// What the placeholder gives as vertical position.
    pub base_anchor: Option<VAlign>,
    /// What happens when the text does not fit.
    pub fit: Fit,
    /// The number of columns.
    pub columns: u8,
    /// Whether lines wrap at the edge.
    pub wrap: bool,
}

impl Text {
    /// Text without paragraphs, with the usual insets of a text box.
    pub fn empty() -> Self {
        Self {
            paras: Vec::new(),
            insets: [7.2, 3.6, 7.2, 3.6],
            base_insets: None,
            anchor: VAlign::Top,
            base_anchor: None,
            fit: Fit::Shrink,
            columns: 1,
            wrap: true,
        }
    }

    /// Whether there is a formula in the text.
    pub fn has_math(&self) -> bool {
        self.paras
            .iter()
            .flat_map(|p| &p.runs)
            .any(|r| matches!(r.kind, RunKind::Math(_)))
    }

    /// Whether there is no visible text.
    pub fn is_blank(&self) -> bool {
        // A line end shows nothing; a slide number does.
        self.paras.iter().all(|p| {
            p.runs.iter().all(|r| match r.kind {
                RunKind::Text => r.text.trim().is_empty(),
                RunKind::Break => true,
                RunKind::SlideNumber | RunKind::Date(_) | RunKind::Math(_) | RunKind::Icon(_) => {
                    false
                }
            })
        })
    }

    /// All text as one string, paragraphs separated by line ends.
    pub fn plain(&self) -> String {
        self.paras
            .iter()
            .map(|p| p.runs.iter().map(|r| r.text.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Multiplies all sizes and spacings by a factor.
    pub fn scale(&mut self, factor: f64) {
        for p in &mut self.paras {
            p.style.before *= factor;
            p.style.after *= factor;
            for r in &mut p.runs {
                r.style.size = (r.style.size * factor * 2.0).round() / 2.0;
            }
        }
    }

    /// The smallest font size used.
    pub fn smallest(&self) -> Option<f64> {
        self.paras
            .iter()
            .flat_map(|p| &p.runs)
            .filter(|r| !r.text.trim().is_empty())
            .map(|r| r.style.size)
            .min_by(f64::total_cmp)
    }
}

/// The fonts of the theme, by name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fonts {
    /// The heading font.
    pub heading: String,
    /// The body font.
    pub body: String,
}

impl Fonts {
    /// The family a run is set in.
    pub fn family<'a>(&'a self, font: &'a FontRef) -> &'a str {
        match font {
            FontRef::Heading => &self.heading,
            FontRef::Body => &self.body,
            FontRef::Named(n) => n,
        }
    }
}

/// How a font family is measured: with which table, how much wider or
/// narrower it runs, and whether all characters have one width.
struct Measure {
    table: &'static Table,
    factor: f64,
    mono: Option<f64>,
    exact: bool,
}

/// Families whose widths are known, and those estimated from Arial's by a
/// factor. Everything else is measured as Arial.
fn measure_of(family: &str) -> Measure {
    let name = family.trim();
    let exact = |factor: f64| Measure {
        table: &SANS,
        factor,
        mono: None,
        exact: true,
    };
    let near = |factor: f64| Measure {
        table: &SANS,
        factor,
        mono: None,
        exact: false,
    };
    let mono = |width: f64| Measure {
        table: &SANS,
        factor: 1.0,
        mono: Some(width),
        exact: true,
    };
    // Compared without making a lower-case copy: this runs for every
    // character that is measured.
    let is = |names: &[&str]| names.iter().any(|n| name.eq_ignore_ascii_case(n));
    if is(&[
        "arial",
        "helvetica",
        "liberation sans",
        "arimo",
        "helvetica neue",
    ]) {
        exact(1.0)
    } else if is(&["calibri", "carlito"]) {
        near(0.90)
    } else if is(&[
        "aptos",
        "segoe ui",
        "inter",
        "roboto",
        "open sans",
        "source sans pro",
    ]) {
        near(0.98)
    } else if is(&["georgia", "gelasio"]) {
        near(1.04)
    } else if is(&["times new roman", "times", "liberation serif", "tinos"]) {
        near(0.90)
    } else if is(&["cambria", "caladea", "garamond", "palatino"]) {
        near(0.95)
    } else if is(&["verdana"]) {
        near(1.16)
    } else if is(&[
        "courier new",
        "courier",
        "consolas",
        "menlo",
        "monaco",
        "cousine",
        "liberation mono",
    ]) {
        mono(0.6)
    } else {
        near(1.0)
    }
}

/// Whether the widths of these characters in a font family are known rather
/// than estimated.
pub fn is_measured_exactly(family: &str, text: &str) -> bool {
    let m = measure_of(family);
    let known = |c: char| c.is_whitespace() || table_width(m.table, false, c).is_some();
    m.exact && text.chars().all(known)
}

fn table_width(table: &Table, bold: bool, c: char) -> Option<f64> {
    let cp = c as u32;
    for (first, regular, heavy) in table.ranges {
        if cp >= *first && ((cp - first) as usize) < regular.len() {
            let w = if bold { heavy } else { regular }[(cp - first) as usize];
            return (w > 0).then(|| f64::from(w) / 1000.0);
        }
    }
    None
}

/// The width of a character in units of the font size.
pub fn char_width(family: &str, bold: bool, c: char) -> f64 {
    let m = measure_of(family);
    let cp = c as u32;
    // Marks that combine with the character before them take no room.
    if matches!(cp, 0x300..=0x36F | 0x200B..=0x200F | 0xFE00..=0xFE0F | 0x202A..=0x202E) {
        return 0.0;
    }
    // East Asian characters fill a square.
    if matches!(cp, 0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x1F300..=0x1FAFF | 0x20000..=0x3FFFD)
    {
        return 1.0;
    }
    if let Some(w) = m.mono {
        return w;
    }
    let w = table_width(m.table, bold, c).unwrap_or(if bold { 0.61 } else { 0.56 });
    // Bold Georgia is a good deal wider than its regular, unlike Arial's.
    let name = family.trim();
    let heavy =
        if bold && (name.eq_ignore_ascii_case("georgia") || name.eq_ignore_ascii_case("gelasio")) {
            1.18
        } else {
            1.0
        };
    w * m.factor * heavy
}

/// How far a character moves the pen, in points.
pub(crate) fn char_advance(fonts: &Fonts, style: &CharStyle, c: char) -> f64 {
    run_char_width(fonts, style, c)
}

fn run_char_width(fonts: &Fonts, style: &CharStyle, c: char) -> f64 {
    let family = fonts.family(&style.font);
    let (c, shrink) = if style.upper {
        (c.to_uppercase().next().unwrap_or(c), 1.0)
    } else if style.smallcaps && c.is_lowercase() {
        (c.to_uppercase().next().unwrap_or(c), 0.8)
    } else {
        (c, 1.0)
    };
    let scale = if style.baseline != 0 { 0.66 } else { 1.0 };
    char_width(family, style.bold, c) * style.size * shrink * scale + style.tracking
}

/// The single-spaced height of a line of text of this size, in points.
pub fn line_height(size: f64) -> f64 {
    size * 1.2
}

/// What measuring found.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measured {
    /// The height of all lines and the space between paragraphs, without insets.
    pub height: f64,
    /// The number of lines.
    pub lines: usize,
    /// The width of the widest line.
    pub width: f64,
}

/// Fills lines with words and counts them.
struct Breaker {
    avail: f64,
    first_avail: f64,
    leading: f64,
    margin: f64,
    /// The pen position on the current line.
    x: f64,
    /// The width of spaces that are dropped if the line ends here.
    pending: f64,
    /// The largest font size on the current line.
    line_size: f64,
    lines: usize,
    height: f64,
    widest: f64,
}

impl Breaker {
    fn room(&self) -> f64 {
        if self.lines == 0 {
            self.first_avail
        } else {
            self.avail
        }
    }

    fn end_line(&mut self, fallback: f64) {
        let size = if self.line_size > 0.0 {
            self.line_size
        } else {
            fallback
        };
        self.height += line_height(size) * self.leading;
        self.lines += 1;
        self.widest = self.widest.max(self.x + self.margin);
        self.x = 0.0;
        self.pending = 0.0;
        self.line_size = 0.0;
    }

    /// Places a word given by the widths of its characters.
    fn word(&mut self, chars: &[f64], size: f64) {
        if chars.is_empty() {
            return;
        }
        let width: f64 = chars.iter().sum();
        if self.x > 0.0 && self.x + self.pending + width > self.room() {
            self.end_line(size);
        }
        if width > self.room() {
            // A word longer than a line is broken between characters.
            for w in chars {
                if self.x > 0.0 && self.x + w > self.room() {
                    self.end_line(size);
                }
                self.x += w;
                self.line_size = self.line_size.max(size);
            }
        } else {
            self.x += self.pending + width;
            self.line_size = self.line_size.max(size);
        }
        self.pending = 0.0;
    }
}

/// Breaks the paragraphs into lines of at most `width` points (the room
/// between the insets) and adds up their heights.
pub fn measure(text: &Text, width: f64, fonts: &Fonts) -> Measured {
    let columns = f64::from(text.columns.max(1));
    let width = if text.wrap {
        ((width - (columns - 1.0) * 12.0) / columns).max(1.0)
    } else {
        f64::INFINITY
    };
    let mut height = 0.0;
    let mut lines = 0usize;
    let mut widest: f64 = 0.0;
    for (i, p) in text.paras.iter().enumerate() {
        if i > 0 {
            height += p.style.before;
        }
        if i + 1 < text.paras.len() {
            height += p.style.after;
        }
        let avail = (width - p.style.margin).max(1.0);
        let mut b = Breaker {
            avail,
            first_avail: (avail - p.style.indent.max(0.0)).max(1.0),
            leading: p.style.leading,
            margin: p.style.margin,
            x: 0.0,
            pending: 0.0,
            line_size: 0.0,
            lines: 0,
            height: 0.0,
            widest: 0.0,
        };
        let mut last_size = p.base.chars.size;
        let mut word: Vec<f64> = Vec::new();
        for run in &p.runs {
            let size = run.style.size;
            last_size = size;
            if run.kind == RunKind::Break {
                b.word(&word, size);
                word.clear();
                b.end_line(size);
                continue;
            }
            if let RunKind::Math(f) = &run.kind {
                // As high as text of that size would be.
                let high = (f.reach.0 + f.reach.1) * size / line_height(1.0);
                let many = f.pieces.len() > 1;
                for (i, w) in f.pieces.iter().enumerate() {
                    if many && i > 0 {
                        b.word(&word, size);
                        word.clear();
                    }
                    b.line_size = b.line_size.max(high);
                    word.push(w * size);
                }
                continue;
            }
            if let RunKind::Icon(_) = run.kind {
                word.push(crate::inline::GAP * size);
                continue;
            }
            for c in run.text.chars() {
                if c == '\n' || c == '\u{000B}' {
                    b.word(&word, size);
                    word.clear();
                    b.end_line(size);
                    continue;
                }
                let w = run_char_width(fonts, &run.style, c);
                if c == ' ' || c == '\t' {
                    b.word(&word, size);
                    word.clear();
                    b.pending += w;
                    b.line_size = b.line_size.max(size);
                    continue;
                }
                word.push(w);
                // A line may break after a hyphen or slash and between East
                // Asian characters.
                if matches!(c, '-' | '\u{2013}' | '/') || (c as u32) >= 0x2E80 && w >= size * 0.99 {
                    b.word(&word, size);
                    word.clear();
                }
            }
            // Runs are not word boundaries: "un" + bold "break" + "able" is
            // one word. Keep the open word for the next run.
        }
        b.word(&word, last_size);
        if b.x > 0.0 || b.lines == 0 || b.line_size > 0.0 {
            b.end_line(last_size);
        }
        height += b.height;
        lines += b.lines;
        widest = widest.max(b.widest);
    }
    Measured {
        height: if columns > 1.0 {
            height / columns + line_height(12.0)
        } else {
            height
        },
        lines,
        width: widest,
    }
}

/// The height of a paragraph by itself, without the space around it.
pub fn paragraph_height(para: &Para, width: f64, fonts: &Fonts) -> f64 {
    let one = Text {
        paras: vec![para.clone()],
        ..Text::empty()
    };
    measure(&one, width, fonts).height
}

/// The width of text set on one line.
pub fn natural_width(text: &Text, fonts: &Fonts) -> f64 {
    let mut probe = text.clone();
    probe.wrap = false;
    measure(&probe, f64::INFINITY, fonts).width
}

fn pt100(v: f64) -> i32 {
    (v * 100.0).round() as i32
}

fn spacing(points: f64) -> dml::Spacing {
    dml::Spacing::Points(pt100(points.max(0.0)) as u32)
}

/// The character properties that differ from `base`.
pub fn run_props(style: &CharStyle, base: &CharStyle) -> dml::RunProps {
    let mut p = dml::RunProps::default();
    if style.font != base.font {
        let face = style.font.typeface().to_owned();
        if let FontRef::Named(_) = style.font {
            p.east_asian = Some(face.clone());
            p.complex = Some(face.clone());
        }
        p.latin = Some(face);
    }
    if (style.size - base.size).abs() > 0.004 {
        p.size = Some(pt100(style.size));
    }
    if style.bold != base.bold {
        p.bold = Some(style.bold);
    }
    if style.italic != base.italic {
        p.italic = Some(style.italic);
    }
    if style.color != base.color {
        p.fill = Some(Fill::Solid(style.color));
    }
    if style.underline != base.underline {
        p.underline = Some(if style.underline { "sng" } else { "none" });
    }
    if style.strike != base.strike {
        p.strike = Some(if style.strike {
            "sngStrike"
        } else {
            "noStrike"
        });
    }
    if style.upper != base.upper || style.smallcaps != base.smallcaps {
        p.caps = Some(if style.upper {
            "all"
        } else if style.smallcaps {
            "small"
        } else {
            "none"
        });
    }
    if (style.tracking - base.tracking).abs() > 0.004 {
        p.spacing = Some(pt100(style.tracking));
    }
    if style.baseline != base.baseline {
        p.baseline = Some(style.baseline);
    }
    if style.highlight != base.highlight {
        p.highlight = style.highlight;
    }
    if style.lang != base.lang {
        p.lang = style.lang.clone();
    }
    p
}

/// The paragraph properties that differ from `base`.
pub fn para_props(style: &ParaStyle, level: u8, base: &ParaStyle) -> dml::ParaProps {
    let mut p = dml::ParaProps::default();
    if level > 0 {
        p.level = Some(level);
    }
    if style.align != base.align {
        p.align = Some(match style.align {
            Align::Left => "l",
            Align::Center => "ctr",
            Align::Right => "r",
            Align::Justify => "just",
        });
    }
    if (style.margin - base.margin).abs() > 0.004 || (style.indent - base.indent).abs() > 0.004 {
        p.margin_left = Some(Emu::from_pt(style.margin));
        p.indent = Some(Emu::from_pt(style.indent));
    }
    if style.rtl != base.rtl {
        p.rtl = Some(style.rtl);
    }
    if (style.leading - base.leading).abs() > 0.0004 {
        p.line_spacing = Some(dml::Spacing::Percent(
            (style.leading * 100_000.0).round() as u32
        ));
    }
    if (style.before - base.before).abs() > 0.004 {
        p.space_before = Some(spacing(style.before));
    }
    if (style.after - base.after).abs() > 0.004 {
        p.space_after = Some(spacing(style.after));
    }
    if style.marker_color != base.marker_color {
        p.bullet_color = style.marker_color;
    }
    if style.marker != base.marker {
        p.bullet = Some(match &style.marker {
            Marker::None => dml::Bullet::None,
            Marker::Char(c) => dml::Bullet::Char(c.clone()),
            Marker::Number(scheme, start) => dml::Bullet::Number(scheme, *start),
            // Which one it is, is known to the part that holds the text.
            Marker::Picture(media) => dml::Bullet::Picture(media.to_string()),
        });
        if matches!(style.marker, Marker::Number(..)) {
            // Plain numbers count lines of code.
            p.bullet_font = Some(
                if matches!(style.marker, Marker::Number("arabicPlain", _)) {
                    CODE_FONT
                } else {
                    "+mj-lt"
                }
                .into(),
            );
        } else if matches!(style.marker, Marker::Char(_)) {
            p.bullet_font = Some("Arial".into());
        } else if matches!(style.marker, Marker::Picture(_)) {
            // PowerPoint makes it 0.7 times as high as this says: a little
            // higher than the capital letters.
            p.bullet_size = Some(115_000);
        }
    }
    p
}

/// A level style as the list level of a master or layout.
pub fn level_props(level: &LevelStyle) -> dml::ParaProps {
    let none = ParaStyle {
        align: Align::Left,
        margin: f64::INFINITY,
        indent: f64::INFINITY,
        marker: Marker::Number("", 0),
        marker_color: None,
        before: f64::INFINITY,
        after: f64::INFINITY,
        leading: f64::INFINITY,
        exact: false,
        rtl: false,
    };
    let mut p = para_props(&level.para, 0, &none);
    p.align = Some(match level.para.align {
        Align::Left => "l",
        Align::Center => "ctr",
        Align::Right => "r",
        Align::Justify => "just",
    });
    if level.para.marker_color.is_some() {
        p.bullet_color = level.para.marker_color;
    }
    let c = &level.chars;
    p.default_run = Some(dml::RunProps {
        size: Some(pt100(c.size)),
        bold: Some(c.bold),
        italic: Some(c.italic),
        fill: Some(Fill::Solid(c.color)),
        caps: c.upper.then_some("all"),
        spacing: (c.tracking != 0.0).then(|| pt100(c.tracking)),
        latin: Some(c.font.typeface().to_owned()),
        east_asian: Some(match c.font {
            FontRef::Heading => "+mj-ea".to_owned(),
            FontRef::Body => "+mn-ea".to_owned(),
            FontRef::Named(ref n) => n.clone(),
        }),
        complex: Some(match c.font {
            FontRef::Heading => "+mj-cs".to_owned(),
            FontRef::Body => "+mn-cs".to_owned(),
            FontRef::Named(ref n) => n.clone(),
        }),
        ..dml::RunProps::default()
    });
    p
}

/// Writes a formula with what its text may carry.
fn math_run(
    f: &crate::math::Formula,
    mut props: dml::RunProps,
    style: &CharStyle,
    base: &CharStyle,
    alone: Option<Align>,
) -> String {
    // Capitals, raising and spacing have no meaning in a formula.
    props.caps = (base.upper || base.smallcaps).then_some("none");
    props.baseline = (base.baseline != 0).then_some(0);
    props.spacing = (base.tracking != 0.0).then_some(0);
    let align = alone.map(|a| match a {
        Align::Left | Align::Justify => "left",
        Align::Center => "centerGroup",
        Align::Right => "right",
    });
    crate::math::write(f, props, style.size, align)
}

fn anchor_name(a: VAlign) -> &'static str {
    match a {
        VAlign::Top => "t",
        VAlign::Middle => "ctr",
        VAlign::Bottom => "b",
    }
}

/// Turns laid-out text into a DrawingML text body. `link` makes the
/// relationship for a link and returns the hyperlink to write. Formulas are
/// written as such if `formulas` says so, else in plain characters.
pub fn to_body(
    text: &Text,
    formulas: bool,
    link: &mut dyn FnMut(&LinkTarget, Option<&str>) -> Option<dml::Hyperlink>,
) -> dml::TextBody {
    let mut props = dml::BodyProps::default();
    if text.base_insets != Some(text.insets) {
        props.insets = Some(text.insets.map(Emu::from_pt));
    }
    if text.base_anchor != Some(text.anchor) {
        props.anchor = Some(anchor_name(text.anchor));
    }
    if !text.wrap {
        props.wrap = Some(false);
    } else if text.base_insets.is_none() {
        props.wrap = Some(true);
    }
    if text.columns > 1 {
        props.columns = Some((text.columns, Emu::from_pt(12.0)));
    }
    props.autofit = Some(match text.fit {
        Fit::Shrink => dml::Autofit::Shrink(100_000, 0),
        Fit::Report => dml::Autofit::None,
        Fit::Grow => dml::Autofit::Grow,
    });
    let paragraphs = text
        .paras
        .iter()
        .map(|p| {
            let mut runs = Vec::new();
            let alone = (p.runs.iter().filter(|r| !r.text.is_empty()).count() == 1)
                .then_some(p.style.align);
            for r in &p.runs {
                let mut rp = run_props(&r.style, &p.base.chars);
                // The language is said on every run: no style of the
                // master carries it, and a reader for the blind and the
                // spelling check both go by the run.
                rp.lang.clone_from(&r.style.lang);
                if let Some((target, tip)) = &r.link {
                    rp.link = link(target, tip.as_deref());
                }
                match &r.kind {
                    RunKind::Math(f) if formulas => {
                        runs.push(dml::Run::Math(math_run(
                            f,
                            rp,
                            &r.style,
                            &p.base.chars,
                            alone,
                        )));
                    }
                    RunKind::Text | RunKind::Math(_) => {
                        // A line end inside a run is a break of its own.
                        let mut first = true;
                        for piece in r.text.split(['\n', '\u{000B}']) {
                            if !first {
                                runs.push(dml::Run::Break);
                            }
                            first = false;
                            if !piece.is_empty() {
                                runs.push(dml::Run::Text(rp.clone(), piece.to_owned()));
                            }
                        }
                    }
                    RunKind::Icon(_) => {
                        // PowerPoint ties every kind of space to the words
                        // beside it or drops it at the end of a line. So it
                        // is a dot nobody sees, made as wide as the icon. It
                        // is no part of a line below the text.
                        let space = char_width("Arial", false, GAP_SIGN) * r.style.size;
                        let mut rp = dml::RunProps {
                            spacing: Some(pt100(crate::inline::GAP * r.style.size - space)),
                            fill: Some(Fill::None),
                            ..rp
                        };
                        rp.latin = Some("Arial".into());
                        rp.bold = p.base.chars.bold.then_some(false);
                        rp.baseline = (p.base.chars.baseline != 0).then_some(0);
                        rp.underline = p.base.chars.underline.then_some("none");
                        rp.strike = p.base.chars.strike.then_some("noStrike");
                        runs.push(dml::Run::Text(rp, GAP_SIGN.into()));
                    }
                    RunKind::Break => runs.push(dml::Run::Break),
                    RunKind::SlideNumber => {
                        runs.push(dml::Run::Field("slidenum", rp, r.text.clone()))
                    }
                    RunKind::Date(kind) => {
                        runs.push(dml::Run::Field(kind, rp, r.text.clone()));
                    }
                }
            }
            let end = p
                .runs
                .last()
                .map(|r| {
                    let mut e = run_props(&r.style, &p.base.chars);
                    e.lang.clone_from(&r.style.lang);
                    e
                })
                .filter(|e| !e.is_empty())
                .map(|mut e| {
                    e.link = None;
                    e
                });
            dml::Paragraph {
                props: {
                    let mut props = para_props(&p.style, p.level, &p.base.para);
                    if p.style.exact {
                        props.line_spacing =
                            Some(spacing(line_height(p.largest()) * p.style.leading));
                    }
                    props
                },
                runs,
                end,
            }
        })
        .collect();
    dml::TextBody {
        props,
        list_style: Vec::new(),
        paragraphs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kheru_ooxml::color::SchemeColor;

    pub(crate) fn level(size: f64) -> LevelStyle {
        LevelStyle {
            chars: CharStyle {
                font: FontRef::Body,
                size,
                bold: false,
                italic: false,
                color: Color::scheme(SchemeColor::Tx1),
                chosen: false,
                outline: None,
                underline: false,
                strike: false,
                upper: false,
                smallcaps: false,
                tracking: 0.0,
                baseline: 0,
                highlight: None,
                lang: None,
            },
            para: ParaStyle {
                align: Align::Left,
                margin: 0.0,
                indent: 0.0,
                marker: Marker::None,
                marker_color: None,
                before: 0.0,
                after: 0.0,
                leading: 1.0,
                exact: false,
                rtl: false,
            },
        }
    }

    fn fonts() -> Fonts {
        Fonts {
            heading: "Arial".into(),
            body: "Arial".into(),
        }
    }

    fn text_of(lines: &[&str], size: f64) -> Text {
        let base = level(size);
        Text {
            paras: lines
                .iter()
                .map(|l| Para {
                    level: 0,
                    depth: 0,
                    style: base.para.clone(),
                    runs: vec![Run {
                        kind: RunKind::Text,
                        text: (*l).to_owned(),
                        style: base.chars.clone(),
                        link: None,
                    }],
                    base: base.clone(),
                })
                .collect(),
            ..Text::empty()
        }
    }

    #[test]
    fn widths_follow_the_table() {
        // "Hello" in Arial: 722 + 556 + 222 + 222 + 556 thousandths.
        let t = text_of(&["Hello"], 10.0);
        assert!((natural_width(&t, &fonts()) - 22.78).abs() < 0.01);
        assert!(char_width("Arial", true, 'a') > 0.5);
        assert_eq!(char_width("Courier New", false, 'i'), 0.6);
        assert_eq!(char_width("Arial", false, '漢'), 1.0);
        assert_eq!(char_width("Arial", false, '\u{301}'), 0.0);
        assert!(char_width("Calibri", false, 'm') < char_width("Arial", false, 'm'));
        assert!(is_measured_exactly("Arial", "a") && !is_measured_exactly("Arial", "\u{5D0}"));
        assert!(!is_measured_exactly("Comic Sans MS", "a"));
    }

    #[test]
    fn text_wraps_at_the_width() {
        let t = text_of(&["aaaa aaaa aaaa aaaa"], 10.0);
        // One "aaaa" is 22.24 points wide, a space 2.78.
        assert_eq!(measure(&t, 1000.0, &fonts()).lines, 1);
        assert_eq!(measure(&t, 50.0, &fonts()).lines, 2);
        assert_eq!(measure(&t, 30.0, &fonts()).lines, 4);
        let m = measure(&t, 30.0, &fonts());
        assert!((m.height - 48.0).abs() < 1e-9);
        // A word longer than the line is broken.
        let long = text_of(&["aaaaaaaaaaaaaaaaaaaa"], 10.0);
        assert_eq!(measure(&long, 30.0, &fonts()).lines, 4);
        // An empty paragraph still takes a line.
        let empty = text_of(&["a", "", "b"], 10.0);
        assert_eq!(measure(&empty, 100.0, &fonts()).lines, 3);
        // A line end inside the text starts a new line.
        let broken = text_of(&["a\nb"], 10.0);
        assert_eq!(measure(&broken, 100.0, &fonts()).lines, 2);
    }

    #[test]
    fn only_differences_are_written() {
        let base = level(18.0);
        let mut style = base.chars.clone();
        assert!(run_props(&style, &base.chars).is_empty());
        style.bold = true;
        style.size = 24.0;
        style.font = FontRef::Named("Georgia".into());
        let p = run_props(&style, &base.chars);
        assert_eq!(
            (p.bold, p.size, p.latin.as_deref()),
            (Some(true), Some(2400), Some("Georgia"))
        );
        assert!(p.italic.is_none() && p.fill.is_none());
        let mut para = base.para.clone();
        assert!(para_props(&para, 0, &base.para).is_empty());
        para.marker = Marker::Char("•".into());
        para.margin = 20.0;
        para.indent = -20.0;
        let pp = para_props(&para, 1, &base.para);
        assert_eq!(pp.level, Some(1));
        assert_eq!(pp.margin_left, Some(Emu(254_000)));
        assert_eq!(pp.bullet, Some(dml::Bullet::Char("•".into())));
    }
}
