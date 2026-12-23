//! Diagrams: Iteru reads and lays them out, this part turns what it drew
//! into shapes that can be changed in PowerPoint.
//!
//! A node becomes a shape that holds its text. A connection becomes a line
//! that is attached to both nodes where a connector of PowerPoint takes
//! nearly the same way, and an outline of its own where it does not. The
//! colours are those of the theme, unless the diagram names its own.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use iteru::geom::Color as Dot;
use iteru::scene::{Anchor as TextAnchor, Geom, Item, Role, Scene, Seg, Stroke, TextLine};
use kheru_ooxml::color::{Color, Rgb, SchemeColor, contrast};
use kheru_ooxml::drawing::{Fill, Geometry, Line, LineEnd, MID_SITES};
use kheru_ooxml::units::Emu;
use serde_json::{Map, Value, json};

use crate::curve::{PathItem, Point};
use crate::decode::{Cx, Decode, Defs};
use crate::draw::{Anchor, Routed, geometry_of, outward, point_on, route, set_part, sites_of};
use crate::layout::{Builder, rounded};
use crate::model::{Align, DiagramEl, Fit, Route, Side, VAlign};
use crate::scene::{PictureShape, Rect, Shape, ShapeKind, TextShape, Work};
use crate::text::{LinkTarget, Para, Run, RunKind, Text};

/// A link with what is shown when pointing at it.
type LinkText = (LinkTarget, Option<String>);

/// Marks of nodes start here, far from those of the lines of the author.
const FIRST_MARK: u32 = 1 << 24;
/// How far a connector may stray from the way Iteru drew, in its units.
const STRAY: f64 = 22.0;
/// The size of normal text Iteru draws with, in its own units.
const TEXT: f64 = 16.0;
/// How much larger than other text that of a diagram may be where the slide
/// has room for it.
pub(crate) const MOST_ZOOM: f64 = 1.5;

/// What a diagram is made from: the Mermaid notation, or the same as JSON.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DiagramSource(pub String);

impl Decode for DiagramSource {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::String(s) => Some(Self(s.clone())),
            Value::Object(map) => {
                // Inside a presentation the version need not be said again.
                let mut map = map.clone();
                map.entry("iteru").or_insert(json!(1));
                Some(Self(Value::Object(map).to_string()))
            }
            other => {
                cx.expected("a diagram: Mermaid text, or an object", other);
                None
            }
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        defs.named("DiagramSource", |_| {
            json!({
                "description": "A diagram in the Mermaid notation, such as \"flowchart LR\\n  A[Order] --> B{In stock?}\", or as the JSON of Iteru. Flowcharts, sequence, class, state, entity relationship, requirement, block and C4 diagrams, Gantt and pie charts, XY, quadrant and radar charts, timelines, user journeys, mind maps, git graphs, kanban boards, packets, treemaps and sankey diagrams, architecture, event modeling, railroad, use case, Cynefin, Ishikawa, Venn and Wardley diagrams, swimlanes, agent flows, tree views, ZenUML, and data given as JSON or YAML.",
                "type": ["string", "object"]
            })
        })
    }
}

/// A diagram as the body of a slide: its source, or the whole element.
#[derive(Debug, Clone, PartialEq)]
pub struct DiagramShort(
    pub DiagramEl,
    /// Whether it was given as a text alone.
    pub bool,
);

impl Decode for DiagramShort {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::String(_) => Some(Self(
                DiagramEl {
                    source: DiagramSource::decode(v, cx)?,
                    ..DiagramEl::default()
                },
                true,
            )),
            other => DiagramEl::decode(other, cx).map(|e| Self(e, false)),
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        json!({ "anyOf": [{ "type": "string" }, DiagramEl::schema(defs)] })
    }
}

/// The colours a diagram names in its source, as far as they are written
/// the usual ways: `#f80`, `#ff8800` and by name.
fn named_colors(source: &str) -> BTreeSet<Rgb> {
    source
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '#'))
        .filter(|w| w.len() <= 24)
        .filter_map(|w| Dot::parse(w.get(w.rfind('#').unwrap_or(0)..)?))
        .map(|c| [c.r, c.g, c.b])
        .collect()
}

/// The text shown when pointing at a link, if it can be written.
fn tooltip(text: Option<String>) -> Option<String> {
    let text = text?.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty() && text.len() <= 255).then_some(text)
}

/// The colours of a diagram: which colour of the theme each one stands for.
struct Palette(Vec<(Rgb, Color)>);

impl Palette {
    fn find(&self, c: Dot) -> Color {
        let color = self
            .0
            .iter()
            .find(|(rgb, _)| *rgb == [c.r, c.g, c.b])
            .map_or(Color::rgb(c.r, c.g, c.b), |(_, color)| *color);
        if c.a == 255 {
            color
        } else {
            color.with_alpha(f64::from(c.a) / 255.0)
        }
    }
}

/// A node lines can be attached to.
struct Node {
    mark: u32,
    frame: Rect,
    sites: [Option<u32>; 4],
    points: [(f64, f64); 4],
    /// Whether points can be added to its sides.
    plain: bool,
    /// The points that were added, as shares of its size.
    more: Vec<(u32, u32)>,
    /// The marks at the ends of lines that lie at this node and move with
    /// it: PowerPoint has no such ends of lines.
    ends: Vec<Shape>,
}

/// An end of a connection: where its tip is, and the way into the node.
#[derive(Clone, Copy)]
struct Tip {
    at: Point,
    into: (f64, f64),
}

/// The length of the longest mark at the end of a line, in units of Iteru.
const MARK: f64 = 32.0;

/// Turns the things of a scene into shapes.
struct Drawing<'b> {
    /// The place of the diagram, and points per unit of the scene.
    x: f64,
    y: f64,
    zoom: f64,
    /// What the text is made smaller by, so that a wider font fits.
    squeeze: f64,
    colors: &'b Palette,
    /// The look of text that says nothing else.
    style: crate::text::LevelStyle,
    path: &'b str,
    nodes: BTreeMap<String, Node>,
    /// The mark of the next node.
    next_mark: u32,
    /// The points of nodes that are joined by a line already.
    joined: BTreeSet<[(u32, u32); 2]>,
    /// Pieces of outlines, to be counted against the limit.
    pieces: usize,
    /// Where among the pictures of the presentation each one of the scene is
    /// kept, by its place in the memory.
    pictures: &'b BTreeMap<usize, usize>,
}

/// Where a picture of the scene is in the memory.
fn place_of(picture: &iteru::picture::Picture) -> usize {
    std::ptr::from_ref(picture) as usize
}

/// All pictures of a scene.
fn pictures_of<'s>(items: &'s [Item], out: &mut Vec<&'s iteru::picture::Picture>) {
    for item in items {
        match item {
            Item::Shape(s) => out.extend(&s.picture),
            Item::Group(g) => pictures_of(&g.items, out),
            Item::Text(_) => {}
        }
    }
}

fn add(a: Point, b: Point, t: f64) -> Point {
    Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

/// Points along a path, close enough to tell how it runs.
fn along(items: &[PathItem]) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::new();
    for item in items {
        match *item {
            PathItem::Move(p) | PathItem::Line(p) => {
                if let (PathItem::Line(_), Some(&last)) = (item, out.last()) {
                    out.extend((1..8).map(|i| add(last, p, f64::from(i) / 8.0)));
                }
                out.push(p);
            }
            PathItem::Cubic(a, b, c) => {
                let from = out.last().copied().unwrap_or(a);
                for i in 1..=8 {
                    let t = f64::from(i) / 8.0;
                    let (p, q, r) = (add(from, a, t), add(a, b, t), add(b, c, t));
                    out.push(add(add(p, q, t), add(q, r, t), t));
                }
            }
            PathItem::Close => {}
        }
    }
    out
}

/// The way a routed connector takes, as points on the slide.
fn way_of(r: &Routed) -> Option<Vec<Point>> {
    let turn = r.bend.map_or(0.5, |b| b as f64 / 1.0e5);
    let at = |x: f64, y: f64| {
        let x = if r.flip_h { 1.0 - x } else { x };
        let y = if r.flip_v { 1.0 - y } else { y };
        point_on(r.frame, r.rotate, (x, y))
    };
    let items = match r.preset {
        "line" | "straightConnector1" => {
            vec![PathItem::Move(at(0.0, 0.0)), PathItem::Line(at(1.0, 1.0))]
        }
        "bentConnector3" => vec![
            PathItem::Move(at(0.0, 0.0)),
            PathItem::Line(at(turn, 0.0)),
            PathItem::Line(at(turn, 1.0)),
            PathItem::Line(at(1.0, 1.0)),
        ],
        "bentConnector2" => vec![
            PathItem::Move(at(0.0, 0.0)),
            PathItem::Line(at(1.0, 0.0)),
            PathItem::Line(at(1.0, 1.0)),
        ],
        "curvedConnector3" => vec![
            PathItem::Move(at(0.0, 0.0)),
            PathItem::Cubic(at(turn / 2.0, 0.0), at(turn, 0.25), at(turn, 0.5)),
            PathItem::Cubic(at(turn, 0.75), at((turn + 1.0) / 2.0, 1.0), at(1.0, 1.0)),
        ],
        "curvedConnector2" => vec![
            PathItem::Move(at(0.0, 0.0)),
            PathItem::Cubic(at(0.5, 0.0), at(1.0, 0.5), at(1.0, 1.0)),
        ],
        _ => return None,
    };
    Some(along(&items))
}

