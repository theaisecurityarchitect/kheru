//! Drawings: outlines of the author's own, polygons, groups, and lines
//! that stay attached to the elements they join.

use kheru_ooxml::color::{Color, SchemeColor};
use kheru_ooxml::drawing::{Fill, Geometry, Line, LineEnd, Path, PathCommand};
use kheru_ooxml::units::Emu;

use crate::curve::{self, PathItem, Point};
use crate::layout::{Builder, fill_of, line_of};
use crate::model::{
    Align, Arrow, Block, Content, End, GroupEl, LineEl, Mask, Place, Route, Side, TextStyle, VAlign,
};
use crate::scene::{Rect, Shape, ShapeKind, TextShape};
use crate::values::{FillSpec, Length, StrokeSpec};

/// The most levels of groups inside groups.
const MAX_GROUP_DEPTH: usize = 8;

/// A line that waits for the elements it joins: they may stand later in
/// the JSON than the line.
#[derive(Debug, Clone)]
pub(crate) struct Pending {
    /// The path of the line element.
    path: String,
    from: End,
    to: End,
    route: Route,
}

/// What an outline is made of besides its geometry.
pub(crate) struct Look<'e> {
    pub name: &'static str,
    pub content: &'e Content,
    pub fill: Option<&'e FillSpec>,
    pub stroke: Option<&'e StrokeSpec>,
    pub inset: Option<Length>,
    pub valign: Option<VAlign>,
    pub shadow: bool,
    pub alt: Option<&'e str>,
    pub place: &'e Place,
    pub style: &'e TextStyle,
    /// Whether the outline is filled when the author says nothing. One
    /// that is not gets a line instead, to be seen at all.
    pub filled: bool,
}

/// The numbers of the connection points in the middle of the top, right,
/// bottom and left side of an outline, for each side where PowerPoint has
/// such a point.
fn sites(geometry: &Geometry) -> [Option<u32>; 4] {
    match geometry {
        // Written by Kheru in the order of a rectangle.
        Geometry::Custom(_) => [Some(0), Some(3), Some(2), Some(1)],
        Geometry::Preset(name, _) => SITES
            .binary_search_by(|(n, _)| n.cmp(name))
            .map_or([None; 4], |i| SITES[i].1),
    }
}

