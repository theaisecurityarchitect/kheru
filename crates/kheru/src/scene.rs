//! Slides as they are laid out: every shape with its place and full style.
//!
//! The scene sits between the model and the file. The layout fills it, the
//! checks read it, and the writers turn it into a PPTX or a picture. It
//! knows nothing of JSON and nothing of XML.

use kheru_ooxml::chart::Chart;
use kheru_ooxml::color::Color;
use kheru_ooxml::drawing::{Effects, Fill, Geometry, Line};
use kheru_ooxml::image::Info;

use crate::model::Mask;
use crate::motion::{Effect, Shift};
use crate::text::{LinkTarget, Text};

/// A rectangle in points from the top left corner of the slide.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    /// The left edge.
    pub x: f64,
    /// The top edge.
    pub y: f64,
    /// The width.
    pub w: f64,
    /// The height.
    pub h: f64,
}

impl Rect {
    /// A rectangle.
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    /// The right edge.
    pub fn right(&self) -> f64 {
        self.x + self.w
    }

    /// The bottom edge.
    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }

    /// The rectangle made smaller by `d` on every side.
    pub fn inset(&self, d: f64) -> Self {
        Self::new(
            self.x + d,
            self.y + d,
            (self.w - 2.0 * d).max(0.0),
            (self.h - 2.0 * d).max(0.0),
        )
    }

    /// The area both rectangles cover.
    pub fn overlap(&self, other: &Self) -> f64 {
        let w = self.right().min(other.right()) - self.x.max(other.x);
        let h = self.bottom().min(other.bottom()) - self.y.max(other.y);
        if w > 0.0 && h > 0.0 { w * h } else { 0.0 }
    }

    /// Cuts `n` equal columns with a gap between them.
    pub fn columns(&self, n: usize, gap: f64) -> Vec<Self> {
        self.split_columns(&vec![1.0; n.max(1)], gap)
    }

    /// Cuts columns of the given relative widths with a gap between them.
    pub fn split_columns(&self, weights: &[f64], gap: f64) -> Vec<Self> {
        let n = weights.len().max(1);
        let total: f64 = weights.iter().map(|w| w.max(0.0)).sum();
        let room = (self.w - gap * (n as f64 - 1.0)).max(0.0);
        let mut x = self.x;
        weights
            .iter()
            .map(|w| {
                let share = if total > 0.0 {
                    w.max(0.0) / total
                } else {
                    1.0 / n as f64
                };
                let r = Self::new(x, self.y, room * share, self.h);
                x += r.w + gap;
                r
            })
            .collect()
    }

    /// Cuts `n` equal rows with a gap between them.
    pub fn rows(&self, n: usize, gap: f64) -> Vec<Self> {
        let n = n.max(1);
        let h = (self.h - gap * (n as f64 - 1.0)).max(0.0) / n as f64;
        (0..n)
            .map(|i| Self::new(self.x, self.y + (h + gap) * i as f64, self.w, h))
            .collect()
    }
}

/// The kind of a placeholder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PhKind {
    /// The title of a slide.
    Title,
    /// The title of a title slide.
    CenterTitle,
    /// The subtitle of a title slide.
    SubTitle,
    /// Text.
    Body,
    /// A picture.
    Picture,
    /// A chart.
    Chart,
    /// A table.
    Table,
    /// The date in the footer.
    Date,
    /// The footer text.
    Footer,
    /// The slide number.
    SlideNumber,
}

impl PhKind {
    /// The value of the `type` attribute; `None` for the default (an object).
    pub fn type_name(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::CenterTitle => "ctrTitle",
            Self::SubTitle => "subTitle",
            Self::Body => "body",
            Self::Picture => "pic",
            Self::Chart => "chart",
            Self::Table => "tbl",
            Self::Date => "dt",
            Self::Footer => "ftr",
            Self::SlideNumber => "sldNum",
        }
    }
}

/// A reference to a placeholder of the layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Ph {
    /// The kind.
    pub kind: PhKind,
    /// The index that ties the shape to the layout's placeholder.
    pub idx: u32,
    /// Written without a type: a placeholder for any content, as templates
    /// have them.
    pub bare: bool,
}