/// How far a point lies from a line through points.
fn distance(p: Point, way: &[Point]) -> f64 {
    way.windows(2)
        .map(|w| {
            let (dx, dy) = (w[1].x - w[0].x, w[1].y - w[0].y);
            let long = dx * dx + dy * dy;
            let t = if long > 0.0 {
                (((p.x - w[0].x) * dx + (p.y - w[0].y) * dy) / long).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let q = add(w[0], w[1], t);
            (p.x - q.x).hypot(p.y - q.y)
        })
        .fold(f64::INFINITY, f64::min)
}

/// The box around points.
fn bounds(points: impl Iterator<Item = Point>) -> Option<Rect> {
    points
        .map(|p| (p.x, p.y, p.x, p.y))
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
        .map(|(l, t, r, b)| Rect::new(l, t, r - l, b - t))
}

/// All points an outline names, those that only pull at a curve included.
fn named_points(items: &[PathItem]) -> Vec<Point> {
    items
        .iter()
        .flat_map(|i| match *i {
            PathItem::Move(p) | PathItem::Line(p) => vec![p],
            PathItem::Cubic(a, b, c) => vec![a, b, c],
            PathItem::Close => Vec::new(),
        })
        .collect()
}

/// Whether an outline comes back to where it started.
fn is_closed(items: &[PathItem]) -> bool {
    if items.contains(&PathItem::Close) {
        return true;
    }
    let points = along(items);
    match (points.first(), points.last()) {
        (Some(a), Some(b)) => points.len() > 2 && (a.x - b.x).hypot(a.y - b.y) < 0.5,
        _ => false,
    }
}

/// An arrowhead of two strokes.
const OPEN: LineEnd = LineEnd {
    kind: "arrow",
    size: "med",
};

/// Moves an outline point by point. None if that cannot be done.
fn moved(geom: &mut Geom, to: &dyn Fn(iteru::geom::Point) -> iteru::geom::Point) -> Option<()> {
    match geom {
        Geom::Line { from, to: end } => {
            *from = to(*from);
            *end = to(*end);
        }
        Geom::Polyline { points } | Geom::Polygon { points } => {
            points.iter_mut().for_each(|p| *p = to(*p));
        }
        Geom::Path { segments } => {
            for s in segments {
                *s = match *s {
                    Seg::Move(p) => Seg::Move(to(p)),
                    Seg::Line(p) => Seg::Line(to(p)),
                    Seg::Quad(a, p) => Seg::Quad(to(a), to(p)),
                    Seg::Cubic(a, b, p) => Seg::Cubic(to(a), to(b), to(p)),
                    Seg::Close => Seg::Close,
                };
            }
        }
        Geom::Ellipse { center, rx, ry } if (*rx - *ry).abs() < 0.01 => *center = to(*center),
        Geom::Ellipse { .. } | Geom::Rect { .. } => return None,
    }
    Some(())
}

/// Whether the corners are those of a diamond standing in its box.
fn is_diamond(p: &[Point]) -> bool {
    let Some(r) = bounds(p.iter().copied()).filter(|_| p.len() == 4) else {
        return false;
    };
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let near = |a: Point, x: f64, y: f64| (a.x - x).abs() < 0.5 && (a.y - y).abs() < 0.5;
    [(cx, r.y), (r.right(), cy), (cx, r.bottom()), (r.x, cy)]
        .iter()
        .all(|(x, y)| p.iter().any(|a| near(*a, *x, *y)))
}

impl Drawing<'_> {
    fn at(&self, p: iteru::geom::Point) -> Point {
        Point::new(self.x + p.x * self.zoom, self.y + p.y * self.zoom)
    }

    fn frame(&self, r: iteru::geom::Rect) -> Rect {
        Rect::new(
            self.x + r.x * self.zoom,
            self.y + r.y * self.zoom,
            r.w * self.zoom,
            r.h * self.zoom,
        )
    }

    fn line(&self, stroke: Option<&Stroke>) -> Line {
        let Some(s) = stroke.filter(|s| s.thickness > 0.0) else {
            return Line::none();
        };
        // A hairline does not show on a projector.
        let width = (s.thickness * self.zoom).clamp(0.75, 100.0);
        let mut line = Line::solid(self.colors.find(s.paint), Emu::from_pt(width));
        line.dash = s.pattern().first().map(|on| {
            let long = on / s.thickness.max(0.1);
            if long <= 1.5 {
                "sysDot"
            } else if long <= 3.5 {
                "sysDash"
            } else {
                "dash"
            }
        });
        if s.round {
            line.cap = Some("rnd");
        }
        line
    }

    /// An outline as the pieces of a path on the slide.
    fn items(&self, geom: &Geom) -> Vec<PathItem> {
        let mut out = Vec::new();
        let corners = |points: &[iteru::geom::Point], out: &mut Vec<PathItem>| {
            for (i, p) in points.iter().enumerate() {
                let p = self.at(*p);
                out.push(if i == 0 {
                    PathItem::Move(p)
                } else {
                    PathItem::Line(p)
                });
            }
        };
        match geom {
            Geom::Line { from, to } => corners(&[*from, *to], &mut out),
            Geom::Polyline { points } => corners(points, &mut out),
            Geom::Polygon { points } => {
                corners(points, &mut out);
                out.push(PathItem::Close);
            }
            Geom::Path { segments } => {
                let mut last = Point::ZERO;
                for s in segments {
                    let (item, end) = match *s {
                        Seg::Move(p) => (PathItem::Move(self.at(p)), self.at(p)),
                        Seg::Line(p) => (PathItem::Line(self.at(p)), self.at(p)),
                        Seg::Quad(c, p) => {
                            let (c, p) = (self.at(c), self.at(p));
                            let third = 2.0 / 3.0;
                            (PathItem::Cubic(add(last, c, third), add(p, c, third), p), p)
                        }
                        Seg::Cubic(a, b, p) => (
                            PathItem::Cubic(self.at(a), self.at(b), self.at(p)),
                            self.at(p),
                        ),
                        Seg::Close => (PathItem::Close, last),
                    };
                    out.push(item);
                    last = end;
                }
            }
            Geom::Rect { .. } | Geom::Ellipse { .. } => {}
        }
        out
    }

    /// A shape without text.
    fn shape(&mut self, s: &iteru::scene::Shape) -> Option<Shape> {
        let line = self.line(s.stroke.as_ref());
        let fill = s
            .fill
            .filter(|c| c.a > 0)
            .map_or(Fill::None, |c| Fill::Solid(self.colors.find(c)));
        if line == Line::none() && fill == Fill::None {
            return None;
        }
        let (frame, geometry) = match &s.geom {
            Geom::Rect {
                x,
                y,
                width,
                height,
                radius,
            } => {
                let frame = self.frame(iteru::geom::Rect::new(*x, *y, *width, *height));
                let geometry = if *radius > 0.0 {
                    rounded(frame, radius * self.zoom)
                } else {
                    Geometry::rect()
                };
                (frame, geometry)
            }
            Geom::Ellipse { center, rx, ry } => (
                self.frame(iteru::geom::Rect::new(
                    center.x - rx,
                    center.y - ry,
                    rx * 2.0,
                    ry * 2.0,
                )),
                Geometry::Preset("ellipse", Vec::new()),
            ),
            other => {
                let items = self.items(other);
                let points = along(&items);
                // A line that is straight is written as one.
                if let (Some(&a), Some(&b)) = (points.first(), points.last())
                    && fill == Fill::None
                    && !is_closed(&items)
                    && points.iter().all(|p| distance(*p, &[a, b]) < 0.3)
                {
                    return Some(self.straight(a, b, line));
                }
                self.outline(&items)?
            }
        };
        Some(self.text_shape(frame, geometry, fill, line))
    }

    /// The picture that fills a box, stretched to it.
    fn picture(&self, s: &iteru::scene::Shape) -> Option<Shape> {
        let (
            picture,
            Geom::Rect {
                x,
                y,
                width,
                height,
                ..
            },
        ) = (s.picture.as_ref()?, &s.geom)
        else {
            return None;
        };
        let media = *self.pictures.get(&place_of(picture))?;
        let mut frame = self.frame(iteru::geom::Rect::new(*x, *y, *width, *height));
        // A photo may be stored on its side; office programs do not turn it
        // by themselves.
        let (flip, rotate) = match picture.turn() {
            2 => ((true, false), 0.0),
            3 => ((false, false), 180.0),
            4 => ((false, true), 0.0),
            5 => ((true, false), 270.0),
            6 => ((false, false), 90.0),
            7 => ((true, false), 90.0),
            8 => ((false, false), 270.0),
            _ => ((false, false), 0.0),
        };
        if picture.turn() >= 5 {
            let (cx, cy) = (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
            frame = Rect::new(cx - frame.h / 2.0, cy - frame.w / 2.0, frame.h, frame.w);
        }
        let mut shape = Shape::new(
            "Picture",
            frame,
            ShapeKind::Picture(Box::new(PictureShape {
                media,
                fallback: None,
                crop: [0.0; 4],
                mask: crate::model::Mask::None,
                opacity: 1.0,
                line: None,
                effects: None,
                ph: None,
                play: None,
            })),
        );
        (shape.flip, shape.rotate) = (flip, rotate);
        shape.path = self.path.to_owned();
        shape.alt = Some(String::new());
        shape.decorative = true;
        Some(shape)
    }

    /// The frame and the geometry of an outline.
    fn outline(&mut self, items: &[PathItem]) -> Option<(Rect, Geometry)> {
        self.pieces += items.len();
        let frame = bounds(named_points(items).into_iter())?;
        let corners = named_points(items);
        if is_closed(items) && items.len() == 5 && is_diamond(&corners) {
            return Some((frame, Geometry::Preset("diamond", Vec::new())));
        }
        let origin = Point::new(frame.x, frame.y);
        let geometry = geometry_of(items, origin, (frame.w, frame.h), frame);
        Some((frame, geometry))
    }

    fn text_shape(&self, frame: Rect, geometry: Geometry, fill: Fill, line: Line) -> Shape {
        let mut shape = Shape::new(
            "Shape",
            frame,
            ShapeKind::Text(Box::new(TextShape {
                text: Text {
                    anchor: VAlign::Middle,
                    fit: Fit::Report,
                    wrap: false,
                    insets: [0.0; 4],
                    ..Text::empty()
                },
                ph: None,
                inherit_frame: false,
                geometry,
                fill: Some(fill),
                line: Some(line),
                effects: None,
            })),
        );
        shape.path = self.path.to_owned();
        shape.alt = Some(String::new());
        shape.decorative = true;
        shape
    }

    fn straight(&self, a: Point, b: Point, line: Line) -> Shape {
        let free = |at| Anchor { at, side: None };
        let r = route(free(a), free(b), Route::Straight, false);
        self.connector(&r, line, [None, None])
    }

    fn connector(&self, r: &Routed, line: Line, ends: [Option<(u32, u32)>; 2]) -> Shape {
        let mut shape = Shape::new(
            "Line",
            r.frame,
            ShapeKind::Line {
                line: Box::new(line),
                preset: r.preset,
                flip_h: r.flip_h,
                flip_v: r.flip_v,
                bend: r.bend,
                ends,
            },
        );
        shape.rotate = r.rotate;
        shape.path = self.path.to_owned();
        shape.alt = Some(String::new());
        shape.decorative = true;
        shape
    }

    /// Lines of text as paragraphs of one text.
    fn paragraphs(&self, lines: &[&TextLine], link: Option<&LinkText>) -> Vec<Para> {
        let step = match lines {
            [a, b, ..] => Some((b.y - a.y) / (a.size.max(1.0) * 1.2)),
            _ => None,
        };
        lines
            .iter()
            .map(|l| {
                let mut style = self.style.para.clone();
                style.align = match l.anchor {
                    TextAnchor::Start => Align::Left,
                    TextAnchor::Middle => Align::Center,
                    TextAnchor::End => Align::Right,
                };
                style.before = 0.0;
                style.after = 0.0;
                style.leading = step.map_or(1.0, |s| s.clamp(0.8, 2.0));
                let runs = l
                    .runs
                    .iter()
                    .map(|r| {
                        let mut chars = self.style.chars.clone();
                        let size = l.size * self.zoom * self.squeeze;
                        chars.size = (size * 2.0).floor().max(2.0) / 2.0;
                        chars.color = self.colors.find(r.color);
                        chars.bold = r.bold;
                        chars.italic = r.italic;
                        chars.underline = r.underline;
                        chars.strike = r.strike;
                        Run {
                            kind: RunKind::Text,
                            text: r.text.clone(),
                            style: chars,
                            link: link.cloned(),
                        }
                    })
                    .collect();
                Para {
                    level: 0,
                    depth: 0,
                    style,
                    runs,
                    base: self.style.clone(),
                }
            })
            .collect()
    }

    /// Text that stands by itself.
    fn text_box(&self, lines: &[&TextLine], link: Option<&LinkText>) -> Option<Shape> {
        let first = lines.first()?;
        let mut upright = Vec::new();
        for l in lines {
            let mut l = (*l).clone();
            l.rotate = 0.0;
            upright.push(l.bounds());
        }
        let all = upright.iter().copied().reduce(|a, b| a.union(&b))?;
        let mut frame = self.frame(all);
        if first.rotate != 0.0 {
            // Turned around its anchor point, not around its middle.
            let pivot = self.at(iteru::geom::Point::new(first.x, first.y));
            let (sin, cos) = first.rotate.to_radians().sin_cos();
            let (dx, dy) = (
                frame.x + frame.w / 2.0 - pivot.x,
                frame.y + frame.h / 2.0 - pivot.y,
            );
            let (cx, cy) = (pivot.x + dx * cos - dy * sin, pivot.y + dx * sin + dy * cos);
            frame = Rect::new(cx - frame.w / 2.0, cy - frame.h / 2.0, frame.w, frame.h);
        }
        let mut shape = self.text_shape(frame, Geometry::rect(), Fill::None, Line::none());
        shape.rotate = first.rotate;
        self.put(&mut shape, self.paragraphs(lines, link));
        Some(shape)
    }

    /// Puts text into a shape, which is then read out.
    fn put(&self, shape: &mut Shape, paras: Vec<Para>) {
        let ShapeKind::Text(t) = &mut shape.kind else {
            return;
        };
        t.text.paras = paras;
        if t.text.is_blank() {
            return;
        }
        let name: String = t
            .text
            .plain()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        shape.name = name.chars().take(60).collect();
        shape.alt = None;
        shape.decorative = false;
    }

    /// The shapes of a group that is not a connection.
    fn members(&mut self, items: &[Item], link: Option<&LinkText>, out: &mut Vec<Shape>) {
        let from = out.len();
        let mut texts: Vec<&TextLine> = Vec::new();
        for item in items {
            match item {
                Item::Shape(s) => {
                    // Text that came before lies below what follows.
                    self.texts(std::mem::take(&mut texts), from, link, out);
                    out.extend(self.shape(s));
                    out.extend(self.picture(s));
                }
                Item::Text(t) => texts.push(t),
                Item::Group(g) => {
                    self.texts(std::mem::take(&mut texts), from, link, out);
                    self.group(g, out);
                }
            }
        }
        self.texts(texts, from, link, out);
    }

    /// Lines of text: into the shape they stand in the middle of, or into
    /// boxes of their own, those that stand below each other in one.
    fn texts(
        &self,
        texts: Vec<&TextLine>,
        from: usize,
        link: Option<&LinkText>,
        out: &mut Vec<Shape>,
    ) {
        let texts: Vec<&TextLine> = texts
            .into_iter()
            .filter(|t| t.runs.iter().any(|r| !r.text.trim().is_empty()))
            .collect();
        let mut rest = &texts[..];
        while let Some(first) = rest.first() {
            let same = rest
                .windows(2)
                .take_while(|w| {
                    let step = w[1].y - w[0].y;
                    w[0].rotate == 0.0
                        && w[1].rotate == 0.0
                        && w[0].anchor == w[1].anchor
                        && (w[0].x - w[1].x).abs() < 0.5
                        && (w[0].size - w[1].size).abs() < 0.1
                        && step > 0.0
                        && step < first.size * 1.9
                })
                .count()
                + 1;
            let (block, after) = rest.split_at(same);
            rest = after;
            if block
                .iter()
                .all(|l| l.anchor == TextAnchor::Middle && l.rotate == 0.0)
                && let Some(all) = block.iter().map(|l| l.bounds()).reduce(|a, b| a.union(&b))
            {
                let at = self.frame(all);
                let (cx, cy) = (at.x + at.w / 2.0, at.y + at.h / 2.0);
                // The shape drawn last is the one the text lies on.
                let host = out[from..].iter_mut().rev().find(|s| {
                    let f = s.frame;
                    matches!(&s.kind, ShapeKind::Text(t)
                        if t.text.paras.is_empty() && (t.fill != Some(Fill::None) || t.line != Some(Line::none())))
                        && f.x <= at.x + 1.0
                        && f.right() >= at.right() - 1.0
                        && f.y <= at.y + 1.0
                        && f.bottom() >= at.bottom() - 1.0
                });
                if let Some(host) = host {
                    let f = host.frame;
                    let (dx, dy) = (cx - (f.x + f.w / 2.0), cy - (f.y + f.h / 2.0));
                    // Near the middle it is the text of the shape. Far from
                    // it, as in the title of a frame, it stands by itself.
                    if dx.abs() < 1.0 && dy.abs() < f.h * 0.2 {
                        self.put(host, self.paragraphs(block, link));
                        if let ShapeKind::Text(t) = &mut host.kind {
                            t.text.insets[1] = (dy * 2.0).max(0.0);
                            t.text.insets[3] = (-dy * 2.0).max(0.0);
                        }
                        continue;
                    }
                }
            }
            out.extend(self.text_box(block, link));
        }
    }

    fn group(&mut self, g: &iteru::scene::Group, out: &mut Vec<Shape>) {
        if g.role == Role::Edge {
            self.edge(g, out);
            return;
        }
        let link = g
            .link
            .as_ref()
            .map(|url| -> LinkText { (LinkTarget::Url(url.clone()), g.tooltip.clone()) });
        let mut inner = Vec::new();
        self.members(&g.items, link.as_ref(), &mut inner);
        if g.role == Role::Node
            && let Some(id) = &g.id
            && !self.nodes.contains_key(id)
        {
            self.remember(id, &mut inner);
        }
        if inner.len() > 1 && matches!(g.role, Role::Node | Role::Note) {
            let part = out.len();
            let name = inner
                .iter()
                .find(|s| !s.decorative)
                .map_or_else(|| "Node".to_owned(), |s| s.name.clone());
            if let Some(frame) = crate::draw::around(&inner) {
                let mut shape = Shape::new(&name, frame, ShapeKind::Group(inner));
                shape.path = self.path.to_owned();
                shape.part_of = Some(part);
                out.push(shape);
            }
        } else {
            out.append(&mut inner);
        }
    }

    /// Remembers the largest shape of a node: lines are attached to it.
    fn remember(&mut self, id: &str, shapes: &mut [Shape]) {
        let area = |s: &Shape| s.frame.w * s.frame.h;
        let Some(host) = shapes
            .iter_mut()
            .filter(|s| {
                matches!(s.kind, ShapeKind::Text(_) | ShapeKind::Picture(_)) && s.rotate == 0.0
            })
            .max_by(|a, b| area(a).total_cmp(&area(b)))
        else {
            return;
        };
        let (mut sites, mut points) = match &host.kind {
            ShapeKind::Text(t) => sites_of(&t.geometry, host.frame),
            _ => sites_of(&Geometry::rect(), host.frame),
        };
        crate::draw::mirrored(host.flip, &mut sites, &mut points);
        let plain = host.flip == (false, false)
            && matches!(&host.kind, ShapeKind::Text(t) if t.geometry == Geometry::rect());
        let mark = self.next_mark;
        self.next_mark += 1;
        host.mark = Some(mark);
        self.nodes.insert(
            id.to_owned(),
            Node {
                mark,
                frame: host.frame,
                sites,
                points,
                plain,
                more: Vec::new(),
                ends: Vec::new(),
            },
        );
    }

    /// Where a way that stops short of a node, to leave room for a mark,
    /// would reach it.
    fn tip(&self, items: &[PathItem], end: usize, node: &Node) -> Option<Tip> {
        // The points that pull at a curve tell the direction at its ends.
        let way = named_points(items);
        let n = way.len();
        let get = |i: usize| {
            way.get(if end == 0 { i } else { n.checked_sub(i + 1)? })
                .copied()
        };
        let last = get(0)?;
        let far = |p: Point| (last.x - p.x).hypot(last.y - p.y);
        let before = (1..n).filter_map(get).find(|p| far(*p) > 0.01)?;
        let long = far(before);
        let into = ((last.x - before.x) / long, (last.y - before.y) / long);
        let f = node.frame;
        // The way to each side of the frame, and the first that is met.
        let ahead = [
            (f.x, into.0, last.x),
            (f.right(), into.0, last.x),
            (f.y, into.1, last.y),
            (f.bottom(), into.1, last.y),
        ]
        .into_iter()
        .enumerate()
        .filter(|(_, (_, d, _))| d.abs() > 1.0e-6)
        .map(|(i, (side, d, from))| (i, (side - from) / d))
        .filter(|(i, t)| {
            let (x, y) = (last.x + into.0 * t, last.y + into.1 * t);
            let on = if *i < 2 {
                y >= f.y - 0.5 && y <= f.bottom() + 0.5
            } else {
                x >= f.x - 0.5 && x <= f.right() + 0.5
            };
            on && *t > -2.0 * self.zoom && *t < MARK * self.zoom
        })
        .map(|(_, t)| t)
        .min_by(f64::total_cmp)?;
        Some(Tip {
            at: Point::new(last.x + into.0 * ahead, last.y + into.1 * ahead),
            into,
        })
    }

    /// The point of a node for a line that ends there: on a rectangle where
    /// it is, or the middle of the side if that is `near`; else one that is
    /// near. With its number and side.
    fn hold(node: &Node, tip: Tip, zoom: f64, near: f64) -> Option<(Point, u32, Side)> {
        let f = node.frame;
        let away = [
            (Side::Top, tip.at.y - f.y),
            (Side::Right, f.right() - tip.at.x),
            (Side::Bottom, f.bottom() - tip.at.y),
            (Side::Left, tip.at.x - f.x),
        ];
        if !node.plain || f.w <= 0.0 || f.h <= 0.0 {
            return (0..4)
                .filter_map(|k| Some((point_on(f, 0.0, node.points[k]), node.sites[k]?, away[k].0)))
                .map(|found| (found, (found.0.x - tip.at.x).hypot(found.0.y - tip.at.y)))
                .filter(|(_, far)| *far < STRAY * zoom)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(found, _)| found);
        }
        // The side it lies on; at a corner the one the line runs against.
        let against = |s: Side| match s {
            Side::Top => tip.into.1,
            Side::Bottom => -tip.into.1,
            Side::Left => tip.into.0,
            _ => -tip.into.0,
        };
        let (side, _) = away
            .into_iter()
            .filter(|(_, d)| d.abs() < 1.0)
            .max_by(|a, b| against(a.0).total_cmp(&against(b.0)))?;
        let share = |v: f64| (v.clamp(0.0, 1.0) * 1.0e5).round() as u32;
        let (x, y) = (share((tip.at.x - f.x) / f.w), share((tip.at.y - f.y) / f.h));
        let middle = |v: u32, long: f64| {
            let off = (f64::from(v) / 1.0e5 - 0.5) * long;
            if off.abs() < near { 50_000 } else { v }
        };
        let (x, y) = (middle(x, f.w), middle(y, f.h));
        let spot = match side {
            Side::Top => (x, 0),
            Side::Bottom => (x, 100_000),
            Side::Left => (0, y),
            _ => (100_000, y),
        };
        let at = point_on(
            f,
            0.0,
            (f64::from(spot.0) / 1.0e5, f64::from(spot.1) / 1.0e5),
        );
        let number = match MID_SITES.iter().position(|s| *s == spot) {
            Some(i) => i,
            None => {
                MID_SITES.len()
                    + node
                        .more
                        .iter()
                        .position(|s| *s == spot)
                        .unwrap_or(node.more.len())
            }
        };
        Some((at, u32::try_from(number).ok()?, side))
    }

    /// A connector that ends exactly where Iteru ends it, with the marks at
    /// its ends put to the nodes.
    fn held(
        &mut self,
        g: &iteru::scene::Group,
        items: &[PathItem],
        line: &Line,
        marks: &[&iteru::scene::Shape],
    ) -> Option<Shape> {
        let names = [g.from.as_ref()?, g.to.as_ref()?];
        if names[0] == names[1] {
            return None;
        }
        let nodes = [self.nodes.get(names[0])?, self.nodes.get(names[1])?];
        let tips = [self.tip(items, 0, nodes[0])?, self.tip(items, 1, nodes[1])?];
        // Triangles near the middle of a side share it, as is usual where
        // several classes inherit from one.
        let triangle = |end: usize| {
            marks.iter().any(|m| {
                matches!(&m.geom, Geom::Polygon { points } if points.len() == 3)
                    && m.geom.bounds().is_some_and(|b| {
                        let p = self.at(b.center());
                        let far = |t: &Tip| (t.at.x - p.x).hypot(t.at.y - p.y);
                        far(&tips[end]) <= far(&tips[1 - end])
                    })
            })
        };
        let near = [0, 1].map(|end| if triangle(end) { 20.0 * self.zoom } else { 0.0 });
        let holds = [
            Self::hold(nodes[0], tips[0], self.zoom, near[0])?,
            Self::hold(nodes[1], tips[1], self.zoom, near[1])?,
        ];
        let anchors = holds.map(|(at, _, side)| Anchor {
            at,
            side: Some(side),
        });
        let mut whole = vec![tips[0].at];
        whole.extend(along(items));
        whole.push(tips[1].at);
        // Marks look wrong on a line that comes in at a slant, and more so
        // on one that bends away below them.
        let (dx, dy) = (holds[1].0.x - holds[0].0.x, holds[1].0.y - holds[0].0.y);
        let long = marks
            .iter()
            .filter_map(|m| Some(self.frame(m.geom.bounds()?)))
            .map(|b| {
                let reach = |t: &Tip| {
                    let x = (b.x - t.at.x).abs().max((b.right() - t.at.x).abs());
                    let y = (b.y - t.at.y).abs().max((b.bottom() - t.at.y).abs());
                    x.max(y)
                };
                reach(&tips[0]).min(reach(&tips[1]))
            })
            .fold(0.0, f64::max);
        let wrong = |r: &Routed| {
            if marks.is_empty() {
                return 0;
            }
            if r.preset == "straightConnector1" {
                return u8::from(holds.iter().any(|(_, _, side)| {
                    let (x, y) = outward(*side);
                    (x * dx + y * dy).abs() < 0.9 * dx.hypot(dy)
                }));
            }
            // How far such a curve is beside its start after the longest mark.
            let share = long / (0.75 * r.frame.w).max(1.0e-9);
            let beside = 0.75 * r.frame.h * share * share;
            if r.preset.starts_with("curved") && beside > 4.0 * self.zoom {
                1
            } else {
                0
            }
        };
        let usual =
            [Route::Elbow, Route::Curved].map(|k| route(anchors[0], anchors[1], k, true).bend);
        let uneven = |r: &Routed| r.bend.is_some() && !usual.contains(&r.bend);
        let r = [Route::Straight, Route::Elbow, Route::Curved]
            .into_iter()
            .flat_map(|kind| {
                let r = route(anchors[0], anchors[1], kind, true);
                // One that turns twice may do so elsewhere than in the middle.
                let turns: &[i64] = if r.preset.ends_with("Connector3") && r.bend.is_none() {
                    &[50, 10, 15, 20, 25, 30, 35, 40, 60, 65, 70, 75, 80, 85, 90]
                } else {
                    &[50]
                };
                turns.iter().map(move |t| Routed {
                    bend: if *t == 50 { r.bend } else { Some(t * 1000) },
                    ..r.clone()
                })
            })
            .filter_map(|r| {
                let drawn = way_of(&r).filter(|_| r.clear)?;
                let most = |from: &[Point], to: &[Point]| {
                    from.iter().map(|p| distance(*p, to)).fold(0.0, f64::max)
                };
                let off = most(&whole, &drawn).max(most(&drawn, &whole));
                Some((off, r))
            })
            .filter(|(off, _)| *off < STRAY * self.zoom)
            .min_by(|a, b| {
                (uneven(&a.1), wrong(&a.1), a.0)
                    .partial_cmp(&(uneven(&b.1), wrong(&b.1), b.0))
                    .unwrap_or(Ordering::Equal)
            })
            .map(|(_, r)| r)?;
        // The marks go to where the connector ends, the way it comes in.
        let mut put: [Vec<Shape>; 2] = [Vec::new(), Vec::new()];
        let straight = |(dx, dy): (f64, f64)| {
            let long = dx.hypot(dy).max(1.0e-9);
            (dx / long, dy / long)
        };
        let comes = if r.preset == "straightConnector1" {
            [straight((-dx, -dy)), straight((dx, dy))]
        } else {
            holds.map(|(_, _, side)| {
                let (x, y) = outward(side);
                (-x, -y)
            })
        };
        for mark in marks {
            let middle = mark.geom.bounds()?.center();
            let middle = self.at(middle);
            let far = |t: &Tip| (t.at.x - middle.x).hypot(t.at.y - middle.y);
            let end = usize::from(far(&tips[1]) < far(&tips[0]));
            if far(&tips[end]) > MARK * self.zoom {
                return None;
            }
            let (tip, now) = (tips[end], comes[end]);
            // Turned from the old direction to the new one.
            let cos = tip.into.0 * now.0 + tip.into.1 * now.1;
            let sin = tip.into.0 * now.1 - tip.into.1 * now.0;
            let to = (
                (holds[end].0.x - self.x) / self.zoom,
                (holds[end].0.y - self.y) / self.zoom,
            );
            let from = (
                (tip.at.x - self.x) / self.zoom,
                (tip.at.y - self.y) / self.zoom,
            );
            let mut mark = (*mark).clone();
            moved(&mut mark.geom, &|p| {
                let (x, y) = (p.x - from.0, p.y - from.1);
                iteru::geom::Point::new(to.0 + x * cos - y * sin, to.1 + x * sin + y * cos)
            })?;
            put[end].extend(self.shape(&mark));
        }
        let mut ends = [None; 2];
        for (i, shapes) in put.into_iter().enumerate() {
            let node = self.nodes.get_mut(names[i])?;
            let (at, number, _) = holds[i];
            if node.plain && number as usize == MID_SITES.len() + node.more.len() {
                let share = |v: f64| (v.clamp(0.0, 1.0) * 1.0e5).round() as u32;
                let f = node.frame;
                node.more
                    .push((share((at.x - f.x) / f.w), share((at.y - f.y) / f.h)));
            }
            for shape in shapes {
                let same = |s: &Shape| s.frame == shape.frame && s.kind == shape.kind;
                if !node.ends.iter().any(same) {
                    node.ends.push(shape);
                }
            }
            ends[i] = Some((node.mark, number));
        }
        Some(self.connector(&r, line.clone(), ends))
    }

    /// Gives the nodes the points and the marks of the lines that end at
    /// them.
    fn finish(&mut self, shapes: &mut Vec<Shape>) {
        for shape in shapes {
            if let ShapeKind::Group(inner) = &mut shape.kind {
                let ends: Vec<Shape> = inner.iter_mut().flat_map(|s| self.hold_on(s)).collect();
                if ends.is_empty() {
                    self.finish(inner);
                } else {
                    inner.extend(ends);
                    shape.frame = crate::draw::around(inner).unwrap_or(shape.frame);
                }
                continue;
            }
            let ends = self.hold_on(shape);
            if ends.is_empty() {
                continue;
            }
            // The node and its marks move together.
            let mut inner = vec![shape.clone()];
            inner.extend(ends);
            let frame = crate::draw::around(&inner).unwrap_or(shape.frame);
            let mut group = Shape::new(&shape.name, frame, ShapeKind::Group(inner));
            group.path.clone_from(&shape.path);
            group.part_of = shape.part_of;
            *shape = group;
        }
    }

    /// If a shape is a node: its points are added, and its marks come back.
    fn hold_on(&mut self, shape: &mut Shape) -> Vec<Shape> {
        let Some(node) = shape
            .mark
            .and_then(|m| self.nodes.values_mut().find(|n| n.mark == m))
        else {
            return Vec::new();
        };
        if let (ShapeKind::Text(t), false) = (&mut shape.kind, node.more.is_empty()) {
            t.geometry = Geometry::Held(std::mem::take(&mut node.more));
        }
        std::mem::take(&mut node.ends)
    }

    /// A connection: a connector that holds on to both nodes if one takes
    /// nearly the same way, else the outline Iteru drew.
    fn edge(&mut self, g: &iteru::scene::Group, out: &mut Vec<Shape>) {
        if self.marked(g, out) {
            return;
        }
        let mut ways = Vec::new();
        let mut heads = Vec::new();
        for item in &g.items {
            if let Item::Shape(s) = item {
                let open = s.stroke.is_some() && s.fill.is_none_or(|c| c.a == 0);
                let items = self.items(&s.geom);
                if open && !items.is_empty() && !is_closed(&items) {
                    ways.push((items, s));
                    continue;
                }
                heads.push(s);
            }
        }
        let only_shapes = g.items.len() == ways.len() + heads.len();
        if let ([(items, s)], true) = (&ways[..], only_shapes && heads.len() <= 2) {
            let mut points = along(items);
            let mut line = self.line(s.stroke.as_ref());
            let mut plain = true;
            let mut tips: [Option<Point>; 2] = [None, None];
            for head in &heads {
                match (self.arrow(head, &points), head.fill) {
                    (Some((end, tip)), Some(_)) if tips[end].is_none() => tips[end] = Some(tip),
                    _ => plain = false,
                }
            }
            if plain && points.len() > 1 {
                let mut items = items.clone();
                let arrow = Some(LineEnd {
                    kind: "triangle",
                    // PowerPoint draws the head of a thin line larger than
                    // the line asks for.
                    size: if self.zoom < 0.6 { "sm" } else { "med" },
                });
                if let Some(tip) = tips[0] {
                    line.head = arrow;
                    points.insert(0, tip);
                    if let Some(PathItem::Move(p)) = items.first().copied() {
                        items[0] = PathItem::Move(tip);
                        items.insert(1, PathItem::Line(p));
                    }
                }
                if let Some(tip) = tips[1] {
                    line.tail = arrow;
                    points.push(tip);
                    items.push(PathItem::Line(tip));
                }
                let held = self
                    .attached(g, &points, &line)
                    .or_else(|| self.held(g, &items, &line, &[]));
                if let Some(shape) = held {
                    out.push(shape);
                    return;
                }
                let (a, b) = (points[0], points[points.len() - 1]);
                if points.iter().all(|p| distance(*p, &[a, b]) < 0.3) {
                    out.push(self.straight(a, b, line));
                } else if let Some((frame, geometry)) = self.outline(&items) {
                    let mut shape = self.text_shape(frame, geometry, Fill::None, line);
                    shape.name = "Line".into();
                    out.push(shape);
                }
                return;
            }
        }
        self.members(&g.items, None, out);
    }

    /// A connection with marks at its ends that are no plain arrowheads, as
    /// in class and entity relationship diagrams. False if it was not drawn.
    fn marked(&mut self, g: &iteru::scene::Group, out: &mut Vec<Shape>) -> bool {
        let Some((Item::Shape(first), rest)) = g.items.split_first() else {
            return false;
        };
        let items = self.items(&first.geom);
        if first.fill.is_some_and(|c| c.a > 0) || items.is_empty() || is_closed(&items) {
            return false;
        }
        let way = along(&items);
        let mut line = self.line(first.stroke.as_ref());
        let mut marks = Vec::new();
        for item in rest {
            let Item::Shape(s) = item else {
                return false;
            };
            if s.fill.is_some() && self.arrow(s, &way).is_some() {
                // These are known to PowerPoint.
                return false;
            }
            match self.open_arrow(s, first, &way) {
                Some(0) if line.head.is_none() => line.head = Some(OPEN),
                Some(1) if line.tail.is_none() => line.tail = Some(OPEN),
                _ => marks.push(s),
            }
        }
        if rest.is_empty() {
            return false;
        }
        let shape = self.held(g, &items, &line, &marks);
        let done = shape.is_some();
        out.extend(shape);
        done
    }

    /// If a shape is an arrowhead of two strokes: at which end of a line.
    fn open_arrow(
        &self,
        s: &iteru::scene::Shape,
        line: &iteru::scene::Shape,
        way: &[Point],
    ) -> Option<usize> {
        let (Geom::Polyline { points }, Some(own), Some(all)) = (&s.geom, &s.stroke, &line.stroke)
        else {
            return None;
        };
        let [a, tip, b] = points[..] else {
            return None;
        };
        let long = |p: iteru::geom::Point| p.dist(tip);
        if own.paint != all.paint || (long(a) - long(b)).abs() > 0.5 || long(a) > MARK {
            return None;
        }
        let tip = self.at(tip);
        let at = |p: &Point| (p.x - tip.x).hypot(p.y - tip.y) < 1.0 * self.zoom;
        [way.first()?, way.last()?].into_iter().position(at)
    }

    /// If a shape is a plain arrowhead at an end of a line: which end, and
    /// where its tip is.
    fn arrow(&self, s: &iteru::scene::Shape, way: &[Point]) -> Option<(usize, Point)> {
        let Geom::Polygon { points } = &s.geom else {
            return None;
        };
        if points.len() != 3 || s.stroke.as_ref().is_some_and(|l| Some(l.paint) != s.fill) {
            return None;
        }
        let corners: Vec<Point> = points.iter().map(|p| self.at(*p)).collect();
        let middle = Point::new(
            corners.iter().map(|p| p.x).sum::<f64>() / 3.0,
            corners.iter().map(|p| p.y).sum::<f64>() / 3.0,
        );
        let far = |a: Point, b: Point| (a.x - b.x).hypot(a.y - b.y);
        let (first, last) = (*way.first()?, *way.last()?);
        let (end, at, inner) = if far(middle, first) < far(middle, last) {
            (0, first, way.get(1)?)
        } else {
            (1, last, way.get(way.len().checked_sub(2)?)?)
        };
        // The tip is the corner furthest along the way the line goes.
        let (dx, dy) = (at.x - inner.x, at.y - inner.y);
        let tip = corners
            .iter()
            .copied()
            .max_by(|a, b| (a.x * dx + a.y * dy).total_cmp(&(b.x * dx + b.y * dy)))?;
        (far(tip, at) < 16.0 * self.zoom).then_some((end, tip))
    }

    /// The connector between the two nodes of a connection, if one takes
    /// nearly the way Iteru found.
    fn attached(&mut self, g: &iteru::scene::Group, way: &[Point], line: &Line) -> Option<Shape> {
        let (from, to) = (g.from.as_ref()?, g.to.as_ref()?);
        if from == to {
            return None;
        }
        let nodes = [self.nodes.get(from)?, self.nodes.get(to)?];
        let tips = [*way.first()?, *way.last()?];
        const SIDES: [Side; 4] = [Side::Top, Side::Right, Side::Bottom, Side::Left];
        let mut anchors = [Anchor {
            at: Point::ZERO,
            side: None,
        }; 2];
        let mut ends = [(0, 0); 2];
        for (i, n) in nodes.iter().enumerate() {
            let (index, at, number) = (0..4)
                .filter_map(|k| Some((k, point_on(n.frame, 0.0, n.points[k]), n.sites[k]?)))
                .min_by(|a, b| {
                    let far = |p: Point| (p.x - tips[i].x).hypot(p.y - tips[i].y);
                    far(a.1).total_cmp(&far(b.1))
                })?;
            // A line that runs to the middle of a node, as in a git graph,
            // is not one that ends at its side.
            let far = |p: Point| (p.x - tips[i].x).hypot(p.y - tips[i].y);
            if far(point_on(n.frame, 0.0, (0.5, 0.5))) <= far(at) {
                return None;
            }
            anchors[i] = Anchor {
                at,
                side: Some(SIDES[index]),
            };
            ends[i] = (n.mark, number);
        }
        let mut key = ends;
        key.sort_unstable();
        if self.joined.contains(&key) {
            return None;
        }
        let (a, b) = (tips[0], tips[1]);
        let level = way.iter().all(|p| distance(*p, &[a, b]) < 3.0 * self.zoom);
        let angled = way
            .windows(2)
            .all(|w| (w[0].x - w[1].x).abs() < 0.1 || (w[0].y - w[1].y).abs() < 0.1);
        let kinds: &[Route] = if level {
            &[Route::Straight]
        } else if angled {
            &[Route::Elbow]
        } else {
            &[Route::Curved, Route::Straight]
        };
        for kind in kinds {
            let r = route(anchors[0], anchors[1], *kind, true);
            let Some(drawn) = way_of(&r).filter(|_| r.clear && r.bend.is_none()) else {
                continue;
            };
            let near = |from: &[Point], to: &[Point]| {
                from.iter().all(|p| distance(*p, to) < STRAY * self.zoom)
            };
            if near(way, &drawn) && near(&drawn, way) {
                self.joined.insert(key);
                return Some(self.connector(&r, line.clone(), ends.map(Some)));
            }
        }
        None
    }
}