/// The presets that have a connection point in the middle of a side: the
/// numbers of the points at the top, right, bottom and left. Sorted.
///
/// Measured, not taken from a description: PowerPoint for Mac was made to
/// lead a line to each preset from each of the four directions, at three
/// proportions of the shape (`tools/connection-points.sh`). A point is
/// listed where it lay in the middle of the side every time; a point that
/// wanders with the proportions, as on an arrow, is left out.
const SITES: &[(&str, [Option<u32>; 4])] = &[
    ("accentBorderCallout1", [Some(3), Some(0), Some(1), Some(2)]),
    ("accentBorderCallout2", [Some(3), Some(0), Some(1), Some(2)]),
    ("accentBorderCallout3", [Some(3), Some(0), Some(1), Some(2)]),
    ("accentCallout1", [Some(3), Some(0), Some(1), Some(2)]),
    ("accentCallout2", [Some(3), Some(0), Some(1), Some(2)]),
    ("accentCallout3", [Some(3), Some(0), Some(1), Some(2)]),
    (
        "actionButtonBackPrevious",
        [Some(3), Some(0), Some(1), Some(2)],
    ),
    (
        "actionButtonBeginning",
        [Some(3), Some(0), Some(1), Some(2)],
    ),
    ("actionButtonBlank", [Some(3), Some(0), Some(1), Some(2)]),
    ("actionButtonDocument", [Some(3), Some(0), Some(1), Some(2)]),
    ("actionButtonEnd", [Some(3), Some(0), Some(1), Some(2)]),
    (
        "actionButtonForwardNext",
        [Some(3), Some(0), Some(1), Some(2)],
    ),
    ("actionButtonHelp", [Some(3), Some(0), Some(1), Some(2)]),
    ("actionButtonHome", [Some(3), Some(0), Some(1), Some(2)]),
    (
        "actionButtonInformation",
        [Some(3), Some(0), Some(1), Some(2)],
    ),
    ("actionButtonMovie", [Some(3), Some(0), Some(1), Some(2)]),
    ("actionButtonReturn", [Some(3), Some(0), Some(1), Some(2)]),
    ("actionButtonSound", [Some(3), Some(0), Some(1), Some(2)]),
    ("arc", [Some(0), Some(2), None, None]),
    ("bevel", [Some(6), Some(0), Some(2), Some(4)]),
    ("borderCallout1", [Some(3), Some(0), Some(1), Some(2)]),
    ("borderCallout2", [Some(3), Some(0), Some(1), Some(2)]),
    ("borderCallout3", [Some(3), Some(0), Some(1), Some(2)]),
    ("bracePair", [Some(0), Some(3), Some(2), Some(1)]),
    ("bracketPair", [Some(0), Some(3), Some(2), Some(1)]),
    ("callout1", [Some(3), Some(0), Some(1), Some(2)]),
    ("callout2", [Some(3), Some(0), Some(1), Some(2)]),
    ("callout3", [Some(3), Some(0), Some(1), Some(2)]),
    ("can", [Some(1), Some(4), Some(3), Some(2)]),
    ("chevron", [None, Some(3), None, None]),
    ("chord", [Some(1), None, None, None]),
    ("cloud", [None, Some(0), Some(1), Some(2)]),
    ("cloudCallout", [None, Some(2), None, Some(0)]),
    ("corner", [None, None, Some(1), Some(2)]),
    ("decagon", [None, Some(1), None, Some(6)]),
    ("diamond", [Some(0), Some(3), Some(2), Some(1)]),
    ("donut", [Some(0), Some(6), Some(4), Some(2)]),
    ("doubleWave", [None, Some(3), None, Some(1)]),
    ("downArrow", [Some(0), None, Some(2), None]),
    ("downArrowCallout", [Some(0), None, Some(2), None]),
    ("ellipse", [Some(0), Some(6), Some(4), Some(2)]),
    ("ellipseRibbon", [None, None, Some(2), None]),
    ("ellipseRibbon2", [Some(0), None, None, None]),
    (
        "flowChartAlternateProcess",
        [Some(0), Some(3), Some(2), Some(1)],
    ),
    ("flowChartCollate", [Some(0), None, Some(2), None]),
    ("flowChartConnector", [Some(0), Some(6), Some(4), Some(2)]),
    ("flowChartDecision", [Some(0), Some(3), Some(2), Some(1)]),
    ("flowChartDelay", [Some(0), Some(3), Some(2), Some(1)]),
    ("flowChartDisplay", [Some(0), Some(3), Some(2), Some(1)]),
    ("flowChartDocument", [Some(0), Some(3), None, Some(1)]),
    ("flowChartExtract", [Some(0), None, Some(2), None]),
    ("flowChartInputOutput", [Some(1), None, Some(4), None]),
    (
        "flowChartInternalStorage",
        [Some(0), Some(3), Some(2), Some(1)],
    ),
    (
        "flowChartMagneticDisk",
        [Some(1), Some(4), Some(3), Some(2)],
    ),
    (
        "flowChartMagneticDrum",
        [Some(0), Some(4), Some(2), Some(1)],
    ),
    (
        "flowChartMagneticTape",
        [Some(0), Some(3), Some(2), Some(1)],
    ),
    ("flowChartManualInput", [None, Some(3), Some(2), Some(1)]),
    ("flowChartManualOperation", [Some(0), None, Some(2), None]),
    ("flowChartMerge", [Some(0), None, Some(2), None]),
    ("flowChartMultidocument", [None, Some(3), None, Some(1)]),
    ("flowChartOfflineStorage", [Some(3), None, Some(1), None]),
    (
        "flowChartOffpageConnector",
        [Some(0), Some(3), Some(2), Some(1)],
    ),
    ("flowChartOnlineStorage", [Some(0), None, Some(2), Some(1)]),
    ("flowChartOr", [Some(0), Some(6), Some(4), Some(2)]),
    (
        "flowChartPredefinedProcess",
        [Some(0), Some(3), Some(2), Some(1)],
    ),
    ("flowChartPreparation", [Some(0), Some(3), Some(2), Some(1)]),
    ("flowChartProcess", [Some(0), Some(3), Some(2), Some(1)]),
    ("flowChartPunchedCard", [Some(0), Some(3), Some(2), Some(1)]),
    ("flowChartPunchedTape", [None, Some(3), None, Some(1)]),
    ("flowChartSort", [Some(0), Some(3), Some(2), Some(1)]),
    (
        "flowChartSummingJunction",
        [Some(0), Some(6), Some(4), Some(2)],
    ),
    ("flowChartTerminator", [Some(0), Some(3), Some(2), Some(1)]),
    ("foldedCorner", [Some(0), Some(3), Some(2), Some(1)]),
    ("frame", [Some(0), Some(3), Some(2), Some(1)]),
    ("gear9", [Some(8), None, None, None]),
    ("halfFrame", [Some(3), None, None, Some(2)]),
    ("heart", [None, None, Some(1), None]),
    ("heptagon", [Some(6), None, None, None]),
    ("hexagon", [None, Some(0), None, Some(3)]),
    ("homePlate", [None, Some(3), None, Some(1)]),
    ("horizontalScroll", [None, Some(3), None, Some(1)]),
    ("leftArrow", [None, Some(3), None, Some(1)]),
    ("leftArrowCallout", [None, Some(3), None, Some(1)]),
    ("leftBrace", [None, None, None, Some(1)]),
    ("leftBracket", [None, None, None, Some(1)]),
    ("leftRightArrow", [None, Some(7), None, Some(3)]),
    (
        "leftRightArrowCallout",
        [Some(0), Some(3), Some(2), Some(1)],
    ),
    ("leftRightUpArrow", [Some(0), None, None, None]),
    ("moon", [None, None, None, Some(1)]),
    ("noSmoking", [Some(0), Some(6), Some(4), Some(2)]),
    ("nonIsoscelesTrapezoid", [Some(3), None, Some(1), None]),
    ("notchedRightArrow", [None, Some(3), None, None]),
    ("parallelogram", [Some(0), None, Some(4), None]),
    ("pentagon", [None, Some(3), None, Some(1)]),
    ("pie", [Some(3), Some(0), Some(1), Some(2)]),
    ("pieWedge", [None, Some(0), Some(1), None]),
    ("plaque", [Some(0), Some(3), Some(2), Some(1)]),
    ("plus", [Some(0), Some(3), Some(2), Some(1)]),
    ("quadArrow", [Some(0), Some(3), Some(2), Some(1)]),
    ("quadArrowCallout", [Some(0), Some(3), Some(2), Some(1)]),
    ("rect", [Some(0), Some(3), Some(2), Some(1)]),
    ("ribbon", [None, None, Some(2), None]),
    ("ribbon2", [Some(0), None, None, None]),
    ("rightArrow", [None, Some(3), None, Some(1)]),
    ("rightArrowCallout", [None, Some(3), None, Some(1)]),
    ("rightBrace", [None, Some(1), None, None]),
    ("rightBracket", [None, Some(2), None, None]),
    ("round1Rect", [Some(0), Some(3), Some(2), Some(1)]),
    ("round2DiagRect", [Some(3), Some(0), Some(1), Some(2)]),
    ("round2SameRect", [Some(3), Some(0), Some(1), Some(2)]),
    ("roundRect", [Some(0), Some(3), Some(2), Some(1)]),
    ("rtTriangle", [None, None, Some(3), Some(1)]),
    ("smileyFace", [Some(0), Some(6), Some(4), Some(2)]),
    ("snip1Rect", [Some(3), Some(0), Some(1), Some(2)]),
    ("snip2DiagRect", [Some(3), Some(0), Some(1), Some(2)]),
    ("snip2SameRect", [Some(3), Some(0), Some(1), Some(2)]),
    ("snipRoundRect", [Some(3), Some(0), Some(1), Some(2)]),
    ("star10", [Some(8), None, Some(3), None]),
    ("star12", [Some(10), Some(1), Some(4), Some(7)]),
    ("star16", [Some(14), Some(2), Some(6), Some(10)]),
    ("star24", [Some(0), Some(3), Some(2), Some(1)]),
    ("star32", [Some(0), Some(3), Some(2), Some(1)]),
    ("star4", [Some(0), Some(3), Some(2), Some(1)]),
    ("star5", [Some(0), None, None, None]),
    ("star6", [Some(5), None, Some(2), None]),
    ("star7", [Some(6), None, None, None]),
    ("star8", [Some(6), Some(0), Some(2), Some(4)]),
    ("stripedRightArrow", [None, Some(3), None, Some(1)]),
    ("sun", [Some(0), Some(3), Some(2), Some(1)]),
    ("teardrop", [Some(6), Some(0), Some(2), Some(4)]),
    ("trapezoid", [Some(0), None, Some(2), None]),
    ("triangle", [Some(0), None, Some(3), None]),
    ("upArrow", [Some(0), None, Some(2), None]),
    ("upArrowCallout", [Some(0), None, Some(2), None]),
    ("upDownArrow", [Some(0), None, Some(4), None]),
    ("upDownArrowCallout", [Some(0), Some(3), Some(2), Some(1)]),
    ("verticalScroll", [Some(0), None, Some(2), None]),
    ("wave", [None, Some(3), None, Some(1)]),
    ("wedgeEllipseCallout", [Some(0), Some(6), None, Some(2)]),
    ("wedgeRectCallout", [Some(0), Some(3), None, Some(1)]),
    ("wedgeRoundRectCallout", [Some(0), Some(3), None, Some(1)]),
];

