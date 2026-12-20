//! Slides as they are laid out: every shape with its place and full style.
//!
//! The scene sits between the model and the file. The layout fills it, the
//! checks read it, and the writers turn it into a PPTX or a picture. It
//! knows nothing of JSON and nothing of XML.

use std::cell::Cell;

use kheru_ooxml::chart::Chart;
use kheru_ooxml::chartex::TreeChart;
use kheru_ooxml::color::Color;
use kheru_ooxml::drawing::{Effects, Fill, Geometry, Line, Path, PathCommand};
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
    /// The sound or film the picture stands for.
    pub play: Option<Box<crate::media::Play>>,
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
    /// Whether the last row is a footer, such as a total.
    pub footer: bool,
    /// The placeholder the table fills, if any.
    pub ph: Option<Ph>,
}

/// What a shape is.
#[derive(Debug, Clone, PartialEq)]
pub enum ShapeKind {
    /// Text, a filled shape, or both.
    Text(Box<TextShape>),
    /// A picture.
    Picture(Box<PictureShape>),
    /// A table.
    Table(TableShape),
    /// A chart, and the placeholder it fills, if any.
    Chart(Box<Chart>, Option<Ph>),
    /// A line from the top left to the bottom right of the frame, or
    /// mirrored.
    Line {
        /// The line.
        line: Box<Line>,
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

/// How much work may still be done to find out what lies below a point of
/// the slide. Outlines are looked at as exactly as that allows.
pub(crate) struct Work(Cell<usize>, Cell<bool>);

impl Work {
    /// Enough for every slide a person can read.
    pub(crate) fn new() -> Self {
        Self::of(10_000_000)
    }

    /// So many steps.
    pub(crate) fn of(steps: usize) -> Self {
        Self(Cell::new(steps), Cell::new(false))
    }

    /// Takes the steps if there are enough of them left.
    pub(crate) fn take(&self, steps: usize) -> bool {
        let enough = self.0.get() >= steps;
        if enough {
            self.spend(steps);
        } else {
            self.1.set(true);
        }
        enough
    }

    /// Whether more was asked for than was left.
    pub(crate) fn fell_short(&self) -> bool {
        self.1.get()
    }

    fn spend(&self, steps: usize) -> bool {
        let left = self.0.get();
        self.0.set(left.saturating_sub(steps));
        if left < steps {
            self.1.set(true);
        }
        left >= steps
    }
}

/// Whether a point lies inside a path that fills `frame`.
fn inside(path: &Path, frame: &Rect, x: f64, y: f64, work: &Work) -> bool {
    // The point in the units of the path; a path without a width or a
    // height covers nothing.
    if path.w <= 0 || path.h <= 0 || frame.w <= 0.0 || frame.h <= 0.0 {
        return false;
    }
    let px = (x - frame.x) / frame.w * path.w as f64;
    let py = (y - frame.y) / frame.h * path.h as f64;
    let at = |x: i64, y: i64| (x as f64, y as f64);
    let mut odd = false;
    let mut cross = |a: (f64, f64), b: (f64, f64)| {
        if (a.1 > py) != (b.1 > py) && px < a.0 + (py - a.1) / (b.1 - a.1) * (b.0 - a.0) {
            odd = !odd;
        }
    };
    let (mut start, mut last) = ((0.0, 0.0), (0.0, 0.0));
    for c in &path.commands {
        // What goes on too long is told by its box alone.
        if !work.spend(1) {
            return true;
        }
        match *c {
            PathCommand::MoveTo(x, y) => {
                cross(last, start);
                (start, last) = (at(x, y), at(x, y));
            }
            PathCommand::LineTo(x, y) => {
                cross(last, at(x, y));
                last = at(x, y);
            }
            PathCommand::QuadTo(a, b, x, y) => {
                let (c, end) = (at(a, b), at(x, y));
                curve(last, c, c, end, (px, py), work, &mut cross);
                last = end;
            }
            PathCommand::CubicTo(a, b, c, d, x, y) => {
                let end = at(x, y);
                curve(last, at(a, b), at(c, d), end, (px, py), work, &mut cross);
                last = end;
            }
            // Only the box of an arc is known here.
            PathCommand::ArcTo(..) => return true,
            PathCommand::Close => {
                cross(last, start);
                last = start;
            }
        }
    }
    cross(last, start);
    odd
}

/// A curve as a few straight steps, or as one where the ray to the right of
/// the point cannot meet it more than that.
fn curve(
    a: (f64, f64),
    b: (f64, f64),
    c: (f64, f64),
    d: (f64, f64),
    (px, py): (f64, f64),
    work: &Work,
    step: &mut impl FnMut((f64, f64), (f64, f64)),
) {
    const STEPS: u32 = 8;
    let all = [a, b, c, d];
    if all.iter().all(|p| p.1 > py) || all.iter().all(|p| p.1 <= py) || all.iter().all(|p| p.0 < px)
    {
        step(a, d);
        return;
    }
    work.spend(STEPS as usize);
    let mut last = a;
    for i in 1..=STEPS {
        let t = f64::from(i) / f64::from(STEPS);
        let u = 1.0 - t;
        let (p, q, r, s) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        let next = (
            p * a.0 + q * b.0 + r * c.0 + s * d.0,
            p * a.1 + q * b.1 + r * c.1 + s * d.1,
        );
        step(last, next);
        last = next;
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
    /// Whether left and right, and whether top and bottom are swapped,
    /// before the shape is turned.
    pub flip: (bool, bool),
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
    /// Whether the shape is the lines of an icon.
    pub icon: bool,
    /// For an icon that is laid over a line of the shape before it: the
    /// paragraph it stands in. It does what that paragraph does.
    pub rides: Option<u32>,
    /// Shadow, glow and the like of a line, a group or a table. What is
    /// text or a picture has its own.
    pub finish: Option<Effects>,
    /// For a sound or a film: its bookmarks, each with its name and the
    /// thousandth of a second it stands at.
    pub clip: Option<Vec<(String, u32)>>,
    /// For a group: the chart it is a drawing of. Programs that know the
    /// kind of the chart show the chart, others the drawing.
    pub chart: Option<Box<TreeChart>>,
    /// For the group of a diagram: what it was drawn from.
    pub(crate) origin: Option<Box<crate::redraw::Origin>>,
}

impl Shape {
    /// Whether PowerPoint cannot turn it: tables and charts, also the newer
    /// ones, which come with a drawing for other programs.
    pub(crate) fn is_stiff(&self) -> bool {
        self.chart.is_some() || matches!(self.kind, ShapeKind::Table(_) | ShapeKind::Chart(..))
    }

    /// Whether the area of the shape holds a point of the slide: by its
    /// outline where that is an ellipse, a diamond or one of its own, by
    /// its frame for other presets.
    pub(crate) fn covers(&self, x: f64, y: f64, work: &Work) -> bool {
        let f = &self.frame;
        let (cx, cy) = (f.x + f.w / 2.0, f.y + f.h / 2.0);
        let (sin, cos) = (-self.rotate).to_radians().sin_cos();
        let (dx, dy) = (x - cx, y - cy);
        let (dx, dy) = (dx * cos - dy * sin, dx * sin + dy * cos);
        let (dx, dy) = (
            if self.flip.0 { -dx } else { dx },
            if self.flip.1 { -dy } else { dy },
        );
        if dx.abs() > f.w / 2.0 || dy.abs() > f.h / 2.0 {
            return false;
        }
        let ShapeKind::Text(t) = &self.kind else {
            return true;
        };
        // How far out the point lies, where 1 is the edge of the frame.
        let (ax, ay) = (
            dx.abs() / (f.w / 2.0).max(1e-9),
            dy.abs() / (f.h / 2.0).max(1e-9),
        );
        match &t.geometry {
            Geometry::Preset("ellipse", _) => ax * ax + ay * ay <= 1.0,
            Geometry::Preset("diamond", _) => ax + ay <= 1.0,
            Geometry::Preset(..) | Geometry::Held(_) => true,
            Geometry::Custom(paths, _) => paths
                .iter()
                .any(|p| p.fill && inside(p, f, cx + dx, cy + dy, work)),
        }
    }

    /// A shape with the usual settings.
    pub fn new(name: &str, frame: Rect, kind: ShapeKind) -> Self {
        Self {
            named: false,
            name: name.to_owned(),
            alt: None,
            frame,
            rotate: 0.0,
            flip: (false, false),
            path: String::new(),
            kind,
            link: None,
            part_of: None,
            decorative: false,
            unseen: false,
            mark: None,
            effects: Vec::new(),
            item: None,
            icon: false,
            rides: None,
            finish: None,
            clip: None,
            chart: None,
            origin: None,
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
    /// Whether the author chose the place.
    pub placed: bool,
    /// The answers.
    pub replies: Vec<Remark>,
    /// Whether the matter is settled.
    pub settled: bool,
}

/// A slide, laid out.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneSlide {
    /// The slide master, as `Design::master` counts them.
    pub master: usize,
    /// The layout, as an index into the layouts of that master.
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
    /// The bitmap of it, if it is an SVG.
    pub background_bitmap: Option<usize>,
    /// Whether the slide has the colours of its design turned around.
    pub turned: bool,
    /// Whether what the layout draws is left out.
    pub bare: bool,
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

#[cfg(test)]
mod tests {
    use super::*;
    use kheru_ooxml::drawing::MID_SITES;

    #[test]
    fn work_that_was_not_done_is_known() {
        let work = Work::of(10);
        assert!(work.take(9) && !work.fell_short());
        assert!(!work.take(2) && work.fell_short());
        assert!(work.take(1));
    }

    fn shape(geometry: Geometry, rotate: f64) -> Shape {
        let text = TextShape {
            text: Text::empty(),
            ph: None,
            inherit_frame: false,
            geometry,
            fill: None,
            line: None,
            effects: None,
        };
        let frame = Rect::new(100.0, 100.0, 80.0, 40.0);
        let mut s = Shape::new("S", frame, ShapeKind::Text(Box::new(text)));
        s.rotate = rotate;
        s
    }

    #[test]
    fn a_shape_covers_its_outline_and_not_its_box() {
        let corner = (103.0, 103.0);
        let rect = shape(Geometry::rect(), 0.0);
        assert!(
            rect.covers(corner.0, corner.1, &Work::new())
                && !rect.covers(99.0, 120.0, &Work::new())
        );
        for name in ["ellipse", "diamond"] {
            let s = shape(Geometry::Preset(name, Vec::new()), 0.0);
            assert!(
                s.covers(140.0, 120.0, &Work::new()) && !s.covers(corner.0, corner.1, &Work::new())
            );
        }
        // Turned by a quarter it stands upright around the same middle.
        let turned = shape(Geometry::rect(), 90.0);
        assert!(
            turned.covers(140.0, 155.0, &Work::new()) && !turned.covers(105.0, 120.0, &Work::new())
        );
        // The half below the line from the top left to the bottom right,
        // left open: an area is closed all the same.
        let commands = vec![
            PathCommand::MoveTo(0, 0),
            PathCommand::CubicTo(250, 250, 750, 750, 1000, 1000),
            PathCommand::LineTo(0, 1000),
        ];
        let path = |fill| Path {
            w: 1000,
            h: 1000,
            fill,
            stroke: true,
            commands: commands.clone(),
        };
        let own = shape(Geometry::Custom(vec![path(true)], MID_SITES), 0.0);
        assert!(own.covers(110.0, 135.0, &Work::new()) && !own.covers(170.0, 105.0, &Work::new()));
        let open = shape(Geometry::Custom(vec![path(false)], MID_SITES), 0.0);
        assert!(!open.covers(110.0, 135.0, &Work::new()));
    }
}
