//! The design of a presentation: its theme, the text styles of the master,
//! and the layouts with their placeholders.
//!
//! The built-in designs are made here from a few colours and two fonts. A
//! design can also be read from an existing presentation (see `template`).
//! Everything after this point works on a `Design` and does not care where
//! it came from.

use std::sync::Arc;

use kheru_ooxml::chart::ChartStyle;
use kheru_ooxml::color::{Color, Rgb, SchemeColor, contrast, luminance};
use kheru_ooxml::drawing::{Fill, Geometry, Line, Shadow};
use kheru_ooxml::text::RunProps;
use kheru_ooxml::theme::{ColorScheme, FontScheme, FontSet, Theme};
use kheru_ooxml::units::Emu;

use crate::decode::{Problem, suggest};
use crate::model::{Align, Layout, SlideSize, ThemeParts, VAlign};
use crate::scene::{Ph, PhKind, Rect, Shape, ShapeKind, TextShape};
use crate::text::{
    CODE_FONT, CharStyle, FontRef, Fonts, LevelStyle, Marker, Para, ParaStyle, Run, RunKind, Text,
};

/// The names of the built-in themes.
pub const THEMES: &[&str] = &["kheru", "midnight", "paper", "slate", "forest", "ember"];

/// A placeholder of a master or layout.
#[derive(Debug, Clone, PartialEq)]
pub struct PhDef {
    /// Kind and index.
    pub ph: Ph,
    /// The name of the shape.
    pub name: String,
    /// Where it sits.
    pub frame: Rect,
    /// The style of each list level; one entry for single-level text.
    pub levels: Vec<LevelStyle>,
    /// The vertical position of the text.
    pub anchor: VAlign,
    /// The space inside: left, top, right, bottom.
    pub insets: [f64; 4],
    /// What a template fills it with. A pattern stands for all that cannot
    /// be told by a colour.
    pub fill: Option<Fill>,
}

impl PhDef {
    /// The style of a list level; deeper levels than defined use the last.
    pub fn level(&self, level: u8) -> &LevelStyle {
        let i = usize::from(level).min(self.levels.len().saturating_sub(1));
        &self.levels[i]
    }
}

/// A layout: what a kind of slide looks like.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutDef {
    /// What the layout is for.
    pub kind: Layout,
    /// The name shown in PowerPoint.
    pub name: String,
    /// The `type` attribute of the layout, which tells applications what it is.
    pub type_attr: &'static str,
    /// The placeholders.
    pub placeholders: Vec<PhDef>,
    /// The background colour, if it differs from the master's.
    pub background: Option<Color>,
    /// Shapes that are decoration.
    pub decor: Vec<Shape>,
    /// Whether footer and slide number show.
    pub footer: bool,
    /// The colour text has on this layout outside of placeholders.
    pub ink: Color,
    /// The part of the file the layout was read from, for templates.
    pub part: Option<String>,
    /// Which of [`Design::mapped`] its slides have, if the layout uses the
    /// theme colours in another way than its master, such as light on dark.
    pub mapped: Option<usize>,
}

impl LayoutDef {
    /// The placeholder with this index.
    pub fn ph(&self, idx: u32) -> Option<&PhDef> {
        self.placeholders.iter().find(|p| p.ph.idx == idx)
    }

    /// The first placeholder of a kind.
    pub fn first(&self, kinds: &[PhKind]) -> Option<&PhDef> {
        self.placeholders
            .iter()
            .find(|p| kinds.contains(&p.ph.kind))
    }

    /// The placeholders that take content, in reading order.
    pub fn bodies(&self) -> Vec<&PhDef> {
        let mut out: Vec<&PhDef> = self
            .placeholders
            .iter()
            .filter(|p| {
                matches!(
                    p.ph.kind,
                    PhKind::Body | PhKind::Chart | PhKind::Table | PhKind::Picture
                )
            })
            .collect();
        // Row by row, and from left to right within a row. Boxes that
        // stand side by side in a template rarely have exactly the same
        // top edge, so a row is whatever starts within a few points.
        out.sort_by(|a, b| a.frame.y.total_cmp(&b.frame.y));
        let mut start = 0;
        for i in 1..=out.len() {
            if i == out.len() || out[i].frame.y - out[start].frame.y > 6.0 {
                out[start..i].sort_by(|a, b| a.frame.x.total_cmp(&b.frame.x));
                start = i;
            }
        }
        out
    }
}

/// Measures the layout engine works with, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tokens {
    /// The margin at the left and right of the slide.
    pub margin: f64,
    /// The gap between things side by side.
    pub gap: f64,
    /// How round the corners of cards are.
    pub radius: f64,
    /// A factor for font sizes, 1 on a slide 7.5 inches high.
    pub scale: f64,
    /// Whether cards cast the shadow of the theme.
    pub card_shadow: bool,
}

/// A design.
#[derive(Debug, Clone, PartialEq)]
pub struct Design {
    /// The name.
    pub name: String,
    /// The size of the slides.
    pub size: SlideSize,
    /// Colours and fonts.
    pub theme: Theme,
    /// Whether the background is dark and the text light.
    pub dark: bool,
    /// The title placeholder of the master.
    pub title: PhDef,
    /// The body placeholder of the master, with nine list levels.
    pub body: PhDef,
    /// The style of text outside placeholders.
    pub other: LevelStyle,
    /// The font of program code.
    pub code_font: String,
    /// Date, footer text and slide number.
    pub footers: Vec<PhDef>,
    /// The layouts. The designs of one master with other colour maps share
    /// them.
    pub layouts: Arc<Vec<LayoutDef>>,
    /// Measures.
    pub tokens: Tokens,
    /// The colour of large coloured areas, such as the section slide.
    pub panel: Color,
    /// The colour of text on such areas.
    pub on_panel: Color,
    /// Which theme colours the master uses for text and backgrounds, where
    /// that differs from the usual: pairs of a slot and what it stands for.
    pub color_map: Vec<(SchemeColor, SchemeColor)>,
    /// This design with the colour maps some of its layouts have.
    pub mapped: Vec<Design>,
    /// This design with light and dark turned around.
    pub turned: Option<Box<Design>>,
    /// The shadow an element gets that asks for one, if any.
    pub shadow: Option<Shadow>,
    /// The designs of the further slide masters a template has.
    pub others: Vec<Design>,
    /// Which of the masters of the file this is, counted from 1.
    pub place: usize,
    /// The slide masters of the file that cannot be used, and why.
    pub unusable: Vec<(usize, String)>,
}