/// The outline a shape of the scene has, as far as lines can be attached.
fn outline_of(shape: &Shape) -> Option<Geometry> {
    match &shape.kind {
        ShapeKind::Text(t) => Some(t.geometry.clone()),
        ShapeKind::Picture(p) => Some(match p.mask {
            Mask::None => Geometry::rect(),
            Mask::Rounded => Geometry::Preset("roundRect", Vec::new()),
            Mask::Circle => Geometry::Preset("ellipse", Vec::new()),
        }),
        _ => None,
    }
}

/// An end of a line, ready to be joined.
#[derive(Debug, Clone, Copy)]
struct Anchor {
    at: Point,
    /// The side of an element the line leaves from, if it is at one.
    side: Option<Side>,
}

/// A line that found its way.
#[derive(Debug, Clone, PartialEq)]
struct Routed {
    frame: Rect,
    rotate: f64,
    preset: &'static str,
    flip_h: bool,
    flip_v: bool,
}

fn is_level(side: Side) -> bool {
    matches!(side, Side::Left | Side::Right)
}

/// The frame, turn and mirroring that make a connector of PowerPoint run
/// from `a` to `b`.
fn route(a: Anchor, b: Anchor, way: Route, attached: bool) -> Routed {
    let (dx, dy) = (b.at.x - a.at.x, b.at.y - a.at.y);
    let boxed = Rect::new(a.at.x.min(b.at.x), a.at.y.min(b.at.y), dx.abs(), dy.abs());
    if way == Route::Straight {
        return Routed {
            frame: boxed,
            rotate: 0.0,
            preset: if attached {
                "straightConnector1"
            } else {
                "line"
            },
            flip_h: dx < 0.0,
            flip_v: dy < 0.0,
        };
    }
    // A free end leaves along the longer way; the other end arrives as the
    // first left unless its side says otherwise.
    let start_level = a.side.map_or(dx.abs() >= dy.abs(), is_level);
    let end_level = b.side.map_or(start_level, is_level);
    let preset = match (way, start_level == end_level) {
        (Route::Curved, true) => "curvedConnector3",
        (Route::Curved, false) => "curvedConnector2",
        (_, true) => "bentConnector3",
        (_, false) => "bentConnector2",
    };
    if start_level {
        Routed {
            frame: boxed,
            rotate: 0.0,
            preset,
            flip_h: dx < 0.0,
            flip_v: dy < 0.0,
        }
    } else {
        // The connector leaves to the right; turned by a quarter it leaves
        // downwards. Its box is then as wide as the way is high.
        let (cx, cy) = (boxed.x + boxed.w / 2.0, boxed.y + boxed.h / 2.0);
        Routed {
            frame: Rect::new(cx - boxed.h / 2.0, cy - boxed.w / 2.0, boxed.h, boxed.w),
            rotate: 90.0,
            preset,
            flip_h: dy < 0.0,
            flip_v: dx > 0.0,
        }
    }
}