/// A shape that holds text, with or without a visible outline.
#[derive(Debug, Clone, PartialEq)]
pub struct TextShape {
    /// The text.
    pub text: Text,
    /// The placeholder the shape fills, if any.
    pub ph: Option<Ph>,
    /// Whether the shape takes its place from the placeholder.
    pub inherit_frame: bool,
    /// The outline.
    pub geometry: Geometry,
    /// The fill.
    pub fill: Option<Fill>,
    /// The line around it.
    pub line: Option<Line>,
    /// Shadow, glow and soft edges.
    pub effects: Option<Effects>,
}

/// A picture.
#[derive(Debug, Clone, PartialEq)]
pub struct PictureShape {
    /// The picture, as an index into the scene's media.
    pub media: usize,
    /// For an SVG: a bitmap of it for programs that cannot show SVG.
    pub fallback: Option<usize>,
    /// What is cut off at the left, top, right and bottom, as fractions.
    pub crop: [f64; 4],
    /// The outline the picture is cut to.
    pub mask: Mask,
    /// How opaque the picture is, from 0 to 1.
    pub opacity: f64,
    /// A border.
    pub line: Option<Line>,
    /// Shadow, glow and soft edges.
    pub effects: Option<Effects>,
    /// The placeholder the picture fills, if any.
    pub ph: Option<Ph>,
}

/// A cell of a table.
#[derive(Debug, Clone, PartialEq)]
pub struct TableCell {
    /// The text.
    pub text: Text,
    /// How many columns the cell covers.
    pub colspan: u32,
    /// How many rows the cell covers.
    pub rowspan: u32,
    /// Covered by a cell to the left.
    pub merged_across: bool,
    /// Covered by a cell above.
    pub merged_down: bool,
    /// The fill.
    pub fill: Option<Fill>,
    /// The borders: left, right, top, bottom.
    pub borders: [Option<Line>; 4],
}

/// A table.
#[derive(Debug, Clone, PartialEq)]
pub struct TableShape {
    /// The widths of the columns in points.
    pub columns: Vec<f64>,
    /// The rows: height in points and cells.
    pub rows: Vec<(f64, Vec<TableCell>)>,
    /// Whether the first row is a header.
    pub header: bool,
    /// The placeholder the table fills, if any.
    pub ph: Option<Ph>,
}

/// What a shape is.
#[derive(Debug, Clone, PartialEq)]
pub enum ShapeKind {
    /// Text, a filled shape, or both.
    Text(Box<TextShape>),
    /// A picture.
    Picture(PictureShape),
    /// A table.
    Table(TableShape),
    /// A chart, and the placeholder it fills, if any.
    Chart(Box<Chart>, Option<Ph>),
    /// A line from the top left to the bottom right of the frame, or
    /// mirrored.
    Line {
        /// The line.
        line: Line,
        /// The way it takes: a preset such as `line` or `bentConnector3`.
        preset: &'static str,
        /// Runs from the right to the left.
        flip_h: bool,
        /// Runs from the bottom to the top.
        flip_v: bool,
        /// Where a line with corners or a curve turns, in
        /// hundred-thousandths of its way, when that is not the middle.
        bend: Option<i64>,
        /// The shapes the start and the end are attached to: the mark of
        /// the shape and the number of its connection point.
        ends: [Option<(u32, u32)>; 2],
    },
    /// Shapes that are moved and sized as one.
    Group(Vec<Shape>),
}

/// All shapes below `shapes` that are not groups, in the order of the file.
pub fn flat<'a>(shapes: &'a [Shape], out: &mut Vec<&'a Shape>) {
    for shape in shapes {
        match &shape.kind {
            ShapeKind::Group(inner) => flat(inner, out),
            _ => out.push(shape),
        }
    }
}

