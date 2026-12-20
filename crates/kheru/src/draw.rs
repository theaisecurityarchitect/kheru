//! Drawings: outlines of the author's own, polygons, groups, and lines
//! that stay attached to the elements they join.

use kheru_ooxml::color::{Color, SchemeColor};
use kheru_ooxml::drawing::{Fill, Geometry, Line, LineEnd, MID_SITES, Path, PathCommand, Sites};
use kheru_ooxml::units::Emu;

use std::collections::{BTreeMap, BTreeSet};

use crate::curve::{self, PathItem, Point};
use crate::layout::{Builder, fill_of, line_of};
use crate::model::{
    Align, Arrow, Block, Content, CurveEl, End, Flip, GroupEl, Icon, IconEl, LineEl, Mask,
    OwnIcons, Place, Route, Side, TextStyle, VAlign, View,
};
use crate::scene::{Rect, Shape, ShapeKind, TextShape};
use crate::values::{Dim, FillSpec, Finish, Length, Paint, StrokeSpec};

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
    pub finish: &'e Finish,
    pub alt: Option<&'e str>,
    pub place: &'e Place,
    pub style: &'e TextStyle,
    /// The colour of text and lines where the outline is not filled.
    pub ink: Color,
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
        Geometry::Custom(..) => [Some(0), Some(3), Some(2), Some(1)],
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
    ("pentagon", [Some(0), None, Some(3), None]),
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
pub(crate) struct Anchor {
    pub at: Point,
    /// The side of an element the line leaves from, if it is at one.
    pub side: Option<Side>,
}

/// A line that found its way.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Routed {
    pub frame: Rect,
    pub rotate: f64,
    pub preset: &'static str,
    pub flip_h: bool,
    pub flip_v: bool,
    /// Where the way turns, if not in the middle.
    pub bend: Option<i64>,
    /// Whether the line keeps clear of the elements it joins: it leaves
    /// and arrives from outside.
    pub clear: bool,
}

/// How far a line that has to turn back reaches beyond its ends, in points.
const DETOUR: f64 = 24.0;

/// The direction a side looks in.
fn outward(side: Side) -> (f64, f64) {
    match side {
        Side::Top => (0.0, -1.0),
        Side::Bottom => (0.0, 1.0),
        Side::Left => (-1.0, 0.0),
        Side::Right | Side::Auto => (1.0, 0.0),
    }
}

/// The side of the slide a side of a turned element looks to.
fn turned(side: Side, rotate: f64) -> Side {
    const ROUND: [Side; 4] = [Side::Top, Side::Right, Side::Bottom, Side::Left];
    let quarters = (rotate / 90.0).round().rem_euclid(4.0) as usize;
    ROUND[(side_index(side) + quarters) % 4]
}

fn is_level(side: Side) -> bool {
    matches!(side, Side::Left | Side::Right)
}

/// The frame, turn and mirroring that make a connector of PowerPoint run
/// from `a` to `b`.
pub(crate) fn route(a: Anchor, b: Anchor, way: Route, attached: bool) -> Routed {
    let (dx, dy) = (b.at.x - a.at.x, b.at.y - a.at.y);
    let boxed = Rect::new(a.at.x.min(b.at.x), a.at.y.min(b.at.y), dx.abs(), dy.abs());
    // A side looks towards a way if it does not look back along it.
    let looks = |side: Option<Side>, dx: f64, dy: f64| {
        side.is_none_or(|s| {
            let (ox, oy) = outward(s);
            // A straight line may come in at a slant.
            ox * dx + oy * dy >= -0.01 - 0.5 * dx.hypot(dy)
        })
    };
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
            bend: None,
            clear: looks(a.side, dx, dy) && looks(b.side, -dx, -dy),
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
    // The way along the direction the line leaves in.
    let along = if start_level { dx } else { dy };
    let sense = |side: Option<Side>| {
        side.map(|s| {
            let (ox, oy) = outward(s);
            ox + oy
        })
    };
    // Two sides that look the same way: the line goes out beyond both of
    // them and comes back.
    let same = match (sense(a.side), sense(b.side)) {
        (Some(s), Some(e)) if start_level == end_level && s == e => Some(s),
        _ => None,
    };
    // The way is then a share of the box, which must not be empty.
    let length = if same.is_some() {
        along.abs().max(1.0)
    } else {
        along.abs()
    };
    let bend = same.map(|s| {
        let sign = if along < 0.0 { -1.0 } else { 1.0 };
        // How far beyond the start the turn lies, seen along the box.
        let turn = if s > 0.0 {
            along.max(0.0) + DETOUR
        } else {
            along.min(0.0) - DETOUR
        };
        (turn * sign / length * 100_000.0).round() as i64
    });
    let clear = bend.is_some()
        || if start_level == end_level {
            let (x, y) = if start_level { (dx, 0.0) } else { (0.0, dy) };
            looks(a.side, x, y) && looks(b.side, -x, -y)
        } else {
            let (x, y) = if start_level { (dx, 0.0) } else { (0.0, dy) };
            let (u, v) = if end_level { (dx, 0.0) } else { (0.0, dy) };
            looks(a.side, x, y) && looks(b.side, -u, -v)
        };
    if start_level {
        Routed {
            frame: Rect::new(boxed.x, boxed.y, length, boxed.h),
            rotate: 0.0,
            preset,
            flip_h: dx < 0.0,
            flip_v: dy < 0.0,
            bend,
            clear,
        }
    } else {
        // The connector leaves to the right; turned by a quarter it leaves
        // downwards. Its box is then as wide as the way is high.
        let (cx, cy) = (boxed.x + boxed.w / 2.0, boxed.y + length / 2.0);
        Routed {
            frame: Rect::new(cx - length / 2.0, cy - boxed.w / 2.0, length, boxed.w),
            rotate: 90.0,
            preset,
            flip_h: dy < 0.0,
            flip_v: dx > 0.0,
            bend,
            clear,
        }
    }
}