/// The middle of a side of a frame that may be turned.
fn side_point(frame: Rect, rotate: f64, side: Side) -> Point {
    let (cx, cy) = (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
    let (ox, oy) = match side {
        Side::Top => (0.0, -frame.h / 2.0),
        Side::Bottom => (0.0, frame.h / 2.0),
        Side::Left => (-frame.w / 2.0, 0.0),
        Side::Right | Side::Auto => (frame.w / 2.0, 0.0),
    };
    let (sin, cos) = rotate.to_radians().sin_cos();
    Point::new(cx + ox * cos - oy * sin, cy + ox * sin + oy * cos)
}

/// The sides of a frame, the one that faces a point first and the one
/// that looks away from it last.
fn facing(frame: Rect, towards: Point) -> [Side; 4] {
    let (cx, cy) = (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
    let (dx, dy) = (towards.x - cx, towards.y - cy);
    // Measured in halves of the frame, so that a wide box is left at its
    // short sides only by what lies clearly beside it.
    let (rx, ry) = (
        dx.abs() / (frame.w / 2.0).max(1.0),
        dy.abs() / (frame.h / 2.0).max(1.0),
    );
    let level = if dx >= 0.0 {
        [Side::Right, Side::Left]
    } else {
        [Side::Left, Side::Right]
    };
    let upright = if dy >= 0.0 {
        [Side::Bottom, Side::Top]
    } else {
        [Side::Top, Side::Bottom]
    };
    if rx >= ry {
        [level[0], upright[0], upright[1], level[1]]
    } else {
        [upright[0], level[0], level[1], upright[1]]
    }
}

/// The place of a side in the lists of connection points.
fn side_index(side: Side) -> usize {
    match side {
        Side::Top => 0,
        Side::Right | Side::Auto => 1,
        Side::Bottom => 2,
        Side::Left => 3,
    }
}

/// What is known of an element a line can go to.
#[derive(Debug, Clone)]
struct Target {
    name: String,
    frame: Rect,
    rotate: f64,
    sites: [Option<u32>; 4],
    /// The place among all shapes of the slide, groups included.
    order: usize,
    /// Whether a line can end here at all.
    joins: bool,
}

fn targets(shapes: &[Shape], next: &mut usize, out: &mut Vec<Target>) {
    for shape in shapes {
        let order = *next;
        *next += 1;
        if shape.named {
            let outline = outline_of(shape);
            out.push(Target {
                name: shape.name.clone(),
                frame: shape.frame,
                rotate: shape.rotate,
                sites: outline.as_ref().map_or([None; 4], sites),
                order,
                joins: !matches!(shape.kind, ShapeKind::Line { .. } | ShapeKind::Group(_)),
            });
        }
        if let ShapeKind::Group(inner) = &shape.kind {
            targets(inner, next, out);
        }
    }
}

/// What the second walk over the shapes of a slide writes back.
struct Joined {
    path: String,
    routed: Routed,
    ends: [Option<(u32, u32)>; 2],
}

fn write_back(shapes: &mut [Shape], next: &mut usize, joined: &[Joined], marks: &[(usize, u32)]) {
    for shape in shapes {
        let order = *next;
        *next += 1;
        if let Some((_, mark)) = marks.iter().find(|(o, _)| *o == order) {
            shape.mark = Some(*mark);
        }
        match &mut shape.kind {
            ShapeKind::Line {
                preset,
                flip_h,
                flip_v,
                ends,
                ..
            } => {
                if let Some(j) = joined.iter().find(|j| j.path == shape.path) {
                    shape.frame = j.routed.frame;
                    shape.rotate = j.routed.rotate;
                    *preset = j.routed.preset;
                    *flip_h = j.routed.flip_h;
                    *flip_v = j.routed.flip_v;
                    *ends = j.ends;
                }
            }
            ShapeKind::Group(inner) => {
                write_back(inner, next, joined, marks);
                if let Some(frame) = around(inner) {
                    shape.frame = frame;
                }
            }
            _ => {}
        }
    }
}

/// The smallest frame around shapes.
fn around(shapes: &[Shape]) -> Option<Rect> {
    let mut flat = Vec::new();
    crate::scene::flat(shapes, &mut flat);
    let first = flat.first()?.frame;
    let (mut l, mut t, mut r, mut b) = (first.x, first.y, first.right(), first.bottom());
    for s in &flat[1..] {
        // A turned connector reaches as far as its frame turned back.
        let f = if matches!(s.kind, ShapeKind::Line { .. }) && s.rotate != 0.0 {
            let (cx, cy) = (s.frame.x + s.frame.w / 2.0, s.frame.y + s.frame.h / 2.0);
            Rect::new(
                cx - s.frame.h / 2.0,
                cy - s.frame.w / 2.0,
                s.frame.h,
                s.frame.w,
            )
        } else {
            s.frame
        };
        l = l.min(f.x);
        t = t.min(f.y);
        r = r.max(f.right());
        b = b.max(f.bottom());
    }
    Some(Rect::new(l, t, r - l, b - t))
}

fn set_part(shapes: &mut [Shape], part: usize) {
    for shape in shapes {
        shape.part_of = Some(part);
        if let ShapeKind::Group(inner) = &mut shape.kind {
            set_part(inner, part);
        }
    }
}

/// The outline as DrawingML wants it: whole numbers in the frame's size.
fn geometry_of(items: &[PathItem], origin: Point, size: (f64, f64), frame: Rect) -> Geometry {
    let (w, h) = (
        Emu::from_pt(frame.w.max(0.0)).0,
        Emu::from_pt(frame.h.max(0.0)).0,
    );
    let fx = if size.0 > 0.0 { w as f64 / size.0 } else { 0.0 };
    let fy = if size.1 > 0.0 { h as f64 / size.1 } else { 0.0 };
    let x = |p: Point| ((p.x - origin.x) * fx).round() as i64;
    let y = |p: Point| ((p.y - origin.y) * fy).round() as i64;
    let commands = items
        .iter()
        .map(|item| match *item {
            PathItem::Move(p) => PathCommand::MoveTo(x(p), y(p)),
            PathItem::Line(p) => PathCommand::LineTo(x(p), y(p)),
            PathItem::Cubic(a, b, c) => PathCommand::CubicTo(x(a), y(a), x(b), y(b), x(c), y(c)),
            PathItem::Close => PathCommand::Close,
        })
        .collect();
    Geometry::Custom(vec![Path {
        w,
        h,
        fill: true,
        stroke: true,
        commands,
    }])
}

impl Builder<'_> {
    /// A shape with an outline, a fill, a line and perhaps text.
    pub(crate) fn outline(
        &mut self,
        look: &Look,
        geometry: Geometry,
        frame: Rect,
        path: &str,
    ) -> Shape {
        let fill = match look.fill {
            Some(spec) => fill_of(spec),
            None if look.filled => Fill::Solid(self.design.panel),
            None => Fill::None,
        };
        // Text on the shape contrasts with its fill.
        let dark = Color::scheme(SchemeColor::Tx1);
        let ink = match &fill {
            Fill::Solid(c) => {
                let bg = self.design.rgb(c);
                let on_dark = self.design.slot(SchemeColor::Tx1);
                let on_light = self.design.slot(SchemeColor::Bg1);
                if kheru_ooxml::color::contrast(on_dark, bg)
                    >= kheru_ooxml::color::contrast(on_light, bg)
                {
                    dark
                } else {
                    Color::scheme(SchemeColor::Bg1)
                }
            }
            _ => dark,
        };
        let blocks: Vec<(&Block, usize)> = look.content.0.iter().zip(0..).collect();
        let size = self.pt(16.0);
        let mut style = look.style.clone();
        if style.align.is_none() {
            style.align = Some(Align::Center);
        }
        let mut text = self.free_text(&blocks, size, ink, &style, &format!("{path}/content"));
        let inset = look
            .inset
            .map_or(8.0 * self.scale(), |l| l.0.clamp(0.0, 200.0));
        text.insets = [inset; 4];
        text.anchor = look.valign.unwrap_or(VAlign::Middle);
        self.fit_text(&mut text, frame.w, frame.h, path);
        let line = match look.stroke {
            Some(s) => line_of(s, ink, 1.0),
            // A curve without a fill would not be seen without a line.
            None if !look.filled && matches!(fill, Fill::None) => {
                Line::solid(dark, Emu::from_pt(1.5))
            }
            None => Line::none(),
        };
        let mut shape = Shape::new(
            look.name,
            frame,
            ShapeKind::Text(Box::new(TextShape {
                text,
                ph: None,
                inherit_frame: false,
                geometry,
                fill: Some(fill),
                line: Some(line),
                shadow: look.shadow,
            })),
        );
        shape.path = path.to_owned();
        // A shape that says nothing, in text or in a description, is
        // decoration: a screen reader passes it over.
        let silent = matches!(&shape.kind, ShapeKind::Text(t) if t.text.is_blank());
        match self.described(look.alt, path) {
            Some(alt) if !alt.is_empty() => shape.alt = Some(alt),
            _ if silent => shape.alt = Some(String::new()),
            // A shape with text is read out as its text.
            _ => {}
        }
        Self::finish_place(&mut shape, look.place);
        shape
    }

    /// The outline of a curve or polygon: its pieces, the corner its area
    /// starts at, and the size of that area. Problems are reported once,
    /// when `report` is set.
    fn pieces(
        &mut self,
        block: &Block,
        path: &str,
        report: bool,
    ) -> Option<(Vec<PathItem>, Point, (f64, f64))> {
        let (items, view) = match block {
            Block::Curve(e) => {
                let view = match e.view.as_deref() {
                    None => None,
                    Some([w, h]) if *w > 0.0 && *h > 0.0 && *w <= 1.0e5 && *h <= 1.0e5 => {
                        Some((*w, *h))
                    }
                    Some(_) => {
                        if report {
                            self.error(
                                &format!("{path}/view"),
                                "\"view\" is the width and height the outline was drawn in",
                                Some("for example [24, 24]"),
                            );
                        }
                        return None;
                    }
                };
                (e.path.build(), view)
            }
            Block::Polygon(e) => {
                let items = match e.sides {
                    Some(n) if !(3..=100).contains(&n) => {
                        if report {
                            self.error(
                                &format!("{path}/sides"),
                                "a polygon has 3 to 100 sides",
                                None,
                            );
                        }
                        return None;
                    }
                    Some(n) => curve::regular_polygon(n, 100.0),
                    None => {
                        let sound = e.points.len() <= curve::MAX_STEPS
                            && e.points
                                .iter()
                                .all(|p| p.len() == 2 && p.iter().all(|v| v.abs() <= 1.0e5));
                        if !sound {
                            if report {
                                self.error(
                                    &format!("{path}/points"),
                                    format!(
                                        "the points of a polygon are at most {} pairs [x, y]",
                                        curve::MAX_STEPS
                                    ),
                                    None,
                                );
                            }
                            return None;
                        }
                        curve::closed(e.points.iter().map(|p| Point::new(p[0], p[1])))
                    }
                };
                (items, None)
            }
            _ => return None,
        };
        let bounds = curve::bounds(&items);
        let Some((min, max)) = bounds else {
            if report {
                self.error(
                    path,
                    "the outline draws nothing",
                    Some("give it at least two points, such as \"M 0 0 L 100 50\""),
                );
            }
            return None;
        };
        Some(match view {
            Some(size) => (items, Point::ZERO, size),
            None => (items, min, (max.x - min.x, max.y - min.y)),
        })
    }

    /// The size a curve or polygon has when nothing limits it: what the
    /// author asks for, or the size of its outline in points.
    pub(crate) fn drawing_size(&mut self, block: &Block, path: &str) -> (f64, f64) {
        let Some((_, _, natural)) = self.pieces(block, path, false) else {
            return (1.0, 1.0);
        };
        let (sw, sh) = (self.design.size.width, self.design.size.height);
        let place = block.place();
        let w = place.and_then(|p| p.width).map(|d| d.resolve(sw));
        let h = place.and_then(|p| p.height).map(|d| d.resolve(sh));
        let aspect = if natural.0 > 0.0 && natural.1 > 0.0 {
            Some(natural.0 / natural.1)
        } else {
            None
        };
        let (w, h) = match (w, h, aspect) {
            (Some(w), Some(h), _) => (w, h),
            (Some(w), None, Some(a)) => (w, w / a),
            (None, Some(h), Some(a)) => (h * a, h),
            (Some(w), None, None) => (w, natural.1),
            (None, Some(h), None) => (natural.0, h),
            (None, None, _) => natural,
        };
        (w.max(0.0), h.max(0.0))
    }

    /// A curve or a polygon. Without a frame its numbers are points of
    /// the slide.
    pub(crate) fn drawing(
        &mut self,
        block: &Block,
        frame: Option<Rect>,
        path: &str,
    ) -> Option<Shape> {
        let (items, origin, size) = self.pieces(block, path, true)?;
        let frame = match frame {
            None => Rect::new(origin.x, origin.y, size.0, size.1),
            Some(room) => {
                // As large as asked for, but not larger than the room, and
                // in the middle of it.
                if block.place().is_some_and(Place::is_explicit) {
                    room
                } else {
                    let (w, h) = self.drawing_size(block, path);
                    let fit = [room.w / w.max(1.0e-9), room.h / h.max(1.0e-9), 1.0]
                        .into_iter()
                        .fold(f64::INFINITY, f64::min);
                    let (w, h) = (w * fit, h * fit);
                    Rect::new(
                        room.x + (room.w - w) / 2.0,
                        room.y + (room.h - h) / 2.0,
                        w,
                        h,
                    )
                }
            }
        };
        let geometry = geometry_of(&items, origin, size, frame);
        let shape = match block {
            Block::Curve(e) => self.outline(
                &Look {
                    name: "Curve",
                    content: &e.content,
                    fill: e.fill.as_ref(),
                    stroke: e.stroke.as_ref(),
                    inset: e.inset,
                    valign: e.valign,
                    shadow: e.shadow,
                    alt: e.alt.as_deref(),
                    place: &e.place,
                    style: &e.style,
                    filled: false,
                },
                geometry,
                frame,
                path,
            ),
            Block::Polygon(e) => self.outline(
                &Look {
                    name: "Polygon",
                    content: &e.content,
                    fill: e.fill.as_ref(),
                    stroke: e.stroke.as_ref(),
                    inset: e.inset,
                    valign: e.valign,
                    shadow: e.shadow,
                    alt: e.alt.as_deref(),
                    place: &e.place,
                    style: &e.style,
                    filled: true,
                },
                geometry,
                frame,
                path,
            ),
            _ => return None,
        };
        if frame.right() < 0.0
            || frame.bottom() < 0.0
            || frame.x > self.design.size.width
            || frame.y > self.design.size.height
        {
            self.warn(path, "the element lies outside the slide", None);
        }
        Some(shape)
    }

    /// A group: its elements, each placed on the slide by itself.
    pub(crate) fn group_el(&mut self, e: &GroupEl, ink: Color, path: &str, out: &mut Vec<Shape>) {
        if self.group_depth >= MAX_GROUP_DEPTH {
            self.error(
                path,
                format!("groups lie at most {MAX_GROUP_DEPTH} deep in each other"),
                None,
            );
            return;
        }
        let mut inner = Vec::new();
        self.group_depth += 1;
        for (i, block) in e.elements.0.iter().enumerate() {
            let p = format!("{path}/elements/{i}");
            if matches!(block, Block::Table(_)) {
                self.error(
                    &p,
                    "a table cannot be part of a group",
                    Some("place the table beside the group"),
                );
                continue;
            }
            if !(block.is_text()
                || block.places_itself()
                || block.place().is_some_and(Place::is_explicit))
            {
                self.warn(
                    &p,
                    "the element has no position and was placed in the middle of the slide",
                    Some("give it \"x\", \"y\", \"width\" and \"height\", or an \"area\""),
                );
            }
            self.place_explicit(block, ink, &p, &mut inner);
        }
        self.group_depth -= 1;
        if inner.is_empty() {
            self.warn(path, "the group is empty", None);
            return;
        }
        let part = self.group();
        set_part(&mut inner, part);
        let frame = around(&inner).unwrap_or_default();
        let mut shape = Shape::new("Group", frame, ShapeKind::Group(inner));
        shape.path = path.to_owned();
        shape.alt = self
            .described(e.alt.as_deref(), path)
            .filter(|a| !a.is_empty());
        if let Some(n) = e.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
            shape.name = n.chars().take(120).collect();
            shape.named = true;
        }
        out.push(shape);
    }

    /// A line. One that names elements finds its way when the slide is
    /// complete.
    pub(crate) fn line_el(&mut self, e: &LineEl, ink: Color, path: &str) -> Option<Shape> {
        let (sw, sh) = (self.design.size.width, self.design.size.height);
        let end = |a: Arrow| -> Option<LineEnd> {
            let kind = match a {
                Arrow::None => return None,
                Arrow::Arrow => "arrow",
                Arrow::Triangle => "triangle",
                Arrow::Circle => "oval",
                Arrow::Diamond => "diamond",
            };
            Some(LineEnd { kind, size: "med" })
        };
        let mut line = e.stroke.as_ref().map_or_else(
            || Line::solid(ink, Emu::from_pt(1.5)),
            |s| line_of(s, ink, 1.5),
        );
        line.head = end(e.start);
        line.tail = end(e.end);
        line.cap = Some("rnd");
        let routed = match (&e.from, &e.to) {
            (End::At(x1, y1), End::At(x2, y2)) => route(
                Anchor {
                    at: Point::new(x1.resolve(sw), y1.resolve(sh)),
                    side: None,
                },
                Anchor {
                    at: Point::new(x2.resolve(sw), y2.resolve(sh)),
                    side: None,
                },
                e.route,
                false,
            ),
            _ => {
                self.pending.push(Pending {
                    path: path.to_owned(),
                    from: e.from.clone(),
                    to: e.to.clone(),
                    route: e.route,
                });
                Routed {
                    frame: Rect::default(),
                    rotate: 0.0,
                    preset: "line",
                    flip_h: false,
                    flip_v: false,
                }
            }
        };
        let mut shape = Shape::new(
            "Line",
            routed.frame,
            ShapeKind::Line {
                line,
                preset: routed.preset,
                flip_h: routed.flip_h,
                flip_v: routed.flip_v,
                ends: [None, None],
            },
        );
        shape.rotate = routed.rotate;
        shape.path = path.to_owned();
        // A line is decoration unless it is described: an arrow that
        // means something can say what.
        shape.decorative = true;
        shape.alt = Some(self.described(e.alt.as_deref(), path).unwrap_or_default());
        if let Some(n) = e.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
            shape.name = n.chars().take(120).collect();
            shape.named = true;
        }
        Some(shape)
    }

    /// Lets the lines that name elements find them, now that every shape
    /// of the slide has its place.
    pub(crate) fn attach(&mut self, shapes: &mut [Shape]) {
        let pending = std::mem::take(&mut self.pending);
        if pending.is_empty() {
            return;
        }
        let mut known = Vec::new();
        targets(shapes, &mut 0, &mut known);
        let (sw, sh) = (self.design.size.width, self.design.size.height);
        let mut joined = Vec::new();
        let mut marks: Vec<(usize, u32)> = Vec::new();
        for line in &pending {
            // Where each end is, roughly: the middle of its element.
            let mut found: [Option<&Target>; 2] = [None, None];
            let mut sound = true;
            for (i, (end, key)) in [(&line.from, "from"), (&line.to, "to")].iter().enumerate() {
                let End::Shape(name, _) = end else { continue };
                let at = format!("{}/{key}", line.path);
                let mut same = known.iter().filter(|t| t.name == *name);
                match same.next() {
                    Some(t) if !t.joins => {
                        self.error(
                            &at,
                            format!(
                                "\"{name}\" is a line or a group; a line ends at a single element"
                            ),
                            None,
                        );
                        sound = false;
                    }
                    Some(t) => {
                        if same.next().is_some() {
                            self.warn(
                                &at,
                                format!("several elements are named \"{name}\"; the line goes to the first"),
                                Some("give every element a name of its own"),
                            );
                        }
                        found[i] = Some(t);
                    }
                    None => {
                        let hint =
                            crate::decode::closest(name, known.iter().map(|t| t.name.as_str()))
                                .map(|c| format!("did you mean \"{c}\"?"))
                                .unwrap_or_else(|| {
                                    "give the element a \"name\" and use it here".to_owned()
                                });
                        self.error(
                            &at,
                            format!("no element of the slide is named \"{name}\""),
                            Some(&hint),
                        );
                        sound = false;
                    }
                }
            }
            if !sound {
                continue;
            }
            let middle = |end: &End, t: Option<&Target>| match (end, t) {
                (End::At(x, y), _) => Point::new(x.resolve(sw), y.resolve(sh)),
                (_, Some(t)) => {
                    Point::new(t.frame.x + t.frame.w / 2.0, t.frame.y + t.frame.h / 2.0)
                }
                _ => Point::ZERO,
            };
            let rough = [middle(&line.from, found[0]), middle(&line.to, found[1])];
            let mut anchors = [Anchor {
                at: Point::ZERO,
                side: None,
            }; 2];
            let mut ends = [None, None];
            for (i, end) in [&line.from, &line.to].into_iter().enumerate() {
                anchors[i] = match (end, found[i]) {
                    (End::Shape(_, side), Some(t)) => {
                        // Left to itself the line takes the side that
                        // faces the other end, or the next best one that
                        // has a point to hold on to.
                        let side = match side {
                            Side::Auto => {
                                let order = facing(t.frame, rough[1 - i]);
                                order
                                    .into_iter()
                                    .find(|s| t.sites[side_index(*s)].is_some())
                                    .unwrap_or(order[0])
                            }
                            s => *s,
                        };
                        match t.sites[side_index(side)] {
                            Some(number) => {
                                let mark = match marks.iter().find(|(o, _)| *o == t.order) {
                                    Some((_, m)) => *m,
                                    None => {
                                        let m = marks.len() as u32 + 1;
                                        marks.push((t.order, m));
                                        m
                                    }
                                };
                                ends[i] = Some((mark, number));
                            }
                            None => self.warn(
                                &line.path,
                                format!(
                                    "the line ends at \"{}\" but is not attached to it: this kind of element has no point to hold on to in the middle of that side",
                                    t.name
                                ),
                                Some("the line does not follow when the element is moved in PowerPoint"),
                            ),
                        }
                        Anchor {
                            at: side_point(t.frame, t.rotate, side),
                            side: Some(side),
                        }
                    }
                    _ => Anchor {
                        at: rough[i],
                        side: None,
                    },
                };
            }
            let attached = ends.iter().any(Option::is_some);
            joined.push(Joined {
                path: line.path.clone(),
                routed: route(anchors[0], anchors[1], line.route, attached),
                ends,
            });
        }
        write_back(shapes, &mut 0, &joined, &marks);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchor(x: f64, y: f64, side: Option<Side>) -> Anchor {
        Anchor {
            at: Point::new(x, y),
            side,
        }
    }

    /// Where a connector of PowerPoint starts and ends on the slide: it
    /// runs from the top left to the bottom right of its box, is mirrored,
    /// and then turned around the middle of the box.
    fn ends(r: &Routed) -> [(f64, f64); 2] {
        let (cx, cy) = (r.frame.x + r.frame.w / 2.0, r.frame.y + r.frame.h / 2.0);
        let (sin, cos) = r.rotate.to_radians().sin_cos();
        [(-1.0, -1.0), (1.0, 1.0)].map(|(u, v): (f64, f64)| {
            let u = if r.flip_h { -u } else { u } * r.frame.w / 2.0;
            let v = if r.flip_v { -v } else { v } * r.frame.h / 2.0;
            (
                (cx + u * cos - v * sin).round(),
                (cy + u * sin + v * cos).round(),
            )
        })
    }

    #[test]
    fn a_connector_runs_from_its_start_to_its_end() {
        let sides = [
            None,
            Some(Side::Top),
            Some(Side::Right),
            Some(Side::Bottom),
            Some(Side::Left),
        ];
        for way in [Route::Straight, Route::Elbow, Route::Curved] {
            for (bx, by) in [(300.0, 200.0), (300.0, 20.0), (10.0, 200.0), (10.0, 20.0)] {
                for a in sides {
                    for b in sides {
                        let r = route(anchor(100.0, 100.0, a), anchor(bx, by, b), way, true);
                        assert_eq!(
                            ends(&r),
                            [(100.0, 100.0), (bx, by)],
                            "{way:?} {a:?} {b:?} to {bx} {by}: {r:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_connector_leaves_at_the_side_it_is_told() {
        let r = route(
            anchor(0.0, 0.0, Some(Side::Right)),
            anchor(100.0, 50.0, Some(Side::Left)),
            Route::Elbow,
            true,
        );
        assert_eq!((r.preset, r.rotate), ("bentConnector3", 0.0));
        let r = route(
            anchor(0.0, 0.0, Some(Side::Bottom)),
            anchor(100.0, 50.0, Some(Side::Top)),
            Route::Elbow,
            true,
        );
        assert_eq!((r.preset, r.rotate), ("bentConnector3", 90.0));
        let r = route(
            anchor(0.0, 0.0, Some(Side::Right)),
            anchor(100.0, 50.0, Some(Side::Top)),
            Route::Curved,
            true,
        );
        assert_eq!((r.preset, r.rotate), ("curvedConnector2", 0.0));
    }

    #[test]
    fn the_side_that_faces_a_point_is_found() {
        let f = Rect::new(100.0, 100.0, 200.0, 50.0);
        assert_eq!(
            facing(f, Point::new(500.0, 130.0)),
            [Side::Right, Side::Bottom, Side::Top, Side::Left]
        );
        assert_eq!(facing(f, Point::new(0.0, 130.0))[0], Side::Left);
        assert_eq!(
            facing(f, Point::new(220.0, 400.0)),
            [Side::Bottom, Side::Right, Side::Left, Side::Top]
        );
        assert_eq!(facing(f, Point::new(180.0, 0.0))[0], Side::Top);
        let p = side_point(f, 0.0, Side::Bottom);
        assert_eq!((p.x, p.y), (200.0, 150.0));
        // Turned by a quarter, the bottom points to the left.
        let p = side_point(f, 90.0, Side::Bottom);
        assert_eq!((p.x.round(), p.y.round()), (175.0, 125.0));
    }

    #[test]
    fn the_table_of_connection_points_is_sorted() {
        assert!(SITES.windows(2).all(|w| w[0].0 < w[1].0));
        for (name, points) in SITES {
            assert!(kheru_ooxml::drawing::preset(name).is_some(), "{name}");
            assert!(points.iter().any(Option::is_some), "{name}");
        }
        let rect = sites(&Geometry::rect());
        assert_eq!(rect, [Some(0), Some(3), Some(2), Some(1)]);
        // An arrow to the right has points at its tip and its tail only.
        let arrow = sites(&Geometry::Preset("rightArrow", Vec::new()));
        assert_eq!(arrow, [None, Some(3), None, Some(1)]);
    }
}