/// A shape on a slide.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// The name shown in the selection pane.
    pub name: String,
    /// Whether the author gave the name: it is then written as it is,
    /// without a number, so that the shape can be found by it.
    pub named: bool,
    /// The description for people who cannot see the shape. An empty
    /// description marks decoration.
    pub alt: Option<String>,
    /// Where the shape is.
    pub frame: Rect,
    /// Clockwise rotation in degrees.
    pub rotate: f64,
    /// The JSON Pointer of the element the shape comes from.
    pub path: String,
    /// What the shape is.
    pub kind: ShapeKind,
    /// A link on the whole shape.
    pub link: Option<LinkTarget>,
    /// Whether the shape belongs to a composed element (a card, a badge), so
    /// that it may overlap its siblings without a warning.
    pub part_of: Option<usize>,
    /// Whether the shape is decoration that carries no content.
    pub decorative: bool,
    /// Whether the shape is kept above the slide on purpose: it is read
    /// out and names the slide, but is not seen.
    pub unseen: bool,
    /// A number lines use to say that they are attached to this shape.
    pub mark: Option<u32>,
    /// What the shape does when the slide is presented.
    pub effects: Vec<Effect>,
    /// Which item of a composed element the shape belongs to (a figure,
    /// a step of a timeline, a row of a status), so that the items can
    /// come one after the other.
    pub item: Option<u32>,
}

impl Shape {
    /// A shape with the usual settings.
    pub fn new(name: &str, frame: Rect, kind: ShapeKind) -> Self {
        Self {
            named: false,
            name: name.to_owned(),
            alt: None,
            frame,
            rotate: 0.0,
            path: String::new(),
            kind,
            link: None,
            part_of: None,
            decorative: false,
            unseen: false,
            mark: None,
            effects: Vec::new(),
            item: None,
        }
    }

    /// A rectangle or other outline of one colour, as decoration.
    pub fn block(name: &str, frame: Rect, geometry: Geometry, color: Color) -> Self {
        let mut s = Self::new(
            name,
            frame,
            ShapeKind::Text(Box::new(TextShape {
                text: Text::empty(),
                ph: None,
                inherit_frame: false,
                geometry,
                fill: Some(Fill::Solid(color)),
                line: Some(Line::none()),
                effects: None,
            })),
        );
        s.decorative = true;
        s.alt = Some(String::new());
        s
    }

    /// The text of the shape, if it holds any.
    pub fn text(&self) -> Option<&Text> {
        match &self.kind {
            ShapeKind::Text(t) => Some(&t.text),
            _ => None,
        }
    }
}

/// A picture handed over by the caller, checked and ready to embed.
#[derive(Debug, Clone, PartialEq)]
pub struct Media {
    /// The bytes.
    pub data: Vec<u8>,
    /// Format and size.
    pub info: Info,
}

/// What somebody says about a slide.
#[derive(Debug, Clone, PartialEq)]
pub struct Remark {
    /// The text.
    pub text: String,
    /// The name of who says it.
    pub author: String,
    /// The initials of who says it.
    pub initials: String,
    /// When, as `2026-01-31T12:00:00Z`.
    pub date: Option<String>,
}

/// A comment on a slide.
#[derive(Debug, Clone, PartialEq)]
pub struct Comment {
    /// What is said, by whom and when.
    pub remark: Remark,
    /// Where its mark sits, in points from the top left of the slide.
    pub at: (f64, f64),
    /// The answers.
    pub replies: Vec<Remark>,
}

/// A slide, laid out.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneSlide {
    /// The layout, as an index into the design's layouts.
    pub layout: usize,
    /// The shapes, back to front.
    pub shapes: Vec<Shape>,
    /// The speaker notes.
    pub notes: Option<Text>,
    /// The comments.
    pub comments: Vec<Comment>,
    /// The background, if it differs from the layout's.
    pub background: Option<Fill>,
    /// A picture behind everything.
    pub background_picture: Option<usize>,
    /// Skipped when presenting.
    pub hidden: bool,
    /// How the slide appears.
    pub transition: Option<Shift>,
    /// A section that starts here.
    pub section: Option<String>,
    /// The title as plain text, for the outline and for checks.
    pub title: String,
    /// The JSON Pointer of the slide.
    pub path: String,
}