fn hex(v: u32) -> Rgb {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

struct Base {
    dark: bool,
    dk1: u32,
    lt1: u32,
    dk2: u32,
    lt2: u32,
    accents: [u32; 6],
    heading: &'static str,
    body: &'static str,
}

fn base(name: &str) -> Option<Base> {
    Some(match name {
        "kheru" => Base {
            dark: false,
            dk1: 0x0F172A,
            lt1: 0xFFFFFF,
            dk2: 0x334155,
            lt2: 0xF1F5F9,
            accents: [0x2563EB, 0x0D9488, 0xD97706, 0xDB2777, 0x7C3AED, 0x475569],
            heading: "Arial",
            body: "Arial",
        },
        "midnight" => Base {
            dark: true,
            dk1: 0x0B1220,
            lt1: 0xF8FAFC,
            dk2: 0x1E293B,
            lt2: 0xCBD5E1,
            accents: [0x60A5FA, 0x2DD4BF, 0xFBBF24, 0xF472B6, 0xA78BFA, 0x94A3B8],
            heading: "Arial",
            body: "Arial",
        },
        "paper" => Base {
            dark: false,
            dk1: 0x1C1917,
            lt1: 0xFFFCF7,
            dk2: 0x44403C,
            lt2: 0xF3EEE6,
            accents: [0xB45309, 0x0F766E, 0x9F1239, 0x1D4ED8, 0x6D28D9, 0x57534E],
            heading: "Georgia",
            body: "Arial",
        },
        "slate" => Base {
            dark: false,
            dk1: 0x111827,
            lt1: 0xFFFFFF,
            dk2: 0x374151,
            lt2: 0xF3F4F6,
            accents: [0x334155, 0x0284C7, 0xD97706, 0x059669, 0xDC2626, 0x7C3AED],
            heading: "Arial",
            body: "Arial",
        },
        "forest" => Base {
            dark: false,
            dk1: 0x14231B,
            lt1: 0xFFFFFF,
            dk2: 0x2F4A3C,
            lt2: 0xEEF4EF,
            accents: [0x166534, 0x0E7490, 0xB45309, 0xBE123C, 0x4338CA, 0x52525B],
            heading: "Georgia",
            body: "Arial",
        },
        "ember" => Base {
            dark: false,
            dk1: 0x1F1410,
            lt1: 0xFFFFFF,
            dk2: 0x4A2C20,
            lt2: 0xFAF1EC,
            accents: [0xC2410C, 0x1D4ED8, 0x0F766E, 0xA21CAF, 0xB45309, 0x57534E],
            heading: "Arial",
            body: "Arial",
        },
        _ => return None,
    })
}

fn chars(font: FontRef, size: f64, bold: bool, color: Color) -> CharStyle {
    CharStyle {
        font,
        size,
        bold,
        italic: false,
        chosen: false,
        outline: None,
        color,
        underline: false,
        strike: false,
        upper: false,
        smallcaps: false,
        tracking: 0.0,
        baseline: 0,
        highlight: None,
        lang: None,
    }
}

fn plain_para(align: Align) -> ParaStyle {
    ParaStyle {
        align,
        margin: 0.0,
        indent: 0.0,
        marker: Marker::None,
        marker_color: None,
        before: 0.0,
        after: 0.0,
        leading: 1.0,
        exact: false,
        rtl: false,
    }
}

fn single(font: FontRef, size: f64, bold: bool, color: Color, align: Align) -> Vec<LevelStyle> {
    vec![LevelStyle {
        chars: chars(font, size, bold, color),
        para: plain_para(align),
    }]
}

/// The text colour of the theme.
pub fn ink() -> Color {
    Color::scheme(SchemeColor::Tx1)
}

/// The softer text colour: the text colour, partly transparent.
pub fn muted() -> Color {
    ink().with_alpha(0.65)
}

/// The colour of thin lines: the text colour, mostly transparent.
pub fn hairline() -> Color {
    ink().with_alpha(0.15)
}

/// How much sizes grow or shrink on a slide that is `sx` times as wide and
/// `sy` times as high as the one the design was drawn for.
///
/// A slide of the same area keeps the sizes, so that a portrait slide is not
/// set in small print; a slide that is very narrow or very low still shrinks
/// them.
pub(crate) fn scale_of(sx: f64, sy: f64) -> f64 {
    let by_area = (sx * sy).sqrt();
    let by_sides = sy.min(sx * 1.25);
    by_area
        .max(by_sides)
        .min(sx * 1.6)
        .min(sy * 1.25)
        .clamp(0.4, 3.0)
}

/// A font size of the design at a scale, in half points. Text the design
/// made readable is not scaled below what is readable.
pub fn scaled(size: f64, scale: f64) -> f64 {
    let least = size.min(crate::check::MIN_READABLE_PT);
    ((size * scale * 2.0).round() / 2.0).max(least)
}

/// The nine list levels of body text.
fn body_levels(scale: f64, color: Color) -> Vec<LevelStyle> {
    let sizes = [20.0, 18.0, 16.0, 14.0, 14.0, 14.0, 14.0, 14.0, 14.0];
    let mut margin = 0.0;
    sizes
        .iter()
        .enumerate()
        .map(|(i, size)| {
            let size = scaled(*size, scale);
            let hang = size * 1.1;
            margin += hang;
            LevelStyle {
                chars: chars(FontRef::Body, size, false, color),
                para: ParaStyle {
                    margin,
                    indent: -hang,
                    marker: Marker::Char(if i % 2 == 0 { "•" } else { "–" }.to_owned()),
                    marker_color: Some(if i == 0 {
                        Color::scheme(SchemeColor::Accent(1))
                    } else {
                        color.with_alpha(0.65)
                    }),
                    before: if i == 0 { size * 0.5 } else { size * 0.3 },
                    ..plain_para(Align::Left)
                },
            }
        })
        .collect()
}

/// Body levels without markers, for placeholders that hold a single line.
fn no_markers(mut levels: Vec<LevelStyle>) -> Vec<LevelStyle> {
    for l in &mut levels {
        l.para.marker = Marker::None;
        l.para.marker_color = None;
        l.para.margin = 0.0;
        l.para.indent = 0.0;
    }
    levels
}

fn ph(
    kind: PhKind,
    idx: u32,
    name: &str,
    frame: Rect,
    levels: Vec<LevelStyle>,
    anchor: VAlign,
) -> PhDef {
    PhDef {
        ph: Ph {
            kind,
            idx,
            bare: false,
        },
        name: name.to_owned(),
        frame,
        levels,
        anchor,
        insets: [0.0; 4],
        fill: None,
    }
}

impl Design {
    /// The design of a slide master, counted from zero; the first one if
    /// there is no such.
    pub fn master(&self, index: usize) -> &Self {
        index
            .checked_sub(1)
            .and_then(|i| self.others.get(i))
            .unwrap_or(self)
    }

    /// The design as the slides of a layout have it: some layouts turn the
    /// colours of their master around.
    pub fn of_layout(&self, index: usize) -> &Self {
        self.layouts
            .get(index)
            .and_then(|l| self.mapped.get(l.mapped?))
            .unwrap_or(self)
    }

    /// The design of a slide: that of its layout, or with light and dark
    /// turned around.
    pub fn of_slide(&self, layout: usize, turned: bool) -> &Self {
        let usual = self.of_layout(layout);
        if !turned {
            usual
        } else if usual.dark != self.dark {
            self
        } else {
            self.turned.as_deref().unwrap_or(usual)
        }
    }

    /// The design with the meanings of the colours a slide of a file gives
    /// them, as far as one is known that has the same.
    pub(crate) fn as_mapped(&self, slide: &kheru_ooxml::Element) -> &Self {
        let Some(map) = slide
            .child(kheru_ooxml::ns::P, "clrMapOvr")
            .and_then(|o| o.child(kheru_ooxml::ns::A, "overrideClrMapping"))
        else {
            return self;
        };
        let means = |d: &Self| {
            let own = d.map_element();
            own.attrs
                .iter()
                .all(|a| map.attr(&a.name).is_none_or(|v| v == a.value))
        };
        std::iter::once(self)
            .chain(self.turned.as_deref())
            .chain(&self.mapped)
            .find(|d| means(d))
            .unwrap_or(self)
    }

    /// Whether light and dark can be turned around: the two differ enough.
    pub fn turns(&self) -> bool {
        contrast(self.slot(SchemeColor::Bg1), self.slot(SchemeColor::Tx1)) >= 7.0
    }

    /// The meanings of the colours, as a slide writes them.
    pub(crate) fn map_element(&self) -> kheru_ooxml::Element {
        use SchemeColor::{Accent, Bg1, Bg2, FolHlink, Hlink, Tx1, Tx2};
        let mut map = kheru_ooxml::Element::new("overrideClrMapping", kheru_ooxml::ns::A);
        let slots = [Bg1, Tx1, Bg2, Tx2, Hlink, FolHlink]
            .into_iter()
            .chain((1..=6).map(Accent));
        for slot in slots {
            let to = self.color_map.iter().find(|(from, _)| *from == slot);
            map.attrs.push(kheru_ooxml::xml::Attr {
                name: slot.name().to_owned(),
                ns: None,
                value: to.map_or(slot, |(_, to)| *to).name().to_owned(),
            });
        }
        map
    }

    /// Adds the design with light and dark turned around.
    pub(crate) fn with_turned(mut self) -> Self {
        use SchemeColor::{Bg1, Bg2, Dk1, Dk2, Lt1, Lt2, Tx1, Tx2};
        let stands_for = |slot: SchemeColor, usual: SchemeColor| {
            let own = self.color_map.iter().find(|(from, _)| *from == slot);
            own.map_or(usual, |(_, to)| *to)
        };
        let mut color_map = vec![
            (Bg1, stands_for(Tx1, Dk1)),
            (Tx1, stands_for(Bg1, Lt1)),
            (Bg2, stands_for(Tx2, Dk2)),
            (Tx2, stands_for(Bg2, Lt2)),
        ];
        // An accent colour made for white may be lost on black. Those that
        // are seen there come first, so that the first one is.
        // Best are those that are seen on cards too.
        let (ground, card) = (self.slot(Tx1), self.slot(Tx2));
        let mut accents: Vec<SchemeColor> = (1..=6).map(SchemeColor::Accent).collect();
        accents.sort_by_key(|a| {
            let seen = |on| contrast(self.theme.colors.get(*a), on) >= 3.0;
            match (seen(ground), seen(card)) {
                (true, true) => 0,
                (true, false) => 1,
                _ => 2,
            }
        });
        // Links are small text. Where no colour of the theme is seen well
        // enough, they are told by their line alone.
        let links = |own: SchemeColor| {
            let seen = |c: &SchemeColor| contrast(self.theme.colors.get(*c), ground) >= 4.5;
            let first = std::iter::once(own)
                .chain(accents.iter().copied())
                .find(seen);
            first.unwrap_or_else(|| stands_for(Bg1, Lt1))
        };
        color_map.extend([SchemeColor::Hlink, SchemeColor::FolHlink].map(|c| (c, links(c))));
        color_map.extend((1..=6).map(SchemeColor::Accent).zip(accents));
        let on = self.rgb(&self.on_panel);
        let (mapped, others) = (
            std::mem::take(&mut self.mapped),
            std::mem::take(&mut self.others),
        );
        let turned = Self {
            color_map,
            dark: !self.dark,
            on_panel: Color::rgb(on[0], on[1], on[2]),
            turned: None,
            ..self.clone()
        };
        (self.mapped, self.others) = (mapped, others);
        self.turned = Some(Box::new(turned));
        self
    }

    /// The designs of all slide masters.
    pub fn masters(&self) -> impl Iterator<Item = &Self> {
        std::iter::once(self).chain(&self.others)
    }

    /// The fonts of the theme by name.
    pub fn fonts(&self) -> Fonts {
        Fonts {
            heading: self.theme.fonts.major.latin.clone(),
            body: self.theme.fonts.minor.latin.clone(),
        }
    }

    /// The value of a theme slot, with the colour map of the master applied.
    pub fn slot(&self, slot: SchemeColor) -> Rgb {
        let c = &self.theme.colors;
        let slot = self
            .color_map
            .iter()
            .find(|(from, _)| *from == slot)
            .map_or(slot, |(_, to)| *to);
        c.get(slot)
    }

    /// The sRGB value of a colour, ignoring transparency.
    pub fn rgb(&self, color: &Color) -> Rgb {
        color.resolve(|s| self.slot(s))
    }

    /// The sRGB value of a colour as it looks on a background.
    pub fn rgb_over(&self, color: &Color, background: Rgb) -> Rgb {
        let fg = self.rgb(color);
        let a = f64::from(color.alpha.unwrap_or(100_000)) / 100_000.0;
        [0, 1, 2]
            .map(|i| (f64::from(fg[i]) * a + f64::from(background[i]) * (1.0 - a)).round() as u8)
    }

    /// A see-through colour as the solid one it is seen as on a ground.
    pub(crate) fn solid(&self, color: Color, ground: Rgb) -> Color {
        if color.alpha.is_none_or(|a| a >= 100_000) {
            return color;
        }
        let [r, g, b] = self.rgb_over(&color, ground);
        Color::rgb(r, g, b)
    }

    /// A list level as a file holds it: see-through text is written in the
    /// solid colour it has on its ground.
    pub(crate) fn solid_level(&self, level: &LevelStyle, ground: Rgb) -> LevelStyle {
        let mut level = level.clone();
        level.chars.color = self.solid(level.chars.color, ground);
        level.para.marker_color = level.para.marker_color.map(|c| self.solid(c, ground));
        level
    }

    /// The index of the layout for a kind of slide. Kinds without a layout
    /// of their own use the title-only layout.
    pub fn layout(&self, kind: Layout) -> usize {
        let find = |k: Layout| self.layouts.iter().position(|l| l.kind == k);
        find(kind)
            .or_else(|| match kind {
                Layout::Closing => find(Layout::Title),
                Layout::Statement => find(Layout::Section),
                Layout::Comparison => find(Layout::TwoColumns),
                Layout::Picture | Layout::Quote => find(Layout::Text),
                _ => None,
            })
            .or_else(|| {
                // Some designs have a page of decoration with a title far
                // down under that name. Content belongs on another one.
                let usual = |l: &LayoutDef| {
                    l.first(&[PhKind::Title, PhKind::CenterTitle])
                        .is_some_and(|t| t.frame.y + t.frame.h / 2.0 < self.size.height * 0.4)
                };
                self.layouts
                    .iter()
                    .position(|l| l.kind == Layout::TitleOnly && usual(l))
                    .or_else(|| {
                        self.layouts
                            .iter()
                            .position(|l| l.kind == Layout::Text && usual(l))
                    })
            })
            .or_else(|| find(Layout::TitleOnly))
            .or_else(|| find(Layout::Text))
            .unwrap_or(0)
    }

    /// The background colour of a layout.
    pub fn background(&self, layout: usize) -> Color {
        self.layouts
            .get(layout)
            .and_then(|l| l.background)
            .unwrap_or(Color::scheme(SchemeColor::Bg1))
    }

    /// The area between title and footer on ordinary slides.
    pub fn content(&self) -> Rect {
        self.body.frame
    }

    /// How charts look in this design, on a background of the given colour.
    pub fn chart_style(&self, ink: Color) -> ChartStyle {
        let size = |pt: f64| Some((pt * self.tokens.scale * 100.0).round() as i32);
        ChartStyle {
            text: RunProps {
                size: size(12.0),
                fill: Some(Fill::Solid(ink.with_alpha(0.7))),
                latin: Some("+mn-lt".into()),
                ..RunProps::default()
            },
            title: RunProps {
                size: size(14.0),
                bold: Some(true),
                fill: Some(Fill::Solid(ink)),
                ..RunProps::default()
            },
            grid: Line::solid(ink.with_alpha(0.12), Emu(9525)),
            axis: Line::solid(ink.with_alpha(0.35), Emu(9525)),
            palette: Self::accents(),
            line_width: Emu::from_pt(2.5),
            separator: Color::scheme(SchemeColor::Bg1),
        }
    }

    /// The accent colours, then lighter and darker ones.
    fn accents() -> Vec<Color> {
        let accent = |n| Color::scheme(SchemeColor::Accent(n));
        let mut out: Vec<Color> = (1..=6).map(accent).collect();
        out.extend((1..=6).map(|n| accent(n).lighter(0.35)));
        out.extend((1..=6).map(|n| accent(n).darker(0.3)));
        out
    }

    /// Shades of a colour from dark to light, or the other way round on a
    /// dark background, that can be told apart and from the background.
    /// `None` if the colour has not that many.
    fn shades(&self, slot: SchemeColor, count: usize) -> Option<Vec<Color>> {
        let base = Color::scheme(slot);
        let back = self.rgb(&Color::scheme(SchemeColor::Bg1));
        // How light a colour looks, from 0 to 100.
        let light = |c: &Color| {
            let y = kheru_ooxml::color::luminance(self.rgb(c));
            if y > 0.008_856 {
                116.0 * y.cbrt() - 16.0
            } else {
                903.3 * y
            }
        };
        let stands = |c: &Color| kheru_ooxml::color::contrast(self.rgb(c), back) >= 1.5;
        if count == 1 && stands(&base) {
            return Some(vec![base]);
        }
        let by = |i: u32| 0.04 * f64::from(i);
        let mut all: Vec<(f64, Color)> = (1..=15)
            .map(|i| base.darker(by(i)))
            .chain([base])
            .chain((1..=20).map(|i| base.lighter(by(i))))
            .filter(&stands)
            .map(|c| (light(&c), c))
            .filter(|(l, _)| (20.0..=86.0).contains(l))
            .collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (low, high) = (all.first()?.0, all.last()?.0);
        let gaps = count.saturating_sub(1).max(1) as f64;
        // Two or three need no more than a part of the range: it starts at
        // the colour itself, or has it in the middle on a dark background.
        let step = ((high - low) / gaps).min(if count <= 3 { 18.0 } else { 100.0 });
        if step < 7.0 && count > 1 {
            return None;
        }
        let wide = step * gaps;
        let start = light(&base) - if self.dark { wide / 2.0 } else { 0.0 };
        let start = start.min(high - wide).max(low);
        let mut out: Vec<Color> = (0..count)
            .map(|i| start + step * i as f64)
            .filter_map(|want| {
                let far = |l: f64| (l - want).abs();
                let near = all.iter().min_by(|a, b| far(a.0).total_cmp(&far(b.0)));
                near.map(|(_, c)| *c)
            })
            .collect();
        // Steps of a colour can be coarse.
        let apart = |pair: &[Color]| light(&pair[1]) - light(&pair[0]) >= 4.0;
        if !out.windows(2).all(apart) {
            return None;
        }
        if self.dark {
            out.reverse();
        }
        Some(out)
    }

    /// The colour of slices that are picked out beside grey ones: the first
    /// accent colour that is no grey itself and can be seen.
    pub fn picked(&self) -> Color {
        let back = self.rgb(&Color::scheme(SchemeColor::Bg1));
        (1..=6)
            .map(|n| Color::scheme(SchemeColor::Accent(n)))
            .find(|c| {
                let rgb = self.rgb(c);
                let (low, high) = (rgb.iter().min(), rgb.iter().max());
                let strong = high.zip(low).is_some_and(|(h, l)| h - l >= 24);
                strong && kheru_ooxml::color::contrast(rgb, back) >= 1.5
            })
            .unwrap_or(Color::scheme(SchemeColor::Tx1))
    }

    /// The colours of the slices of a pie or a ring: shades of the first
    /// accent colour, so that the slices keep to one colour and still stand
    /// apart. With more than six, the second half is in shades of the colour
    /// for quiet text, or of an accent colour that differs more. A theme that
    /// has no such shades gives its accent colours.
    pub fn slices(&self, count: usize) -> Vec<Color> {
        let some = count.clamp(1, 12);
        let first = if some > 6 { some.div_ceil(2) } else { some };
        let made = || {
            let mut out = self.shades(SchemeColor::Accent(1), first)?;
            if some == first {
                return Some(out);
            }
            let differ = |more: &Vec<Color>| {
                more.iter().all(|a| {
                    out.iter().all(|b| {
                        let (a, b) = (self.rgb(a), self.rgb(b));
                        let far = (0..3).map(|i| u32::from(a[i].abs_diff(b[i])));
                        far.sum::<u32>() >= 48
                    })
                })
            };
            let more = std::iter::once(SchemeColor::Tx2)
                .chain((2..=6).map(SchemeColor::Accent))
                .filter_map(|slot| self.shades(slot, some - first))
                .find(differ)?;
            out.extend(more);
            Some(out)
        };
        let mut out = made().unwrap_or_else(Self::accents);
        // The colours come round again; the last slice touches the first.
        let own = out.len();
        if count > own && count % own == 1 {
            out = (0..count).map(|i| out[i % own]).collect();
            out[count - 1] = out[own / 2];
        }
        out
    }

    /// Makes a built-in design. Problems with the theme go to `problems`.
    pub fn builtin(spec: &ThemeParts, size: SlideSize, problems: &mut Vec<Problem>) -> Self {
        let name = spec
            .base
            .as_deref()
            .unwrap_or("kheru")
            .trim()
            .to_lowercase();
        let b = base(&name).unwrap_or_else(|| {
            problems.push(Problem {
                path: "/theme".into(),
                message: format!("\"{name}\" is not a built-in theme"),
                hint: suggest(&name, THEMES),
            });
            base("kheru").expect("the default theme exists")
        });

        let mut colors = ColorScheme {
            name: name.clone(),
            dk1: hex(b.dk1),
            lt1: hex(b.lt1),
            dk2: hex(b.dk2),
            lt2: hex(b.lt2),
            accents: b.accents.map(hex),
            hlink: hex(b.accents[0]),
            fol_hlink: hex(b.accents[4]),
        };
        // Colours given by the caller replace those of the base. They must
        // be direct colours: a theme cannot refer to itself.
        let c = &spec.colors;
        let mut set = |target: &mut Rgb, value: &Option<crate::values::Paint>, key: &str| {
            if let Some(p) = value {
                match p.0.base {
                    kheru_ooxml::color::ColorBase::Rgb(_) => *target = p.0.resolve(|_| [0, 0, 0]),
                    kheru_ooxml::color::ColorBase::Scheme(_) => problems.push(Problem {
                        path: format!("/theme/colors/{key}"),
                        message: "a theme colour must be given directly".into(),
                        hint: Some("use a value such as \"#2563eb\"".into()),
                    }),
                }
            }
        };
        let (text, background, text2, background2) = if b.dark {
            (
                &mut colors.lt1,
                &mut colors.dk1,
                &mut colors.lt2,
                &mut colors.dk2,
            )
        } else {
            (
                &mut colors.dk1,
                &mut colors.lt1,
                &mut colors.dk2,
                &mut colors.lt2,
            )
        };
        set(text, &c.text, "text");
        set(background, &c.background, "background");
        set(text2, &c.text2, "text2");
        set(background2, &c.background2, "background2");
        for (i, v) in [
            &c.accent1, &c.accent2, &c.accent3, &c.accent4, &c.accent5, &c.accent6,
        ]
        .iter()
        .enumerate()
        {
            set(&mut colors.accents[i], v, &format!("accent{}", i + 1));
        }
        if c.accent1.is_some() && c.link.is_none() {
            colors.hlink = colors.accents[0];
        }
        set(&mut colors.hlink, &c.link, "link");
        // A dark theme stores its dark colours in the "light" slots, where
        // backgrounds are looked up. Swapping the slots in the master's
        // colour map would say the same, but not every program that shows
        // slides follows that map.
        if b.dark {
            std::mem::swap(&mut colors.dk1, &mut colors.lt1);
            std::mem::swap(&mut colors.dk2, &mut colors.lt2);
        }

        let font = |given: &Option<String>,
                    default: &str,
                    key: &str,
                    problems: &mut Vec<Problem>|
         -> String {
            match given.as_deref().map(str::trim) {
                Some(f) if !f.is_empty() && f.len() <= 64 && !f.chars().any(char::is_control) => {
                    f.to_owned()
                }
                Some(_) => {
                    problems.push(Problem::new(
                        format!("/theme/fonts/{key}"),
                        "a font name is 1 to 64 characters long",
                    ));
                    default.to_owned()
                }
                None => default.to_owned(),
            }
        };
        let heading = font(&spec.fonts.heading, b.heading, "heading", problems);
        let body = font(&spec.fonts.body, b.body, "body", problems);
        let code_font = font(&spec.fonts.code, CODE_FONT, "code", problems);
        let theme = Theme {
            name: format!("Kheru {name}"),
            colors,
            fonts: FontScheme {
                name: format!("Kheru {name}"),
                major: FontSet::latin(&heading),
                minor: FontSet::latin(&body),
            },
            shadow: match &spec.effects.shadow {
                Some(s) => crate::values::shadow_of(s, Some(Shadow::soft())),
                None => Some(Shadow::soft()),
            },
        };

        // Sizes are designed for a slide of 960 by 540 points and scaled.
        let (sx, sy) = (size.width / 960.0, size.height / 540.0);
        let scale = scale_of(sx, sy);
        let r = |x: f64, y: f64, w: f64, h: f64| Rect::new(x * sx, y * sy, w * sx, h * sy);
        let pt = |v: f64| scaled(v, scale);
        let accent = Color::scheme(SchemeColor::Accent(1));

        // Large coloured areas carry white or dark text, whichever reads better.
        let accent_rgb = theme.colors.accents[0];
        // Colours of its own can make a light theme dark, and the other way
        // round. The first "light" slot is the background in both.
        let (ground, words) = (theme.colors.lt1, theme.colors.dk1);
        let dark = if contrast(ground, words) >= 3.0 {
            luminance(ground) < luminance(words)
        } else {
            luminance(ground) < 0.2
        };
        let dark_text = if dark {
            theme.colors.lt1
        } else {
            theme.colors.dk1
        };
        let on_panel = if contrast([255, 255, 255], accent_rgb) >= contrast(dark_text, accent_rgb) {
            Color::rgb(255, 255, 255)
        } else {
            Color::rgb(dark_text[0], dark_text[1], dark_text[2])
        };

        let title_levels = single(FontRef::Heading, pt(28.0), true, ink(), Align::Left);
        let title = ph(
            PhKind::Title,
            0,
            "Title",
            r(54.0, 38.0, 852.0, 72.0),
            title_levels.clone(),
            VAlign::Top,
        );
        let body_ph = ph(
            PhKind::Body,
            1,
            "Content",
            r(54.0, 124.0, 852.0, 354.0),
            body_levels(scale, ink()),
            VAlign::Top,
        );
        let small = |align| single(FontRef::Body, pt(10.0), false, muted(), align);
        let footers = vec![
            ph(
                PhKind::Footer,
                11,
                "Footer",
                r(54.0, 500.0, 520.0, 20.0),
                small(Align::Left),
                VAlign::Middle,
            ),
            ph(
                PhKind::Date,
                10,
                "Date",
                r(590.0, 500.0, 200.0, 20.0),
                small(Align::Right),
                VAlign::Middle,
            ),
            ph(
                PhKind::SlideNumber,
                12,
                "Slide Number",
                r(806.0, 500.0, 100.0, 20.0),
                small(Align::Right),
                VAlign::Middle,
            ),
        ];
        let bar = |x: f64, y: f64, w: f64, h: f64, color: Color| {
            Shape::block("Accent", r(x, y, w, h), Geometry::rect(), color)
        };
        let titled = |kind: Layout, name: &str, type_attr: &'static str, extra: Vec<PhDef>| {
            let mut placeholders = vec![title.clone()];
            placeholders.extend(extra);
            LayoutDef {
                kind,
                name: name.to_owned(),
                type_attr,
                placeholders,
                background: None,
                decor: Vec::new(),
                footer: true,
                ink: ink(),
                part: None,
                mapped: None,
            }
        };
        let (left, right) = (r(54.0, 124.0, 414.0, 354.0), r(492.0, 124.0, 414.0, 354.0));
        let head = |idx: u32, x: f64| {
            ph(
                PhKind::Body,
                idx,
                "Heading",
                r(x, 124.0, 414.0, 30.0),
                single(FontRef::Body, pt(16.0), true, accent, Align::Left),
                VAlign::Bottom,
            )
        };
        let body_at = |idx: u32, name: &str, frame: Rect| {
            ph(
                PhKind::Body,
                idx,
                name,
                frame,
                body_levels(scale, ink()),
                VAlign::Top,
            )
        };

        let mut layouts = Vec::new();

        // Title: large text on the left, a coloured panel on the right.
        layouts.push(LayoutDef {
            kind: Layout::Title,
            name: "Title".into(),
            type_attr: "title",
            placeholders: vec![
                ph(
                    PhKind::CenterTitle,
                    0,
                    "Title",
                    r(54.0, 130.0, 590.0, 170.0),
                    single(FontRef::Heading, pt(44.0), true, ink(), Align::Left),
                    VAlign::Bottom,
                ),
                ph(
                    PhKind::SubTitle,
                    1,
                    "Subtitle",
                    r(54.0, 316.0, 590.0, 90.0),
                    no_markers(single(FontRef::Body, pt(20.0), false, muted(), Align::Left)),
                    VAlign::Top,
                ),
            ],
            background: None,
            decor: pattern(&|x, y, side| r(x, y, side, side), &{
                let mut panel = bar(690.0, 0.0, 270.0, 540.0, accent);
                panel.name = "Panel".into();
                panel
            }),
            footer: false,
            ink: ink(),
            part: None,
            mapped: None,
        });

        // Section: the whole slide in the accent colour. In a dark theme that
        // would be a bright slide in a dark presentation, so there it stays
        // dark, with the accent colour at its side and under the title.
        let ground = theme.colors.lt1;
        let stays_dark = dark && contrast(theme.colors.dk1, ground) >= 3.0;
        let (own_ink, own_soft) = if stays_dark {
            (ink(), muted())
        } else {
            (on_panel, on_panel.with_alpha(0.8))
        };
        let side = |w: f64| {
            let mut side = bar(0.0, 0.0, w, 540.0, accent);
            side.name = "Side".into();
            side
        };
        layouts.push(LayoutDef {
            kind: Layout::Section,
            name: "Section".into(),
            type_attr: "secHead",
            placeholders: vec![
                ph(
                    PhKind::Title,
                    0,
                    "Title",
                    r(54.0, 150.0, 780.0, 150.0),
                    single(FontRef::Heading, pt(38.0), true, own_ink, Align::Left),
                    VAlign::Bottom,
                ),
                ph(
                    PhKind::Body,
                    1,
                    "Subtitle",
                    r(54.0, if stays_dark { 332.0 } else { 314.0 }, 780.0, 80.0),
                    no_markers(single(
                        FontRef::Body,
                        pt(18.0),
                        false,
                        own_soft,
                        Align::Left,
                    )),
                    VAlign::Top,
                ),
            ],
            background: (!stays_dark).then_some(accent),
            decor: if stays_dark {
                vec![side(28.0), bar(54.0, 312.0, 96.0, 4.0, accent)]
            } else {
                Vec::new()
            },
            footer: false,
            ink: own_ink,
            part: None,
            mapped: None,
        });

        // Statement: one sentence, large, on the quiet background.
        layouts.push(LayoutDef {
            kind: Layout::Statement,
            name: "Statement".into(),
            type_attr: "obj",
            placeholders: vec![
                ph(
                    PhKind::Title,
                    0,
                    "Title",
                    r(54.0, 110.0, 800.0, 210.0),
                    single(FontRef::Heading, pt(46.0), true, ink(), Align::Left),
                    VAlign::Bottom,
                ),
                ph(
                    PhKind::Body,
                    1,
                    "Subtitle",
                    r(54.0, 338.0, 800.0, 110.0),
                    no_markers(single(FontRef::Body, pt(20.0), false, muted(), Align::Left)),
                    VAlign::Top,
                ),
            ],
            background: None,
            decor: Vec::new(),
            footer: true,
            ink: ink(),
            part: None,
            mapped: None,
        });

        layouts.push(titled(Layout::Text, "Text", "obj", vec![body_ph.clone()]));
        layouts.push(titled(
            Layout::TwoColumns,
            "Two columns",
            "twoObj",
            vec![body_at(1, "Left", left), body_at(2, "Right", right)],
        ));
        layouts.push(titled(
            Layout::Comparison,
            "Comparison",
            "twoTxTwoObj",
            vec![
                head(1, 54.0),
                body_at(2, "Left", r(54.0, 162.0, 414.0, 316.0)),
                head(3, 492.0),
                body_at(4, "Right", r(492.0, 162.0, 414.0, 316.0)),
            ],
        ));

        // Picture: text on the left, the picture over the full height on the right.
        let mut picture = titled(
            Layout::Picture,
            "Picture",
            "picTx",
            vec![
                body_at(1, "Content", r(54.0, 124.0, 400.0, 354.0)),
                ph(
                    PhKind::Picture,
                    2,
                    "Picture",
                    r(492.0, 0.0, 468.0, 540.0),
                    single(FontRef::Body, pt(14.0), false, muted(), Align::Center),
                    VAlign::Middle,
                ),
            ],
        );
        picture.placeholders[0].frame = r(54.0, 38.0, 400.0, 72.0);
        picture.footer = false;
        layouts.push(picture);

        // Quote: large words, the speaker below.
        let quote_mark = {
            let style = chars(FontRef::Heading, pt(150.0), true, accent);
            let level = LevelStyle {
                chars: style.clone(),
                para: plain_para(Align::Left),
            };
            let mut s = Shape::new(
                "Quotation mark",
                r(48.0, 78.0, 140.0, 150.0),
                ShapeKind::Text(Box::new(TextShape {
                    text: Text {
                        paras: vec![Para {
                            level: 0,
                            depth: 0,
                            style: level.para.clone(),
                            runs: vec![Run {
                                kind: RunKind::Text,
                                text: "\u{201C}".into(),
                                style,
                                link: None,
                            }],
                            base: other_level(scale),
                        }],
                        insets: [0.0; 4],
                        fit: crate::model::Fit::Report,
                        ..Text::empty()
                    },
                    ph: None,
                    inherit_frame: false,
                    geometry: Geometry::rect(),
                    fill: None,
                    line: None,
                    effects: None,
                })),
            );
            s.decorative = true;
            s.alt = Some(String::new());
            s
        };
        let mut kicker = single(FontRef::Body, pt(13.0), true, muted(), Align::Left);
        kicker[0].chars.upper = true;
        kicker[0].chars.tracking = 1.0;
        layouts.push(LayoutDef {
            kind: Layout::Quote,
            name: "Quote".into(),
            type_attr: "obj",
            placeholders: vec![
                ph(
                    PhKind::Title,
                    0,
                    "Title",
                    r(54.0, 40.0, 852.0, 30.0),
                    kicker,
                    VAlign::Top,
                ),
                ph(
                    PhKind::Body,
                    1,
                    "Quote",
                    r(54.0, 176.0, 800.0, 200.0),
                    no_markers(single(
                        FontRef::Heading,
                        pt(32.0),
                        false,
                        ink(),
                        Align::Left,
                    )),
                    VAlign::Top,
                ),
                ph(
                    PhKind::Body,
                    2,
                    "Speaker",
                    r(54.0, 396.0, 800.0, 70.0),
                    no_markers(single(FontRef::Body, pt(16.0), false, muted(), Align::Left)),
                    VAlign::Top,
                ),
            ],
            background: None,
            decor: vec![quote_mark],
            footer: true,
            ink: ink(),
            part: None,
            mapped: None,
        });

        let object = |kind: PhKind, name: &str| {
            ph(
                kind,
                1,
                name,
                r(54.0, 124.0, 852.0, 354.0),
                single(FontRef::Body, pt(14.0), false, muted(), Align::Center),
                VAlign::Middle,
            )
        };
        layouts.push(titled(
            Layout::Chart,
            "Chart",
            "chart",
            vec![object(PhKind::Chart, "Chart")],
        ));
        layouts.push(titled(
            Layout::Table,
            "Table",
            "tbl",
            vec![object(PhKind::Table, "Table")],
        ));
        layouts.push(titled(
            Layout::TitleOnly,
            "Title only",
            "titleOnly",
            Vec::new(),
        ));

        // Closing: like a section.
        layouts.push(LayoutDef {
            kind: Layout::Closing,
            name: "Closing".into(),
            type_attr: "obj",
            placeholders: vec![
                ph(
                    PhKind::Title,
                    0,
                    "Title",
                    r(54.0, 150.0, 780.0, 150.0),
                    single(FontRef::Heading, pt(40.0), true, own_ink, Align::Left),
                    VAlign::Bottom,
                ),
                ph(
                    PhKind::Body,
                    1,
                    "Text",
                    r(54.0, 314.0, 780.0, 150.0),
                    no_markers(single(
                        FontRef::Body,
                        pt(18.0),
                        false,
                        own_soft,
                        Align::Left,
                    )),
                    VAlign::Top,
                ),
            ],
            background: (!stays_dark).then_some(accent),
            decor: if stays_dark {
                vec![side(14.0)]
            } else {
                Vec::new()
            },
            footer: false,
            ink: own_ink,
            part: None,
            mapped: None,
        });

        layouts.push(LayoutDef {
            kind: Layout::Blank,
            name: "Blank".into(),
            type_attr: "blank",
            placeholders: Vec::new(),
            background: None,
            decor: Vec::new(),
            footer: false,
            ink: ink(),
            part: None,
            mapped: None,
        });

        Self {
            name,
            size,
            shadow: theme.shadow,
            theme,
            dark,
            title,
            body: body_ph,
            other: other_level(scale),
            code_font,
            footers,
            layouts: Arc::new(layouts),
            tokens: Tokens {
                margin: 54.0 * sx,
                gap: 24.0 * sx,
                radius: 8.0 * scale,
                scale,
                card_shadow: spec.effects.cards,
            },
            panel: accent,
            on_panel,
            color_map: Vec::new(),
            mapped: Vec::new(),
            turned: None,
            others: Vec::new(),
            place: 1,
            unusable: Vec::new(),
        }
        .with_turned()
    }
}