impl Builder<'_> {
    /// The colours a diagram is drawn with, as settings for Iteru and as
    /// the colours of the theme they stand for.
    /// `named` are colours the diagram asks for itself: one of the theme
    /// that is the same is changed by a hair, so that both can be told
    /// apart in what comes back.
    fn diagram_colors(
        &self,
        ink: Color,
        strong: bool,
        named: &BTreeSet<Rgb>,
    ) -> (Map<String, Value>, Palette) {
        let design = self.design;
        let back = design.slot(SchemeColor::Bg1);
        let accent = |n: u8| Color::scheme(SchemeColor::Accent(n));
        // A tint that text of the slide can be read on.
        let pale = |c: Color| {
            if design.dark {
                c.darker(0.6)
            } else {
                c.lighter(0.82)
            }
        };
        let quiet = Color::scheme(SchemeColor::Tx1).with_alpha(0.35);
        // Opaque, so that nothing shines through where lines meet.
        let lines = Color::scheme(SchemeColor::Tx1);
        let lines = if design.dark {
            lines.darker(0.25)
        } else {
            lines.lighter(0.2)
        };
        let paper = Color::scheme(SchemeColor::Bg1);
        let surface = Color::scheme(SchemeColor::Bg2);
        let bad = Color::rgb(0xB9, 0x1C, 0x1C);
        let mut known: Vec<(Rgb, Color)> = Vec::new();
        let mut vars = Map::new();
        let mut set = |names: &[&str], color: Color| {
            let mut rgb = design.rgb_over(&color, back);
            let blue = rgb[2];
            for by in 1..=u8::MAX {
                if !named.contains(&rgb) {
                    break;
                }
                rgb[2] = blue ^ by;
            }
            if !known.iter().any(|(k, _)| *k == rgb) {
                known.push((rgb, color));
            }
            let [r, g, b] = rgb;
            for name in names {
                vars.insert((*name).to_owned(), json!(format!("#{r:02x}{g:02x}{b:02x}")));
            }
        };
        set(
            &[
                "primaryTextColor",
                "textColor",
                "titleColor",
                "nodeTextColor",
                "secondaryTextColor",
                "tertiaryTextColor",
                "noteTextColor",
                "actorTextColor",
                "signalTextColor",
                "labelTextColor",
                "loopTextColor",
                "taskTextDarkColor",
                "taskTextOutsideColor",
                "taskTextColor",
                "pieTitleTextColor",
                "pieLegendTextColor",
            ],
            ink,
        );
        set(
            &[
                "lineColor",
                "signalColor",
                "actorLineColor",
                "vertLineColor",
            ],
            lines,
        );
        set(
            &[
                "background",
                "edgeLabelBackground",
                "attributeBackgroundColorOdd",
                "altSectionBkgColor",
                "pieStrokeColor",
                "pieOuterStrokeColor",
                "sequenceNumberColor",
            ],
            paper,
        );
        set(
            &[
                "primaryColor",
                "mainBkg",
                "actorBkg",
                "labelBoxBkgColor",
                "taskBkgColor",
            ],
            pale(accent(1)),
        );
        set(
            &[
                "primaryBorderColor",
                "nodeBorder",
                "actorBorder",
                "labelBoxBorderColor",
                "taskBorderColor",
            ],
            accent(1),
        );
        set(
            &[
                "tertiaryColor",
                "clusterBkg",
                "attributeBackgroundColorEven",
                "sectionBkgColor",
                "sectionBkgColor2",
            ],
            surface,
        );
        set(
            &[
                "clusterBorder",
                "tertiaryBorderColor",
                "gridColor",
                "doneTaskBorderColor",
            ],
            quiet,
        );
        set(
            &["secondaryColor", "activationBkgColor", "activeTaskBkgColor"],
            pale(accent(2)),
        );
        set(
            &[
                "secondaryBorderColor",
                "activationBorderColor",
                "activeTaskBorderColor",
            ],
            accent(2),
        );
        set(&["noteBkgColor"], pale(accent(3)));
        set(&["noteBorderColor"], accent(3));
        set(&["todayLineColor", "critBorderColor"], bad);
        set(&["critBkgColor"], pale(bad));
        set(
            &["excludeBkgColor"],
            Color::scheme(SchemeColor::Tx1).with_alpha(0.12),
        );
        // Not see-through: the lines of the grid would run through the bar.
        set(
            &["doneTaskBkgColor"],
            if design.dark {
                surface.lighter(0.15)
            } else {
                surface.darker(0.08)
            },
        );
        for i in 0..12u8 {
            let base = accent(i % 6 + 1);
            // Slices and branches show by their colour alone; other parts
            // carry text.
            let color = if strong == (i < 6) { base } else { pale(base) };
            let names = [
                format!("cScale{i}"),
                format!("git{i}"),
                format!("fillType{i}"),
            ];
            set(&names.each_ref().map(String::as_str), color);
        }
        // The slices of a pie as in a chart: shades of one colour.
        for (i, color) in design.slices(12).into_iter().take(12).enumerate() {
            set(&[&format!("pie{}", i + 1)], color);
        }
        // Series of charts have strong colours of their own in Iteru.
        for dark in [false, true] {
            let mut given = Map::new();
            given.insert("darkMode".into(), json!(dark));
            let theme = iteru::theme::Theme::resolve("base", &given);
            for i in 0..10usize {
                let c = theme.series_colour(i);
                let rgb = [c.r, c.g, c.b];
                if !named.contains(&rgb) {
                    known.push((rgb, accent((i % 6) as u8 + 1)));
                }
            }
        }
        vars.insert("darkMode".into(), json!(design.dark));
        // See-through slices mix with the background until no text reads well.
        vars.insert("pieOpacity".into(), json!(1));
        (vars, Palette(known))
    }

    /// Reads and draws a diagram, once however often it is asked for.
    fn diagram_scene(&mut self, e: &DiagramEl, ink: Color, path: &str) -> Option<Arc<Scene>> {
        let at = format!("{path}/source");
        let key = (e.source.0.clone(), self.design.rgb(&ink), self.master);
        if self.spent() {
            return None;
        }
        if let Some(scene) = self.diagrams.get(&key) {
            return Some(scene.clone());
        }
        let named = named_colors(&e.source.0);
        let mut limits = iteru::Limits {
            max_input_bytes: self.limits.max_input_bytes.min(crate::redraw::MAX_SOURCE),
            // A node alone takes two things of a scene, and a slide holds
            // only so many shapes.
            max_scene_items: self.limits.max_shapes_per_slide.saturating_mul(4),
            max_nodes: self.limits.max_shapes_per_slide,
            max_edges: self.limits.max_shapes_per_slide,
            ..iteru::Limits::default()
        };
        if let Some(end) = self.deadline {
            let left = end.saturating_duration_since(std::time::Instant::now());
            limits.max_time = limits.max_time.min(left);
        }
        let drawn = iteru::read(&e.source.0, &limits).and_then(|mut doc| {
            // The colours of the slide, unless the diagram chose a theme;
            // single colours it names win in any case.
            if !doc.meta.config.contains_key("theme") {
                let strong = matches!(
                    doc.diagram,
                    iteru::Diagram::Pie(_) | iteru::Diagram::GitGraph(_)
                );
                let (mut vars, _) = self.diagram_colors(ink, strong, &named);
                if let Some(Value::Object(own)) = doc.meta.config.remove("themeVariables") {
                    vars.extend(own);
                }
                doc.meta.config.insert("theme".into(), json!("base"));
                doc.meta
                    .config
                    .insert("themeVariables".into(), Value::Object(vars));
            }
            // A plan is wide and made smaller to fit: with the small text
            // meant for a screen it could not be read on a slide.
            if matches!(doc.diagram, iteru::Diagram::Gantt(_))
                && let Value::Object(gantt) = doc
                    .meta
                    .config
                    .entry("gantt")
                    .or_insert_with(|| Value::Object(Map::new()))
            {
                for (key, value) in [
                    ("fontSize", 16),
                    ("sectionFontSize", 16),
                    ("barHeight", 32),
                    ("barGap", 8),
                ] {
                    gantt.entry(key).or_insert(json!(value));
                }
            }
            iteru::render(&doc, &limits)
        });
        match drawn {
            Ok(scene) => {
                let scene = Arc::new(scene);
                self.diagrams.insert(key, scene.clone());
                Some(scene)
            }
            Err(iteru::Error::Input(problems)) => {
                for p in &problems {
                    let place = if p.line > 0 {
                        format!("line {}, column {}: ", p.line, p.column)
                    } else {
                        String::new()
                    };
                    self.error(
                        &format!("{at}{}", p.path),
                        format!("{place}{}", p.message),
                        p.hint.as_deref(),
                    );
                }
                None
            }
            Err(other) => {
                self.error(
                    &at,
                    format!("the diagram cannot be drawn: {other}"),
                    Some("make it smaller, or split it over several slides"),
                );
                None
            }
        }
    }

    /// How large a diagram is drawn in a room: as large as fits, with text
    /// no larger than text on a slide is, or larger where the slide has room.
    fn diagram_zoom(&self, scene: &Scene, room: (f64, f64)) -> f64 {
        let most = 16.0 * self.scale() / TEXT;
        (room.0 / scene.width.max(1.0))
            .min(room.1 / scene.height.max(1.0))
            .min(most)
    }

    /// The height a diagram takes in a column.
    pub(crate) fn diagram_height(&mut self, e: &DiagramEl, width: f64) -> f64 {
        let ink = Color::scheme(SchemeColor::Tx1);
        match self.trial(|b| b.diagram_scene(e, ink, "")) {
            Some(s) => s.height * self.diagram_zoom(&s, (width, f64::INFINITY)),
            None => 200.0 * self.scale(),
        }
    }

    /// A diagram as a group of shapes.
    pub(crate) fn diagram(
        &mut self,
        e: &DiagramEl,
        frame: Rect,
        ink: Color,
        path: &str,
        out: &mut Vec<Shape>,
    ) {
        let Some(scene) = self.diagram_scene(e, ink, path) else {
            return;
        };
        let mut zoom = self.diagram_zoom(&scene, (frame.w, frame.h));
        // A place given by hand is meant to be filled.
        let place = &e.place;
        if self.zoom <= 1.0
            && (place.is_explicit() || place.width.is_some() && place.height.is_some())
        {
            self.zoom = MOST_ZOOM;
            zoom = self.diagram_zoom(&scene, (frame.w, frame.h));
            self.zoom = 1.0;
        }
        if !(zoom > 0.0 && zoom.is_finite()) {
            return;
        }
        let named = named_colors(&e.source.0);
        let (_, colors) = self.diagram_colors(ink, false, &named);
        let (w, h) = (scene.width * zoom, scene.height * zoom);
        let mut style = self.design.other.clone();
        style.chars.lang.clone_from(&self.lang);
        let source = format!("{path}/source");
        let mut found = Vec::new();
        pictures_of(&scene.items, &mut found);
        let mut pictures = BTreeMap::new();
        for picture in found {
            let Some(media) = self.keep_once(picture.data(), &source) else {
                return;
            };
            pictures.insert(place_of(picture), media);
        }
        let mut drawing = Drawing {
            x: frame.x + (frame.w - w) / 2.0,
            y: frame.y + (frame.h - h) / 2.0,
            zoom,
            squeeze: 1.0,
            colors: &colors,
            style,
            path: &source,
            nodes: BTreeMap::new(),
            next_mark: FIRST_MARK + self.diagram_nodes,
            joined: BTreeSet::new(),
            pieces: 0,
            pictures: &pictures,
        };
        drawing.squeeze = self.squeeze(&scene, &drawing);
        // Nodes first: connections, which Iteru draws below them, hold on
        // to them.
        let mut parts: Vec<Vec<Shape>> = scene.items.iter().map(|_| Vec::new()).collect();
        let is_edge = |i: &Item| matches!(i, Item::Group(g) if g.role == Role::Edge);
        for late in [false, true] {
            for (item, part) in scene.items.iter().zip(&mut parts) {
                if is_edge(item) == late {
                    drawing.members(std::slice::from_ref(item), None, part);
                }
            }
        }
        for part in &mut parts {
            drawing.finish(part);
        }
        let pieces = drawing.pieces;
        // Marks tell shapes apart on a whole slide, not only in a diagram.
        self.diagram_nodes = drawing.next_mark - FIRST_MARK;
        let mut shapes: Vec<Shape> = parts.into_iter().flatten().collect();
        // Where the text around is not in the colour of the slide's text,
        // the diagram stands on something else than the slide.
        let bare =
            (ink == Color::scheme(SchemeColor::Tx1)).then(|| self.design.slot(SchemeColor::Bg1));
        let work = Work::new();
        self.readable(&mut shapes, bare, &named, &work, &mut Vec::new());
        self.diagram_links(&mut shapes, &source);
        // A diagram with a theme of its own brings its background with it:
        // its colours were chosen for that.
        let ground = scene.background.map(|c| colors.find(c));
        if let Some(c) = ground.filter(|c| {
            !shapes.is_empty() && self.design.rgb(c) != self.design.slot(SchemeColor::Bg1)
        }) {
            let room = Rect::new(
                frame.x + (frame.w - w) / 2.0,
                frame.y + (frame.h - h) / 2.0,
                w,
                h,
            );
            let mut back = shapes[0].clone();
            back.name = "Background".into();
            back.frame = room;
            back.rotate = 0.0;
            back.alt = Some(String::new());
            back.decorative = true;
            back.mark = None;
            back.kind = ShapeKind::Text(Box::new(TextShape {
                text: Text::empty(),
                ph: None,
                inherit_frame: false,
                geometry: Geometry::rect(),
                fill: Some(Fill::Solid(c)),
                line: Some(Line::none()),
                effects: None,
            }));
            shapes.insert(0, back);
        }
        self.outline_pieces = self.outline_pieces.saturating_add(pieces);
        if self.outline_pieces > self.limits.max_outline_pieces {
            self.stop(
                path,
                format!(
                    "all outlines together have at most {} pieces",
                    self.limits.max_outline_pieces
                ),
            );
            return;
        }
        let mut flat = Vec::new();
        crate::scene::flat(&shapes, &mut flat);
        // Many diagrams on one slide are stopped before they fill the memory.
        self.drawn_shapes = self.drawn_shapes.saturating_add(flat.len());
        if self.drawn_shapes > self.limits.max_shapes_per_slide {
            self.stop(
                path,
                format!(
                    "the slide has more than {} shapes",
                    self.limits.max_shapes_per_slide
                ),
            );
            return;
        }
        let mut words: Vec<String> = Vec::new();
        let (mut paragraphs, mut runs) = (0, 0);
        for shape in flat {
            if let ShapeKind::Text(t) = &shape.kind
                && !t.text.paras.is_empty()
            {
                paragraphs += t.text.paras.len();
                runs += t.text.paras.iter().map(|p| p.runs.len()).sum::<usize>();
                if words.len() < 30 {
                    words.push(
                        t.text
                            .plain()
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" "),
                    );
                }
            }
        }
        if !self.count_added(paragraphs, runs, path) {
            return;
        }
        if shapes.is_empty() {
            self.warn(path, "the diagram is empty", None);
            return;
        }
        let part = self.group();
        set_part(&mut shapes, part);
        let mut group = Shape::new(
            "Diagram",
            crate::draw::around(&shapes).unwrap_or(frame),
            ShapeKind::Group(shapes),
        );
        group.path = path.to_owned();
        let turned = self.design.rgb(&ink) == self.design.slot(SchemeColor::Bg1);
        group.origin = Some(Box::new(crate::redraw::Origin::new(
            &e.source.0,
            frame,
            group.frame,
            turned,
        )));
        // Without a description it is named by its kind and its words.
        let said: Vec<&str> = [&scene.title, &scene.description]
            .into_iter()
            .flatten()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect();
        let own = if said.is_empty() {
            format!("{}: {}", scene.kind, words.join(", "))
        } else {
            said.join(". ")
        };
        let own: String = own.chars().take(1000).collect();
        group.alt = self.described(e.alt.as_deref().or(Some(&own)), path);
        out.push(group);
    }

    /// Holds links of a diagram to the rules for all links.
    fn diagram_links(&mut self, shapes: &mut [Shape], path: &str) {
        for shape in shapes {
            match &mut shape.kind {
                ShapeKind::Group(inner) => self.diagram_links(inner, path),
                ShapeKind::Text(t) => {
                    for run in t.text.paras.iter_mut().flat_map(|p| &mut p.runs) {
                        let Some((LinkTarget::Url(url), tip)) = run.link.take() else {
                            continue;
                        };
                        run.link = self.link_target(&url, path).map(|to| (to, tooltip(tip)));
                    }
                }
                _ => {}
            }
        }
    }

    /// Gives the text of a diagram the colour that reads best on what lies
    /// below it: dark on light and light on dark. Colours the diagram
    /// itself asks for are kept, and so is text on the bare slide, whose
    /// colour is `bare` if it is known.
    fn readable(
        &self,
        shapes: &mut [Shape],
        bare: Option<Rgb>,
        named: &BTreeSet<Rgb>,
        work: &Work,
        below: &mut Vec<(Shape, Color)>,
    ) {
        let paper = bare.unwrap_or(self.design.slot(SchemeColor::Bg1));
        for shape in shapes {
            if let ShapeKind::Group(inner) = &mut shape.kind {
                self.readable(inner, bare, named, work, below);
                continue;
            }
            let (frame, rotate) = (shape.frame, shape.rotate);
            // All areas at a place, painted over each other.
            let under = |along: f64| {
                let p = point_on(frame, rotate, (along, 0.5));
                below
                    .iter()
                    .filter(|(s, _)| s.covers(p.x, p.y, work))
                    .fold(None, |rgb: Option<Rgb>, (_, c)| {
                        Some(self.design.rgb_over(c, rgb.unwrap_or(paper)))
                    })
            };
            let ShapeKind::Text(t) = &mut shape.kind else {
                continue;
            };
            let own = match &t.fill {
                Some(Fill::Solid(c)) => Some(*c),
                _ => None,
            };
            // Text can lie half on one area and half beside it: what counts
            // is the place where it reads worst.
            let mut backs: Vec<Rgb> = Vec::new();
            if !t.text.is_blank() {
                if let Some(c) = own {
                    backs.push(self.design.rgb_over(&c, under(0.5).unwrap_or(paper)));
                } else {
                    let found = [0.02, 0.25, 0.5, 0.75, 0.98].map(under);
                    if found.iter().any(Option::is_some) {
                        backs.extend(found.iter().filter_map(|b| b.or(bare)));
                    }
                }
            }
            let worst = |c: Color| {
                backs
                    .iter()
                    .map(|b| contrast(self.design.rgb_over(&c, *b), *b))
                    .fold(f64::INFINITY, f64::min)
            };
            for run in t.text.paras.iter_mut().flat_map(|p| &mut p.runs) {
                let now = run.style.color;
                // Between the colours of the theme, and only if neither can
                // be read between black and white.
                for pair in [
                    [SchemeColor::Tx1, SchemeColor::Bg1].map(Color::scheme),
                    [Color::rgb(0, 0, 0), Color::rgb(255, 255, 255)],
                ] {
                    if named.contains(&self.design.rgb(&now)) || worst(run.style.color) >= 4.5 {
                        break;
                    }
                    run.style.color = pair.into_iter().fold(run.style.color, |a, b| {
                        if worst(b) > worst(a) { b } else { a }
                    });
                }
            }
            if let Some(c) = own {
                let mut area = shape.clone();
                if let ShapeKind::Text(t) = &mut area.kind {
                    t.text = Text::empty();
                }
                below.push((area, c));
            }
        }
    }

    /// How much smaller text has to be in the font of the slide, so that it
    /// is no wider than Iteru measured it.
    fn squeeze(&self, scene: &Scene, drawing: &Drawing) -> f64 {
        fn lines<'s>(items: &'s [Item], out: &mut Vec<&'s TextLine>) {
            for item in items {
                match item {
                    Item::Text(t) => out.push(t),
                    Item::Group(g) => lines(&g.items, out),
                    Item::Shape(_) => {}
                }
            }
        }
        let mut all = Vec::new();
        lines(&scene.items, &mut all);
        let mut least: f64 = 1.0;
        for line in all.iter().filter(|l| l.width > 0.0) {
            let mut text = Text::empty();
            text.wrap = false;
            text.paras = drawing.paragraphs(&[line], None);
            let wide = crate::text::measure(&text, 1.0, &self.fonts).width;
            // A little more than measured still fits into the edge of a node.
            let room = (line.width + line.size * 0.6) * drawing.zoom;
            if wide > room {
                least = least.min(room / wide);
            }
        }
        least.max(0.8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_found_in_every_usual_place() {
        let found = named_colors(
            "graph LR\n A\n style A fill:#f80,stroke:#FFD166\n classDef x color:white;\n%% #12 #zzz",
        );
        let want = [[0xff, 0x88, 0], [0xff, 0xd1, 0x66], [0xff; 3]];
        assert_eq!(found, want.into_iter().collect());
    }
}