/// A point given as shares of a frame that may be turned.
pub(crate) fn point_on(frame: Rect, rotate: f64, share: (f64, f64)) -> Point {
    let (cx, cy) = (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
    let (ox, oy) = ((share.0 - 0.5) * frame.w, (share.1 - 0.5) * frame.h);
    let (sin, cos) = rotate.to_radians().sin_cos();
    Point::new(cx + ox * cos - oy * sin, cy + ox * sin + oy * cos)
}

/// The middles of the top, right, bottom and left side.
const MIDDLES: [(f64, f64); 4] = [(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)];

/// The sides of a frame, the one that faces a point first and the one
/// that looks away from it last. The sides turn with the frame.
fn facing(frame: Rect, rotate: f64, towards: Point) -> [Side; 4] {
    let (cx, cy) = (frame.x + frame.w / 2.0, frame.y + frame.h / 2.0);
    let (dx, dy) = (towards.x - cx, towards.y - cy);
    // Seen from the element, as if it stood upright.
    let (sin, cos) = rotate.to_radians().sin_cos();
    let (dx, dy) = (dx * cos + dy * sin, dy * cos - dx * sin);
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
    /// Where the top, right, bottom and left point lie, as shares of the
    /// frame.
    points: [(f64, f64); 4],
    /// The place among all shapes of the slide, groups included.
    order: usize,
    /// Whether a line can end here at all.
    joins: bool,
    /// Whether it lies beside the slide.
    unseen: bool,
    /// The number lines already know it by.
    mark: Option<u32>,
    /// Whether it stays upright when its group is turned.
    stiff: bool,
}

/// The numbers of the connection points at the top, right, bottom and left
/// of an outline, and where they lie, as shares of the frame.
pub(crate) fn sites_of(geometry: &Geometry) -> ([Option<u32>; 4], [(f64, f64); 4]) {
    let points = match geometry {
        // Written in the order of a rectangle: top, left, bottom, right.
        Geometry::Custom(_, s) => {
            [s[0], s[3], s[2], s[1]].map(|(x, y)| (f64::from(x) / 1.0e5, f64::from(y) / 1.0e5))
        }
        _ => MIDDLES,
    };
    (sites(geometry), points)
}

/// In a mirrored shape the point on the left is the one that was made for
/// the right.
pub(crate) fn mirrored<T>(flip: (bool, bool), sites: &mut [T; 4], points: &mut [(f64, f64); 4]) {
    if flip.0 {
        sites.swap(1, 3);
        points.swap(1, 3);
        points.iter_mut().for_each(|p| p.0 = 1.0 - p.0);
    }
    if flip.1 {
        sites.swap(0, 2);
        points.swap(0, 2);
        points.iter_mut().for_each(|p| p.1 = 1.0 - p.1);
    }
}

fn targets(shapes: &[Shape], next: &mut usize, out: &mut Vec<Target>) {
    for shape in shapes {
        let order = *next;
        *next += 1;
        if shape.named {
            let (mut sites, mut points) = outline_of(shape)
                .as_ref()
                .map_or(([None; 4], MIDDLES), sites_of);
            mirrored(shape.flip, &mut sites, &mut points);
            out.push(Target {
                name: shape.name.clone(),
                frame: shape.frame,
                rotate: shape.rotate,
                sites,
                points,
                order,
                joins: !shape.unseen
                    && !matches!(shape.kind, ShapeKind::Line { .. } | ShapeKind::Group(_)),
                unseen: shape.unseen,
                mark: shape.mark,
                stiff: matches!(shape.kind, ShapeKind::Table(_) | ShapeKind::Chart(..)),
            });
        }
        if let ShapeKind::Group(inner) = &shape.kind {
            targets(inner, next, out);
        }
    }
}

/// What the second walk over the shapes of a slide writes back.
struct Joined {
    routed: Routed,
    ends: [Option<(u32, u32)>; 2],
}

fn write_back(
    shapes: &mut [Shape],
    next: &mut usize,
    joined: &BTreeMap<String, Joined>,
    marks: &BTreeMap<usize, u32>,
) {
    for shape in shapes {
        let order = *next;
        *next += 1;
        if let Some(mark) = marks.get(&order) {
            shape.mark = Some(*mark);
        }
        match &mut shape.kind {
            ShapeKind::Line {
                preset,
                flip_h,
                flip_v,
                bend,
                ends,
                ..
            } => {
                if let Some(j) = joined.get(&shape.path) {
                    shape.frame = j.routed.frame;
                    shape.rotate = j.routed.rotate;
                    *preset = j.routed.preset;
                    *flip_h = j.routed.flip_h;
                    *flip_v = j.routed.flip_v;
                    *bend = j.routed.bend;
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

/// The smallest frame around shapes, as they lie on the slide.
pub(crate) fn around(shapes: &[Shape]) -> Option<Rect> {
    let mut flat = Vec::new();
    crate::scene::flat(shapes, &mut flat);
    flat.iter()
        // A line that still looks for its ends has no place yet.
        .filter(|s| s.frame != Rect::default())
        .map(|s| {
            // A turned frame reaches as far as its corners.
            let f = s.frame;
            let (sin, cos) = s.rotate.to_radians().sin_cos();
            let (sin, cos) = (sin.abs(), cos.abs());
            let (w, h) = (f.w * cos + f.h * sin, f.w * sin + f.h * cos);
            let (cx, cy) = (f.x + f.w / 2.0, f.y + f.h / 2.0);
            (cx - w / 2.0, cy - h / 2.0, cx + w / 2.0, cy + h / 2.0)
        })
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
        .map(|(l, t, r, b)| Rect::new(l, t, r - l, b - t))
}

pub(crate) fn set_part(shapes: &mut [Shape], part: usize) {
    for shape in shapes {
        shape.part_of = Some(part);
        if let ShapeKind::Group(inner) = &mut shape.kind {
            set_part(inner, part);
        }
    }
}

/// The outline as DrawingML wants it: whole numbers in the frame's size.
pub(crate) fn geometry_of(
    items: &[PathItem],
    origin: Point,
    size: (f64, f64),
    frame: Rect,
) -> Geometry {
    let (w, h) = (
        Emu::from_pt(frame.w.max(0.0)).0,
        Emu::from_pt(frame.h.max(0.0)).0,
    );
    let fx = if size.0 > 0.0 { w as f64 / size.0 } else { 0.0 };
    let fy = if size.1 > 0.0 { h as f64 / size.1 } else { 0.0 };
    // A line without a height lies in the middle of its frame.
    let dx = if size.0 > 0.0 { 0.0 } else { w as f64 / 2.0 };
    let dy = if size.1 > 0.0 { 0.0 } else { h as f64 / 2.0 };
    let x = |p: Point| ((p.x - origin.x) * fx + dx).round() as i64;
    let y = |p: Point| ((p.y - origin.y) * fy + dy).round() as i64;
    let commands = items
        .iter()
        .map(|item| match *item {
            PathItem::Move(p) => PathCommand::MoveTo(x(p), y(p)),
            PathItem::Line(p) => PathCommand::LineTo(x(p), y(p)),
            PathItem::Cubic(a, b, c) => PathCommand::CubicTo(x(a), y(a), x(b), y(b), x(c), y(c)),
            PathItem::Close => PathCommand::Close,
        })
        .collect();
    let path = Path {
        w,
        h,
        fill: true,
        stroke: true,
        commands,
    };
    let sites: Sites = if size.0 > 0.0 && size.1 > 0.0 {
        curve::holds(items, origin, size)
            .map(|(x, y)| ((x * 1.0e5).round() as u32, (y * 1.0e5).round() as u32))
    } else {
        MID_SITES
    };
    Geometry::Custom(vec![path], sites)
}

/// Whether a shape looks the same when it is mirrored.
fn even(shape: &Shape) -> bool {
    match &shape.kind {
        ShapeKind::Text(t) => {
            matches!(
                t.geometry,
                Geometry::Preset("rect" | "roundRect" | "ellipse" | "diamond", _)
            ) && matches!(t.fill, None | Some(Fill::None | Fill::Solid(_)))
        }
        // PowerPoint cannot mirror tables and charts.
        ShapeKind::Table(_) | ShapeKind::Chart(..) => true,
        _ => false,
    }
}

/// Mirrors a shape in its own place.
pub(crate) fn mirror(shape: &mut Shape, (h, v): (bool, bool)) {
    // A line that is attached knows the sides by the shape's own numbers:
    // they have to change places with it.
    if even(shape) && shape.mark.is_none() {
        return;
    }
    if let ShapeKind::Line { flip_h, flip_v, .. } = &mut shape.kind {
        *flip_h ^= h;
        *flip_v ^= v;
    } else {
        shape.flip.0 ^= h;
        shape.flip.1 ^= v;
    }
}

/// How a group is mirrored and then turned around a point.
#[derive(Clone, Copy)]
struct Swing {
    middle: Point,
    turn: f64,
    flip: (bool, bool),
}

impl Swing {
    /// Around the common middle of shapes.
    fn of(shapes: &[Shape], turn: f64, flip: (bool, bool)) -> Option<Self> {
        let all = around(shapes)?;
        Some(Self {
            middle: Point::new(all.x + all.w / 2.0, all.y + all.h / 2.0),
            turn,
            flip,
        })
    }

    /// Where a point comes to lie.
    fn at(&self, p: Point) -> Point {
        let (sin, cos) = self.turn.to_radians().sin_cos();
        let sign = |flip: bool| if flip { -1.0 } else { 1.0 };
        let dx = (p.x - self.middle.x) * sign(self.flip.0);
        let dy = (p.y - self.middle.y) * sign(self.flip.1);
        Point::new(
            self.middle.x + dx * cos - dy * sin,
            self.middle.y + dx * sin + dy * cos,
        )
    }
}

/// Mirrors shapes and then turns them, as one, around their common middle.
///
/// Every shape gets its own new place, also those in groups: a group then
/// stands upright itself, and lines and checks need to know of no turned
/// groups. Says whether there was a table or chart, which only moves.
pub(crate) fn carry(shapes: &mut [Shape], turn: f64, flip: (bool, bool)) -> bool {
    Swing::of(shapes, turn, flip).is_some_and(|swing| carry_about(shapes, swing))
}

fn carry_about(shapes: &mut [Shape], swing: Swing) -> bool {
    let Swing { turn, flip, .. } = swing;
    let mut stiff = false;
    for shape in shapes {
        if let ShapeKind::Group(inner) = &mut shape.kind {
            stiff |= carry_about(inner, swing);
            shape.frame = around(inner).unwrap_or(shape.frame);
            continue;
        }
        let f = &mut shape.frame;
        let at = swing.at(Point::new(f.x + f.w / 2.0, f.y + f.h / 2.0));
        (f.x, f.y) = (at.x - f.w / 2.0, at.y - f.h / 2.0);
        if matches!(shape.kind, ShapeKind::Table(_) | ShapeKind::Chart(..)) {
            stiff = true;
            continue;
        }
        // Seen in a mirror, a turn goes the other way round.
        if flip.0 != flip.1 {
            shape.rotate = -shape.rotate;
        }
        shape.rotate = (shape.rotate + turn).rem_euclid(360.0);
        mirror(shape, flip);
    }
    stiff
}

/// Gives the lines of an icon another colour.
pub(crate) fn icon_color(shape: &mut Shape, color: Color) {
    if let ShapeKind::Text(t) = &mut shape.kind {
        if let Some(Fill::Solid(c)) = &mut t.fill {
            *c = color;
        }
        if let Some(line) = &mut t.line
            && let Some(Fill::Solid(c)) = &mut line.fill
        {
            *c = color;
        }
    }
}

/// The room a shape leaves for its text.
pub(crate) fn text_room(geometry: &Geometry, frame: Rect) -> Rect {
    let Geometry::Preset(name, handles) = geometry else {
        return frame;
    };
    let handle = |n: &str| {
        let found = handles.iter().find(|(h, _)| *h == n);
        found.map(|(_, v)| *v as f64)
    };
    let room = kheru_ooxml::rooms::room(name, &handle, frame.w, frame.h);
    Rect::new(
        frame.x + room.left,
        frame.y + room.top,
        room.right - room.left,
        room.bottom - room.top,
    )
}

/// An outline in a square, made smaller about the middle if `edge` around it
/// would not fit in: a picture ends at its sides.
fn within(items: &[PathItem], side: f64, edge: f64) -> Vec<PathItem> {
    let middle = side / 2.0;
    let mut far = 0.0_f64;
    let mut see = |p: &Point| far = far.max((p.x - middle).abs()).max((p.y - middle).abs());
    for item in items {
        match item {
            PathItem::Move(p) | PathItem::Line(p) => see(p),
            PathItem::Cubic(a, b, c) => [a, b, c].into_iter().for_each(&mut see),
            PathItem::Close => {}
        }
    }
    let by = ((middle - edge) / far.max(1.0e-9)).min(1.0);
    let to = |p: Point| Point::new(middle + (p.x - middle) * by, middle + (p.y - middle) * by);
    items
        .iter()
        .map(|item| match *item {
            PathItem::Move(p) => PathItem::Move(to(p)),
            PathItem::Line(p) => PathItem::Line(to(p)),
            PathItem::Cubic(a, b, c) => PathItem::Cubic(to(a), to(b), to(c)),
            PathItem::Close => PathItem::Close,
        })
        .collect()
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
            Fill::None => look.ink,
            _ => dark,
        };
        let idle = look.style.given();
        if look.content.0.is_empty() && !idle.is_empty() {
            self.warn(
                path,
                format!(
                    "there is no text that \"{}\" could be used for",
                    idle.join("\", \"")
                ),
                Some("\"fill\" and \"stroke\" colour the shape itself, \"content\" is its text"),
            );
        }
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
        // Text stands within the outline: a triangle has room for it only in
        // its middle.
        let room = text_room(&geometry, frame);
        self.fit_text(&mut text, room.w, room.h, path);
        let line = match look.stroke {
            Some(s) => line_of(s, ink, 1.0),
            // A curve without a fill would not be seen without a line.
            None if !look.filled && matches!(fill, Fill::None) => {
                Line::solid(ink, Emu::from_pt(1.5))
            }
            None => Line::none(),
        };
        let effects = self.finish(look.finish, frame, path);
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
                effects,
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
                let view = e.view.map(|View(w, h)| (w, h));
                (e.path.build(), view)
            }
            Block::Polygon(e) => {
                let wrong = match (e.sides, e.points.len()) {
                    (Some(_), 1..) => {
                        Some(("", "a polygon has either \"points\" or \"sides\"".into()))
                    }
                    (None, 0) => Some(("", "a polygon needs \"points\" or \"sides\"".into())),
                    (None, 1 | 2) => {
                        Some(("/points", "a polygon has at least three corners".into()))
                    }
                    (None, n) if n > curve::MAX_STEPS => Some((
                        "/points",
                        format!("a polygon has at most {} corners", curve::MAX_STEPS),
                    )),
                    _ => None,
                };
                if let Some((key, message)) = wrong {
                    if report {
                        self.error(&format!("{path}{key}"), message, None);
                    }
                    return None;
                }
                let items = match e.sides {
                    Some(n) => curve::regular_polygon(n.0, 100.0),
                    None => curve::closed(e.points.iter().map(|p| Point::new(p.0, p.1))),
                };
                (items, None)
            }
            _ => return None,
        };
        // A single spot is not an outline.
        let bounds = curve::bounds(&items).filter(|(min, max)| max.x > min.x || max.y > min.y);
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
        // Relative steps add up, so the sum is looked at as well; and an
        // outline that has a view lies in it or near it.
        let (least, most, says) = match view {
            Some((w, h)) => (
                Point::new(-10.0 * w, -10.0 * h),
                Point::new(11.0 * w, 11.0 * h),
                "the outline reaches far beyond its \"view\"",
            ),
            None => (
                Point::new(-curve::MAX_NUMBER, -curve::MAX_NUMBER),
                Point::new(curve::MAX_NUMBER, curve::MAX_NUMBER),
                "the outline reaches too far",
            ),
        };
        if !(min.x >= least.x && min.y >= least.y && max.x <= most.x && max.y <= most.y) {
            if report {
                self.error(path, says, None);
            }
            return None;
        }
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
        ink: Color,
        path: &str,
    ) -> Option<Shape> {
        let (items, origin, size) = self.pieces(block, path, true)?;
        self.outline_pieces = self.outline_pieces.saturating_add(items.len());
        if self.outline_pieces > self.limits.max_outline_pieces {
            self.stop(
                path,
                format!(
                    "all curves and polygons together have more than {} pieces",
                    self.limits.max_outline_pieces
                ),
            );
            return None;
        }
        let frame = match frame {
            None => Rect::new(origin.x, origin.y, size.0, size.1),
            Some(room) => {
                // As large as asked for, but not larger than the room, and
                // in the middle of it.
                let place = block.place();
                // A place on the grid is filled as far as the proportions
                // allow.
                let grid = place
                    .is_some_and(|p| p.area.is_some() && p.width.is_none() && p.height.is_none());
                if place.is_some_and(Place::is_explicit) && !grid {
                    room
                } else {
                    let (w, h) = self.drawing_size(block, path);
                    let most = if grid { f64::INFINITY } else { 1.0 };
                    let fit = [room.w / w.max(1.0e-9), room.h / h.max(1.0e-9), most]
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
                    finish: &e.finish,
                    alt: e.alt.as_deref(),
                    place: &e.place,
                    style: &e.style,
                    ink,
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
                    finish: &e.finish,
                    alt: e.alt.as_deref(),
                    place: &e.place,
                    style: &e.style,
                    ink,
                    filled: true,
                },
                geometry,
                frame,
                path,
            ),
            _ => return None,
        };
        // Where the outline itself lies: with a view it may reach beyond
        // its frame, which is all the other checks see.
        if let Some((min, max)) = curve::bounds(&items) {
            let on = |p: Point| {
                let share = |v: f64, from: f64, size: f64| {
                    if size > 0.0 { (v - from) / size } else { 0.5 }
                };
                Point::new(
                    frame.x + share(p.x, origin.x, size.0) * frame.w,
                    frame.y + share(p.y, origin.y, size.1) * frame.h,
                )
            };
            let (min, max) = (on(min), on(max));
            let (sw, sh) = (self.design.size.width, self.design.size.height);
            if max.x < 0.0 || max.y < 0.0 || min.x > sw || min.y > sh {
                self.warn(path, "the element lies outside the slide", None);
            } else if shape.rotate == 0.0
                && (min.x < frame.x.min(0.0) - 0.5
                    || min.y < frame.y.min(0.0) - 0.5
                    || max.x > frame.right().max(sw) + 0.5
                    || max.y > frame.bottom().max(sh) + 0.5)
            {
                self.warn(
                    path,
                    "the outline reaches beyond its \"view\" and beyond the slide",
                    None,
                );
            }
        }
        Some(shape)
    }

    /// The size an icon has when nothing limits it.
    pub(crate) fn icon_side(&self, e: &IconEl) -> f64 {
        let (sw, sh) = (self.design.size.width, self.design.size.height);
        let w = e.place.width.map(|d| d.resolve(sw));
        let h = e.place.height.map(|d| d.resolve(sh));
        match (w, h) {
            (Some(w), Some(h)) => w.min(h),
            (Some(side), None) | (None, Some(side)) => side,
            (None, None) => 48.0 * self.scale(),
        }
        .max(1.0)
    }

    /// The outline of an icon in a square of [`crate::icons::SIDE`], and
    /// whether it is filled.
    fn icon_outline(&mut self, icon: Icon, path: &str) -> Option<(Vec<PathItem>, bool)> {
        let drawing = match icon {
            Icon::Kheru(drawing) => crate::icons::outline(drawing).map(|items| (items, false)),
            Icon::Own(i) => match self.own_icons.get(i) {
                Some((_, items, filled)) => Ok((items.clone(), *filled)),
                None => Err("the icon is missing".to_owned()),
            },
        };
        match drawing {
            // What is wrong with an icon of the document was said at the
            // icon itself.
            Ok((items, _)) if items.is_empty() => None,
            Ok(drawing) => Some(drawing),
            Err(problem) => {
                self.error(path, problem, None);
                None
            }
        }
    }

    /// Brings the icons of the document into the square Kheru draws its own
    /// in: whole, in their proportions, and in the middle of it.
    pub(crate) fn own_icons(&mut self, icons: &OwnIcons) {
        let side = crate::icons::SIDE;
        for (name, written, icon) in &icons.0 {
            let path = format!("/icons/{}", written.replace('~', "~0").replace('/', "~1"));
            let e = CurveEl {
                path: icon.path.clone(),
                view: icon.view,
                ..CurveEl::default()
            };
            let block = Block::Curve(Box::new(e));
            let mut items = Vec::new();
            if let Some((found, origin, size)) = self.pieces(&block, &path, true) {
                let by = side / size.0.max(size.1).max(1.0e-9);
                let shift = Point::new(
                    (side - size.0 * by) / 2.0 - origin.x * by,
                    (side - size.1 * by) / 2.0 - origin.y * by,
                );
                let to = |p: Point| Point::new(p.x * by + shift.x, p.y * by + shift.y);
                items = found
                    .into_iter()
                    .map(|item| match item {
                        PathItem::Move(p) => PathItem::Move(to(p)),
                        PathItem::Line(p) => PathItem::Line(to(p)),
                        PathItem::Cubic(a, b, c) => PathItem::Cubic(to(a), to(b), to(c)),
                        PathItem::Close => PathItem::Close,
                    })
                    .collect();
            }
            self.own_icons.push((name.clone(), items, icon.filled));
        }
    }

    /// An icon as the mark of a list: a picture, because PowerPoint takes
    /// nothing else there.
    pub(crate) fn icon_mark(&mut self, icon: Icon, color: &Color, path: &str) -> Option<usize> {
        const PIXELS: usize = 160;
        let (items, filled) = self.icon_outline(icon, path)?;
        let [r, g, b] = self.design.rgb(color);
        let which = match icon {
            Icon::Kheru(drawing) => drawing.to_owned(),
            Icon::Own(i) => format!("own {i}"),
        };
        let key = format!("icon {r:02x}{g:02x}{b:02x} {which}");
        self.drawn(&key, path, || {
            // Small as it is seen, the lines are a little stronger.
            let line = (!filled).then_some(2.6);
            let items = within(&items, crate::icons::SIDE, line.unwrap_or(0.0) / 2.0);
            let pieces: Vec<kheru_view::Piece> = items
                .iter()
                .map(|item| match *item {
                    PathItem::Move(p) => kheru_view::Piece::Move(p.x, p.y),
                    PathItem::Line(p) => kheru_view::Piece::Line(p.x, p.y),
                    PathItem::Cubic(a, b, c) => {
                        kheru_view::Piece::Cubic([a.x, a.y, b.x, b.y, c.x, c.y])
                    }
                    PathItem::Close => kheru_view::Piece::Close,
                })
                .collect();
            let side = crate::icons::SIDE;
            let cover = kheru_view::outline_cover(&pieces, side, line, PIXELS);
            kheru_ooxml::image::draw_png(PIXELS as u32, PIXELS as u32, |x, y| {
                [r, g, b, cover[y as usize * PIXELS + x as usize]]
            })
        })
    }

    /// The lines of an icon in a square. They are one shape, so that a
    /// click recolours all of them.
    pub(crate) fn icon(
        &mut self,
        icon: Icon,
        square: Rect,
        color: Color,
        thickness: Option<f64>,
        path: &str,
    ) -> Option<Shape> {
        let (items, filled) = self.icon_outline(icon, path)?;
        if filled && thickness.is_some() {
            self.warn(
                &format!("{path}/thickness"),
                "this icon is filled and has no lines, so \"thickness\" changes nothing",
                None,
            );
        }
        self.outline_pieces = self.outline_pieces.saturating_add(items.len());
        if self.outline_pieces > self.limits.max_outline_pieces {
            self.stop(
                path,
                format!(
                    "all icons, curves and polygons together have more than {} pieces",
                    self.limits.max_outline_pieces
                ),
            );
            return None;
        }
        let side = crate::icons::SIDE;
        let mut geometry = geometry_of(&items, Point::ZERO, (side, side), square);
        if let Geometry::Custom(_, sites) = &mut geometry {
            *sites = MID_SITES;
        }
        let mut shape = Shape::block("Icon", square, geometry, color);
        if !filled && let ShapeKind::Text(t) = &mut shape.kind {
            let width = thickness.unwrap_or(square.w / 12.0).clamp(0.25, 100.0);
            t.fill = Some(Fill::None);
            t.line = Some(Line {
                cap: Some("rnd"),
                join: Some("round"),
                ..Line::solid(color, Emu::from_pt(width))
            });
        }
        shape.path = path.to_owned();
        shape.icon = true;
        Some(shape)
    }

    /// An icon in a circle of a fainter or other colour.
    pub(crate) fn icon_badge(
        &mut self,
        icon: Icon,
        circle: Rect,
        color: Color,
        background: Color,
        thickness: Option<f64>,
        path: &str,
    ) -> Vec<Shape> {
        let side = circle.w * 0.54;
        let inner = Rect::new(
            circle.x + (circle.w - side) / 2.0,
            circle.y + (circle.h - side) / 2.0,
            side,
            side,
        );
        let round = Geometry::Preset("ellipse", Vec::new());
        let mut back = Shape::block("Icon background", circle, round, background);
        back.path = path.to_owned();
        let mut out = vec![back];
        out.extend(self.icon(icon, inner, color, thickness, path));
        out
    }

    /// An icon as an element of its own.
    pub(crate) fn icon_el(
        &mut self,
        e: &IconEl,
        room: Rect,
        ink: Color,
        path: &str,
        out: &mut Vec<Shape>,
    ) {
        let Some(icon) = e.icon else { return };
        // On the grid an icon is as large as its place allows.
        let grid = e.place.area.is_some() && e.place.width.is_none() && e.place.height.is_none();
        let most = room.w.min(room.h);
        let side = if grid {
            most
        } else {
            self.icon_side(e).min(most)
        };
        let x = match e.align {
            Some(Align::Center) => room.x + (room.w - side) / 2.0,
            Some(Align::Right) => room.right() - side,
            _ => room.x,
        };
        let square = Rect::new(x, room.y + (room.h - side) / 2.0, side, side);
        let thickness = e.thickness.map(|t| t.0);
        let accent = self.accent_on(ink);
        let mut shapes = match e.background {
            None => {
                let color = e.color.map_or(accent, |c| c.0);
                self.icon(icon, square, color, thickness, path)
                    .into_iter()
                    .collect()
            }
            Some(Paint(back)) => {
                let color = e.color.map_or_else(|| self.ink_on(&back), |c| c.0);
                self.icon_badge(icon, square, color, back, thickness, path)
            }
        };
        if shapes.len() > 1 {
            let part = self.group();
            set_part(&mut shapes, part);
        }
        let mut means = false;
        // The first shape is the one a name, a description and an effect
        // belong to.
        if let Some(first) = shapes.first_mut() {
            let effects = self.finish(&e.finish, square, path);
            if let ShapeKind::Text(t) = &mut first.kind {
                t.effects = effects;
            }
            if let Some(alt) = self
                .described(e.alt.as_deref(), path)
                .filter(|a| !a.is_empty())
            {
                first.alt = Some(alt);
                first.decorative = false;
                means = true;
            }
            Self::finish_place(first, &e.place);
        }
        // The background is what is described, but the lines say it.
        if means && let Some(lines) = shapes.last_mut() {
            lines.decorative = false;
        }
        out.append(&mut shapes);
    }

    /// The colour of an icon on a background: that of the slide where it
    /// stands out well enough, as light on dark, and else that of the text.
    pub(crate) fn ink_on(&self, background: &Color) -> Color {
        let slide = self.design.rgb(&Color::scheme(SchemeColor::Bg1));
        let back = self.design.rgb_over(background, slide);
        let slot = |slot| kheru_ooxml::color::contrast(self.design.slot(slot), back);
        let (plain, text) = (slot(SchemeColor::Bg1), slot(SchemeColor::Tx1));
        Color::scheme(if plain >= 3.0 || plain >= text {
            SchemeColor::Bg1
        } else {
            SchemeColor::Tx1
        })
    }

    /// The colour for what is to stand out: the accent colour, or the
    /// colour of the text on a slide with a coloured background.
    pub(crate) fn accent_on(&self, ink: Color) -> Color {
        self.accent_over(ink, self.ground_rgb(), 3.0)
    }

    /// The accent colour for large text on a card.
    pub(crate) fn accent_on_card(&self, ink: Color) -> Color {
        let card = self
            .design
            .rgb_over(&self.card_fill(ink), self.ground_rgb());
        self.accent_over(ink, card, 3.0)
    }

    /// The accent colour where it has at least this contrast with what is
    /// behind it, otherwise the colour of the text.
    fn accent_over(&self, ink: Color, behind: kheru_ooxml::color::Rgb, least: f64) -> Color {
        let accent = Color::scheme(SchemeColor::Accent(1));
        let seen = kheru_ooxml::color::contrast(self.design.rgb(&accent), behind) >= least;
        if ink == Color::scheme(SchemeColor::Tx1) && seen {
            accent
        } else {
            ink
        }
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
        let turn = e.rotate.filter(|r| r.is_finite()).unwrap_or(0.0);
        let flip = e.flip.map_or((false, false), Flip::ways);
        if turn != 0.0 || flip != (false, false) {
            self.attach_within(&mut inner, turn, flip);
            if carry(&mut inner, turn, flip) {
                self.warn(
                    path,
                    "PowerPoint cannot turn charts; the one in the group stands upright",
                    None,
                );
            }
        }
        let frame = around(&inner).unwrap_or_default();
        let effects = self.finish(&e.finish, frame, path);
        if effects
            .as_ref()
            .and_then(|e| e.space)
            .is_some_and(|s| s.solid())
        {
            self.error(
                &format!("{path}/three_d"),
                "a group can be lit and turned in space, but has no edges and no depth of its own",
                Some("give \"bevel\", \"depth\", \"contour\" and \"material\" to its elements"),
            );
        }
        let mut shape = Shape::new("Group", frame, ShapeKind::Group(inner));
        shape.finish = effects;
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
                    bend: None,
                    clear: true,
                }
            }
        };
        let mut shape = Shape::new(
            "Line",
            routed.frame,
            ShapeKind::Line {
                line: Box::new(line),
                preset: routed.preset,
                flip_h: routed.flip_h,
                flip_v: routed.flip_v,
                bend: routed.bend,
                ends: [None, None],
            },
        );
        shape.rotate = routed.rotate;
        shape.finish = self.finish(
            &Finish {
                shadow: e.shadow.clone(),
                glow: e.glow.clone(),
                reflection: e.reflection.clone(),
                soft_edge: None,
                three_d: None,
            },
            routed.frame,
            path,
        );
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
    /// of the slide has its place. `composed` are the names of elements
    /// made of several shapes.
    pub(crate) fn attach(&mut self, shapes: &mut [Shape], composed: &[String]) {
        let pending = std::mem::take(&mut self.pending);
        self.join(shapes, composed, &pending);
    }

    /// Leads the lines of a group that stay inside it, before the group is
    /// turned: they then turn with it, corners and all. Of the others only
    /// the ends that are points of the group come along.
    fn attach_within(&mut self, shapes: &mut [Shape], turn: f64, flip: (bool, bool)) {
        if self.pending.is_empty() {
            return;
        }
        let mut known = Vec::new();
        targets(shapes, &mut 0, &mut known);
        // The first one of a name counts. A chart or table stays upright, so
        // a line to it is led when everything has its place.
        let mut names: BTreeMap<&str, bool> = BTreeMap::new();
        for t in known.iter().filter(|t| t.joins) {
            names.entry(&t.name).or_insert(!t.stiff);
        }
        let mut flat = Vec::new();
        crate::scene::flat(shapes, &mut flat);
        let paths: BTreeSet<&str> = flat
            .iter()
            .filter(|s| matches!(s.kind, ShapeKind::Line { .. }))
            .map(|s| s.path.as_str())
            .collect();
        let inside = |end: &End| match end {
            End::At(..) => true,
            End::Shape(name, _) => names.get(name.as_str()) == Some(&true),
        };
        let (sw, sh) = (self.design.size.width, self.design.size.height);
        let (own, others): (Vec<_>, Vec<_>) = std::mem::take(&mut self.pending)
            .into_iter()
            .map(|p| (paths.contains(p.path.as_str()), p))
            .partition(|(here, p)| *here && inside(&p.from) && inside(&p.to));
        let own: Vec<Pending> = own.into_iter().map(|(_, p)| p).collect();
        let composed = self.composed.clone();
        self.join(shapes, &composed, &own);
        // Lines that reach out move the middle the group is turned about,
        // so it is known only now.
        let swing = Swing::of(shapes, turn, flip);
        for (here, mut p) in others {
            if let Some(swing) = swing.filter(|_| here) {
                for end in [&mut p.from, &mut p.to] {
                    if let End::At(x, y) = end {
                        let at = swing.at(Point::new(x.resolve(sw), y.resolve(sh)));
                        *end = End::At(Dim::Pt(at.x), Dim::Pt(at.y));
                    }
                }
            }
            self.pending.push(p);
        }
    }

    fn join(&mut self, shapes: &mut [Shape], composed: &[String], pending: &[Pending]) {
        if pending.is_empty() || self.spent() {
            return;
        }
        let mut known = Vec::new();
        targets(shapes, &mut 0, &mut known);
        let mut by_name: BTreeMap<&str, Vec<&Target>> = BTreeMap::new();
        for t in &known {
            by_name.entry(&t.name).or_default().push(t);
        }
        let (sw, sh) = (self.design.size.width, self.design.size.height);
        let mut joined = BTreeMap::new();
        let mut marks: BTreeMap<usize, u32> = known
            .iter()
            .filter_map(|t| Some((t.order, t.mark?)))
            .collect();
        // What was said about a name once is not said again.
        let mut told: BTreeSet<&str> = BTreeSet::new();
        for line in pending {
            if self.spent() {
                return;
            }
            // Where each end is, roughly: the middle of its element.
            let mut found: [Option<&Target>; 2] = [None, None];
            let mut sound = true;
            for (i, (end, key)) in [(&line.from, "from"), (&line.to, "to")].iter().enumerate() {
                let End::Shape(name, _) = end else { continue };
                let at = format!("{}/{key}", line.path);
                let same = by_name.get(name.as_str()).map_or(&[][..], Vec::as_slice);
                let Some(t) = same.iter().find(|t| t.joins) else {
                    if same.is_empty() {
                        let hint = self.name_hint(name, &by_name);
                        self.error(
                            &at,
                            format!("no element of the slide is named \"{name}\""),
                            Some(&hint),
                        );
                    } else {
                        self.error(
                            &at,
                            if same.iter().all(|t| t.unseen) {
                                format!(
                                    "\"{name}\" is not to be seen, so no line can end at it"
                                )
                            } else {
                                format!(
                                    "\"{name}\" is a line or a group; a line ends at a single element"
                                )
                            },
                            None,
                        );
                    }
                    sound = false;
                    continue;
                };
                found[i] = Some(t);
                if same.len() > 1 && told.insert(name) {
                    self.warn(
                        &at,
                        format!("several elements are named \"{name}\"; the line goes to the first it can be attached to"),
                        Some("give every element a name of its own"),
                    );
                } else if composed.contains(name) && told.insert(name) {
                    self.warn(
                        &at,
                        format!("\"{name}\" is made of several shapes; the line goes to the first of them"),
                        Some("place the parts as shapes of their own to join them by lines"),
                    );
                }
            }
            if !sound {
                continue;
            }
            if let [Some(a), Some(b)] = found
                && a.order == b.order
            {
                self.error(&line.path, "a line joins two different elements", None);
                continue;
            }
            let middle = |end: &End, t: Option<&Target>| match (end, t) {
                (End::At(x, y), _) => Point::new(x.resolve(sw), y.resolve(sh)),
                (_, Some(t)) => point_on(t.frame, 0.0, (0.5, 0.5)),
                _ => Point::ZERO,
            };
            let rough = [middle(&line.from, found[0]), middle(&line.to, found[1])];
            let mut anchors = [Anchor {
                at: Point::ZERO,
                side: None,
            }; 2];
            let mut ends = [None, None];
            for (i, end) in [&line.from, &line.to].into_iter().enumerate() {
                let (End::Shape(_, side), Some(t)) = (end, found[i]) else {
                    anchors[i].at = rough[i];
                    continue;
                };
                // Left to itself the line takes the side that faces the
                // other end, or the next best one that has a point to hold
                // on to.
                let side = match side {
                    Side::Auto => {
                        let order = facing(t.frame, t.rotate, rough[1 - i]);
                        order
                            .into_iter()
                            .find(|s| t.sites[side_index(*s)].is_some())
                            .unwrap_or(order[0])
                    }
                    s => *s,
                };
                let index = side_index(side);
                if let Some(number) = t.sites[index] {
                    let mark = *marks.entry(t.order).or_insert_with(|| {
                        self.last_mark += 1;
                        self.last_mark
                    });
                    ends[i] = Some((mark, number));
                } else {
                    self.warn(
                        &line.path,
                        format!(
                            "the line ends at \"{}\" but is not attached to it: this kind of element has no point to hold on to in the middle of that side",
                            t.name
                        ),
                        Some("the line does not follow when the element is moved in PowerPoint"),
                    );
                }
                anchors[i] = Anchor {
                    at: point_on(t.frame, t.rotate, t.points[index]),
                    side: Some(turned(side, t.rotate)),
                };
            }
            let attached = ends.iter().any(Option::is_some);
            let routed = route(anchors[0], anchors[1], line.route, attached);
            if !routed.clear {
                self.warn(
                    &line.path,
                    "the line runs through an element it joins: it leaves or arrives at a side that looks away",
                    Some("move the elements further apart, or name other sides"),
                );
            }
            joined.insert(line.path.clone(), Joined { routed, ends });
        }
        write_back(shapes, &mut 0, &joined, &marks);
    }

    /// What may have been meant by a name that no element has. Only looked
    /// for while there is room to say it, and among not too many names.
    fn name_hint(&self, name: &str, known: &BTreeMap<&str, Vec<&Target>>) -> String {
        const MOST: usize = 200;
        let near = (self.errors.len() < crate::decode::MAX_PROBLEMS && name.len() <= 60)
            .then(|| {
                let short = known.keys().copied().filter(|n| n.len() <= 60);
                crate::decode::closest(name, short.take(MOST))
            })
            .flatten();
        near.map_or_else(
            || "give the element a \"name\" and use it here".to_owned(),
            |c| format!("did you mean \"{c}\"?"),
        )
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
            facing(f, 0.0, Point::new(500.0, 130.0)),
            [Side::Right, Side::Bottom, Side::Top, Side::Left]
        );
        assert_eq!(facing(f, 0.0, Point::new(0.0, 130.0))[0], Side::Left);
        assert_eq!(
            facing(f, 0.0, Point::new(220.0, 400.0)),
            [Side::Bottom, Side::Right, Side::Left, Side::Top]
        );
        assert_eq!(facing(f, 0.0, Point::new(180.0, 0.0))[0], Side::Top);
        let p = point_on(f, 0.0, MIDDLES[2]);
        assert_eq!((p.x, p.y), (200.0, 150.0));
        // Turned by a quarter, the bottom points to the left.
        let p = point_on(f, 90.0, MIDDLES[2]);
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