/// The panel of the title slide: quarter circles in tints of the accent
/// colour, laid like tiles. `at` places a tile by its corner and its side.
fn pattern(at: &dyn Fn(f64, f64, f64) -> Rect, panel: &Shape) -> Vec<Shape> {
    use kheru_ooxml::drawing::{MID_SITES, Path, PathCommand};
    let accent = Color::scheme(SchemeColor::Accent(1));
    // Which corner the circle is drawn around, and its tint: above zero
    // lighter, below darker.
    let tiles: [[(u8, f64); 2]; 4] = [
        [(2, 0.18), (3, -0.22)],
        [(0, -0.22), (1, 0.34)],
        [(1, 0.34), (2, -0.22)],
        [(3, -0.22), (0, 0.18)],
    ];
    const SIDE: f64 = 135.0;
    const UNIT: i64 = 100_000;
    let mut out = vec![panel.clone()];
    for (row, pair) in tiles.iter().enumerate() {
        for (col, (corner, tint)) in pair.iter().enumerate() {
            // The corner, and the angle the arc begins with from there.
            let (x, y, from) = match corner {
                0 => (0, 0, 0),
                1 => (UNIT, 0, 90),
                2 => (UNIT, UNIT, 180),
                _ => (0, UNIT, 270),
            };
            let first = match corner {
                0 => (UNIT, 0),
                1 => (UNIT, UNIT),
                2 => (0, UNIT),
                _ => (0, 0),
            };
            let quarter = Path {
                w: UNIT,
                h: UNIT,
                fill: true,
                stroke: false,
                commands: vec![
                    PathCommand::MoveTo(x, y),
                    PathCommand::LineTo(first.0, first.1),
                    PathCommand::ArcTo(UNIT, UNIT, from * 60_000, 90 * 60_000),
                    PathCommand::Close,
                ],
            };
            let color = if *tint > 0.0 {
                accent.lighter(*tint)
            } else {
                accent.darker(-tint)
            };
            out.push(Shape::block(
                "Pattern",
                at(690.0 + SIDE * col as f64, SIDE * row as f64, SIDE),
                Geometry::Custom(vec![quarter], MID_SITES),
                color,
            ));
        }
    }
    out
}

/// The style of text outside placeholders.
pub fn other_level(scale: f64) -> LevelStyle {
    LevelStyle {
        chars: chars(FontRef::Body, scaled(18.0, scale), false, ink()),
        para: plain_para(Align::Left),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_side_by_side_are_read_from_the_left() {
        // In templates two boxes of one row seldom start at exactly the
        // same height; the left one still comes first.
        let mut problems = Vec::new();
        let d = Design::builtin(&ThemeParts::default(), SlideSize::default(), &mut problems);
        let mut layout = d.layouts[d.layout(Layout::TwoColumns)].clone();
        let xs = |l: &LayoutDef| -> Vec<f64> { l.bodies().iter().map(|b| b.frame.x).collect() };
        let before = xs(&layout);
        assert!(before.len() >= 2 && before[0] < before[1], "{before:?}");
        let left = layout
            .placeholders
            .iter_mut()
            .find(|p| p.frame.x == before[0] && p.ph.kind == PhKind::Body)
            .unwrap();
        left.frame.y += 0.01;
        assert_eq!(xs(&layout), before);
        // Rows that are really below each other stay rows.
        let rows = d.layouts[d.layout(Layout::Comparison)].bodies();
        assert!(rows[0].frame.y < rows[2].frame.y && rows[0].frame.x < rows[1].frame.x);
    }

    #[test]
    fn every_theme_builds_and_reads_well() {
        for name in THEMES {
            let mut problems = Vec::new();
            let spec = ThemeParts {
                base: Some((*name).to_owned()),
                ..ThemeParts::default()
            };
            let d = Design::builtin(&spec, SlideSize::default(), &mut problems);
            assert!(problems.is_empty(), "{name}: {problems:?}");
            // Text on the background and on coloured panels is readable.
            let bg = d.slot(SchemeColor::Bg1);
            assert!(contrast(d.slot(SchemeColor::Tx1), bg) >= 12.0, "{name}");
            assert!(contrast(d.rgb_over(&muted(), bg), bg) >= 4.5, "{name}");
            assert!(
                contrast(d.rgb(&d.on_panel), d.rgb(&d.panel)) >= 4.5,
                "{name}"
            );
            // Every purpose finds a layout.
            for kind in [
                Layout::Title,
                Layout::Numbers,
                Layout::Team,
                Layout::Quote,
                Layout::Closing,
            ] {
                assert!(d.layout(kind) < d.layouts.len());
            }
            assert_eq!(d.layouts[d.layout(Layout::Numbers)].kind, Layout::TitleOnly);
            assert_eq!(d.body.levels.len(), 9);
        }
    }

    #[test]
    fn an_unknown_theme_is_reported_and_colours_can_be_changed() {
        let mut problems = Vec::new();
        let spec = ThemeParts {
            base: Some("midnigt".into()),
            ..ThemeParts::default()
        };
        Design::builtin(&spec, SlideSize::default(), &mut problems);
        assert_eq!(
            problems[0].hint.as_deref(),
            Some("did you mean \"midnight\"?")
        );

        let mut problems = Vec::new();
        let mut spec = ThemeParts::default();
        spec.colors.accent1 = Some(crate::values::Paint(Color::rgb(0xFF, 0xEE, 0x00)));
        spec.colors.accent2 = Some(crate::values::Paint(Color::scheme(SchemeColor::Tx1)));
        let d = Design::builtin(&spec, SlideSize::default(), &mut problems);
        assert_eq!(d.theme.colors.accents[0], [0xFF, 0xEE, 0x00]);
        // Yellow needs dark text.
        assert_ne!(d.on_panel, Color::rgb(255, 255, 255));
        assert_eq!(problems.len(), 1);
    }

    #[test]
    fn sizes_follow_the_slide_but_stay_readable() {
        // The slide the design was drawn for.
        assert!((scale_of(1.0, 1.0) - 1.0).abs() < 1e-9);
        // 4:3 and A4 landscape.
        assert!((scale_of(0.75, 1.0) - 0.9375).abs() < 1e-9);
        assert!(scale_of(841.89 / 960.0, 595.28 / 540.0) > 1.0);
        // Portrait: nearly the sizes of landscape, not half of them.
        let portrait = scale_of(540.0 / 960.0, 960.0 / 540.0);
        assert!((0.85..=1.0).contains(&portrait), "{portrait}");
        // A low banner shrinks with its height.
        assert!(scale_of(1.5, 0.5) <= 0.625 + 1e-9);
        // Small text does not fall below what can be read.
        assert_eq!(scaled(10.0, 0.7), 10.0);
        assert_eq!(scaled(8.0, 0.7), 8.0);
        assert_eq!(scaled(20.0, 0.7), 14.0);
        assert_eq!(scaled(20.0, 1.5), 30.0);
    }

    #[test]
    fn content_avoids_a_page_of_decoration() {
        let mut problems = Vec::new();
        let mut d = Design::builtin(&ThemeParts::default(), SlideSize::default(), &mut problems);
        let table = d.layout(Layout::Numbers);
        assert_eq!(d.layouts[table].kind, Layout::TitleOnly);
        for l in Arc::make_mut(&mut d.layouts) {
            if l.kind == Layout::TitleOnly {
                l.placeholders[0].frame.y = 400.0;
            }
        }
        assert_eq!(d.layouts[d.layout(Layout::Numbers)].kind, Layout::Text);
        // Who asks for that page gets it.
        assert_eq!(
            d.layouts[d.layout(Layout::TitleOnly)].kind,
            Layout::TitleOnly
        );
    }

    #[test]
    fn layouts_scale_with_the_slide() {
        let mut problems = Vec::new();
        let size = SlideSize {
            width: 720.0,
            height: 540.0,
        };
        let d = Design::builtin(&ThemeParts::default(), size, &mut problems);
        assert!(d.content().right() <= 720.0 - d.tokens.margin + 0.01);
        for l in d.layouts.iter() {
            for p in &l.placeholders {
                assert!(
                    p.frame.right() <= 720.01 && p.frame.bottom() <= 540.01,
                    "{}",
                    l.name
                );
            }
        }
    }
}
