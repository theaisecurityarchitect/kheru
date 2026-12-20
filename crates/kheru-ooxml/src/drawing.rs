//! DrawingML shape properties: position, geometry, fills, lines and effects.
//!
//! The element that wraps them differs between formats (`p:spPr` in a
//! presentation, `wps:spPr` in a document, `c:spPr` in a chart), so the
//! caller names it.

use crate::color::Color;
use crate::space::Space;
use crate::units::Emu;
use crate::xml::XmlWriter;

/// Position, size, rotation and mirroring.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Transform {
    /// Left edge.
    pub x: Emu,
    /// Top edge.
    pub y: Emu,
    /// Width, never negative when written.
    pub w: Emu,
    /// Height, never negative when written.
    pub h: Emu,
    /// Clockwise rotation in 60 000ths of a degree.
    pub rot: i32,
    /// Mirrored left to right.
    pub flip_h: bool,
    /// Mirrored top to bottom.
    pub flip_v: bool,
}

impl Transform {
    /// A box without rotation.
    pub fn new(x: Emu, y: Emu, w: Emu, h: Emu) -> Self {
        Self {
            x,
            y,
            w,
            h,
            ..Self::default()
        }
    }

    /// Writes the transform under the given element name, `a:xfrm` or
    /// `p:xfrm`.
    pub fn write(&self, w: &mut XmlWriter, tag: &str) {
        w.start(tag);
        if self.rot != 0 {
            w.attr("rot", self.rot);
        }
        if self.flip_h {
            w.attr("flipH", 1);
        }
        if self.flip_v {
            w.attr("flipV", 1);
        }
        w.start("a:off")
            .attr("x", self.x.0.clamp(-Emu::MAX, Emu::MAX))
            .attr("y", self.y.0.clamp(-Emu::MAX, Emu::MAX))
            .end();
        w.start("a:ext")
            .attr("cx", self.w.0.clamp(0, Emu::MAX))
            .attr("cy", self.h.0.clamp(0, Emu::MAX))
            .end();
        w.end();
    }
}

/// The names of all preset shapes, sorted.
pub const PRESETS: &[&str] = &[
    "accentBorderCallout1",
    "accentBorderCallout2",
    "accentBorderCallout3",
    "accentCallout1",
    "accentCallout2",
    "accentCallout3",
    "actionButtonBackPrevious",
    "actionButtonBeginning",
    "actionButtonBlank",
    "actionButtonDocument",
    "actionButtonEnd",
    "actionButtonForwardNext",
    "actionButtonHelp",
    "actionButtonHome",
    "actionButtonInformation",
    "actionButtonMovie",
    "actionButtonReturn",
    "actionButtonSound",
    "arc",
    "bentArrow",
    "bentConnector2",
    "bentConnector3",
    "bentConnector4",
    "bentConnector5",
    "bentUpArrow",
    "bevel",
    "blockArc",
    "borderCallout1",
    "borderCallout2",
    "borderCallout3",
    "bracePair",
    "bracketPair",
    "callout1",
    "callout2",
    "callout3",
    "can",
    "chartPlus",
    "chartStar",
    "chartX",
    "chevron",
    "chord",
    "circularArrow",
    "cloud",
    "cloudCallout",
    "corner",
    "cornerTabs",
    "cube",
    "curvedConnector2",
    "curvedConnector3",
    "curvedConnector4",
    "curvedConnector5",
    "curvedDownArrow",
    "curvedLeftArrow",
    "curvedRightArrow",
    "curvedUpArrow",
    "decagon",
    "diagStripe",
    "diamond",
    "dodecagon",
    "donut",
    "doubleWave",
    "downArrow",
    "downArrowCallout",
    "ellipse",
    "ellipseRibbon",
    "ellipseRibbon2",
    "flowChartAlternateProcess",
    "flowChartCollate",
    "flowChartConnector",
    "flowChartDecision",
    "flowChartDelay",
    "flowChartDisplay",
    "flowChartDocument",
    "flowChartExtract",
    "flowChartInputOutput",
    "flowChartInternalStorage",
    "flowChartMagneticDisk",
    "flowChartMagneticDrum",
    "flowChartMagneticTape",
    "flowChartManualInput",
    "flowChartManualOperation",
    "flowChartMerge",
    "flowChartMultidocument",
    "flowChartOfflineStorage",
    "flowChartOffpageConnector",
    "flowChartOnlineStorage",
    "flowChartOr",
    "flowChartPredefinedProcess",
    "flowChartPreparation",
    "flowChartProcess",
    "flowChartPunchedCard",
    "flowChartPunchedTape",
    "flowChartSort",
    "flowChartSummingJunction",
    "flowChartTerminator",
    "foldedCorner",
    "frame",
    "funnel",
    "gear6",
    "gear9",
    "halfFrame",
    "heart",
    "heptagon",
    "hexagon",
    "homePlate",
    "horizontalScroll",
    "irregularSeal1",
    "irregularSeal2",
    "leftArrow",
    "leftArrowCallout",
    "leftBrace",
    "leftBracket",
    "leftCircularArrow",
    "leftRightArrow",
    "leftRightArrowCallout",
    "leftRightCircularArrow",
    "leftRightRibbon",
    "leftRightUpArrow",
    "leftUpArrow",
    "lightningBolt",
    "line",
    "lineInv",
    "mathDivide",
    "mathEqual",
    "mathMinus",
    "mathMultiply",
    "mathNotEqual",
    "mathPlus",
    "moon",
    "noSmoking",
    "nonIsoscelesTrapezoid",
    "notchedRightArrow",
    "octagon",
    "parallelogram",
    "pentagon",
    "pie",
    "pieWedge",
    "plaque",
    "plaqueTabs",
    "plus",
    "quadArrow",
    "quadArrowCallout",
    "rect",
    "ribbon",
    "ribbon2",
    "rightArrow",
    "rightArrowCallout",
    "rightBrace",
    "rightBracket",
    "round1Rect",
    "round2DiagRect",
    "round2SameRect",
    "roundRect",
    "rtTriangle",
    "smileyFace",
    "snip1Rect",
    "snip2DiagRect",
    "snip2SameRect",
    "snipRoundRect",
    "squareTabs",
    "star10",
    "star12",
    "star16",
    "star24",
    "star32",
    "star4",
    "star5",
    "star6",
    "star7",
    "star8",
    "straightConnector1",
    "stripedRightArrow",
    "sun",
    "swooshArrow",
    "teardrop",
    "trapezoid",
    "triangle",
    "upArrow",
    "upArrowCallout",
    "upDownArrow",
    "upDownArrowCallout",
    "uturnArrow",
    "verticalScroll",
    "wave",
    "wedgeEllipseCallout",
    "wedgeRectCallout",
    "wedgeRoundRectCallout",
];

/// The preset shape of this name, if there is one.
pub fn preset(name: &str) -> Option<&'static str> {
    PRESETS.binary_search(&name).ok().map(|i| PRESETS[i])
}

/// One step of a path. Coordinates are in the path's own units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathCommand {
    /// Starts a new figure.
    MoveTo(i64, i64),
    /// A straight line.
    LineTo(i64, i64),
    /// A quadratic curve: control point, end point.
    QuadTo(i64, i64, i64, i64),
    /// A cubic curve: two control points, end point.
    CubicTo(i64, i64, i64, i64, i64, i64),
    /// An arc of an ellipse: radii, start angle and swing in 60 000ths of a degree.
    ArcTo(i64, i64, i32, i32),
    /// Closes the figure.
    Close,
}

/// A path of a custom shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Path {
    /// The width of the path's coordinate space, mapped onto the shape.
    pub w: i64,
    /// The height of the path's coordinate space.
    pub h: i64,
    /// Whether the path is filled.
    pub fill: bool,
    /// Whether the path is outlined.
    pub stroke: bool,
    /// The steps.
    pub commands: Vec<PathCommand>,
}

/// The outline of a shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Geometry {
    /// A preset shape with optional adjustments by name, such as `adj`.
    Preset(&'static str, Vec<(&'static str, i64)>),
    /// Own paths, and where lines can be attached.
    Custom(Vec<Path>, Sites),
    /// A rectangle lines can be attached to at more points than the middles
    /// of its sides: these come after the four, as shares like them.
    Held(Vec<(u32, u32)>),
}

/// The four points of an own outline that lines can be attached to, at
/// the top, the left, the bottom and the right, each as hundred-thousandths
/// of the width and of the height of the shape.
pub type Sites = [(u32, u32); 4];

/// The middles of the four sides.
pub const MID_SITES: Sites = [
    (50_000, 0),
    (0, 50_000),
    (50_000, 100_000),
    (100_000, 50_000),
];

/// The directions of the points of [`Sites`].
const ANGLES: [i32; 4] = [16_200_000, 10_800_000, 5_400_000, 0];

impl Geometry {
    /// A rectangle.
    pub fn rect() -> Self {
        Self::Preset("rect", Vec::new())
    }

    /// Writes `a:prstGeom` or `a:custGeom`.
    pub fn write(&self, w: &mut XmlWriter) {
        match self {
            Self::Preset(name, adjust) => {
                w.start("a:prstGeom").attr("prst", name);
                w.start("a:avLst");
                for (guide, v) in adjust {
                    w.start("a:gd")
                        .attr("name", guide)
                        .attr("fmla", format_args!("val {v}"))
                        .end();
                }
                w.end();
                w.end();
            }
            Self::Held(more) => {
                let full = 100_000;
                let rectangle = Path {
                    w: full,
                    h: full,
                    fill: true,
                    stroke: true,
                    commands: vec![
                        PathCommand::MoveTo(0, 0),
                        PathCommand::LineTo(full, 0),
                        PathCommand::LineTo(full, full),
                        PathCommand::LineTo(0, full),
                        PathCommand::Close,
                    ],
                };
                Self::custom(w, &[rectangle], &MID_SITES, more);
            }
            Self::Custom(paths, sites) => Self::custom(w, paths, sites, &[]),
        }
    }

    /// Writes an own outline.
    fn custom(w: &mut XmlWriter, paths: &[Path], sites: &Sites, more: &[(u32, u32)]) {
        let c = |v: i64| v.clamp(-Emu::MAX, Emu::MAX);
        let pt = |w: &mut XmlWriter, x: i64, y: i64| {
            w.start("a:pt").attr("x", c(x)).attr("y", c(y)).end();
        };
        w.start("a:custGeom");
        w.start("a:avLst").end();
        // Lines can be attached at four points, in the order of a
        // rectangle: top, left, bottom, right. Each is a share of
        // the width and the height, so that it stays on the
        // outline when the shape is resized.
        w.start("a:gdLst");
        for (i, (x, y)) in sites.iter().chain(more).enumerate() {
            w.start("a:gd")
                .attr("name", format_args!("sx{i}"))
                .attr("fmla", format_args!("*/ w {} 100000", (*x).min(100_000)))
                .end();
            w.start("a:gd")
                .attr("name", format_args!("sy{i}"))
                .attr("fmla", format_args!("*/ h {} 100000", (*y).min(100_000)))
                .end();
        }
        w.end();
        w.start("a:ahLst").end();
        w.start("a:cxnLst");
        // The direction a line leaves in: away from the nearest side.
        let away = |&(x, y): &(u32, u32)| {
            let far = [y, x, 100_000 - y.min(100_000), 100_000 - x.min(100_000)];
            let side = (0..4).min_by_key(|i| far[*i]).unwrap_or(0);
            ANGLES[side]
        };
        for (i, ang) in ANGLES.into_iter().chain(more.iter().map(away)).enumerate() {
            w.start("a:cxn").attr("ang", ang);
            w.start("a:pos")
                .attr("x", format_args!("sx{i}"))
                .attr("y", format_args!("sy{i}"))
                .end();
            w.end();
        }
        w.end();
        w.start("a:rect")
            .attr("l", 0)
            .attr("t", 0)
            .attr("r", "r")
            .attr("b", "b")
            .end();
        w.start("a:pathLst");
        for p in paths {
            w.start("a:path")
                .attr("w", c(p.w).max(0))
                .attr("h", c(p.h).max(0));
            if !p.fill {
                w.attr("fill", "none");
            }
            if !p.stroke {
                w.attr("stroke", 0);
            }
            for cmd in &p.commands {
                match *cmd {
                    PathCommand::MoveTo(x, y) => {
                        w.start("a:moveTo");
                        pt(w, x, y);
                        w.end();
                    }
                    PathCommand::LineTo(x, y) => {
                        w.start("a:lnTo");
                        pt(w, x, y);
                        w.end();
                    }
                    PathCommand::QuadTo(x1, y1, x, y) => {
                        w.start("a:quadBezTo");
                        pt(w, x1, y1);
                        pt(w, x, y);
                        w.end();
                    }
                    PathCommand::CubicTo(x1, y1, x2, y2, x, y) => {
                        w.start("a:cubicBezTo");
                        pt(w, x1, y1);
                        pt(w, x2, y2);
                        pt(w, x, y);
                        w.end();
                    }
                    PathCommand::ArcTo(wr, hr, start, swing) => {
                        w.start("a:arcTo")
                            .attr("wR", c(wr).max(0))
                            .attr("hR", c(hr).max(0))
                            .attr("stAng", start)
                            .attr("swAng", swing)
                            .end();
                    }
                    PathCommand::Close => {
                        w.start("a:close").end();
                    }
                }
            }
            w.end();
        }
        w.end();
        w.end();
    }
}

/// How a gradient runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradientKind {
    /// Along a line at this angle, in 60 000ths of a degree; 0 runs left to right.
    Linear(i32),
    /// From the centre outwards.
    Radial,
}

/// A gradient.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gradient {
    /// The colours with their positions in 1000ths of a percent.
    pub stops: Vec<(u32, Color)>,
    /// The direction.
    pub kind: GradientKind,
}

/// A picture used as a fill.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PictureFill {
    /// The relationship to the picture part. Empty for an SVG without a
    /// bitmap beside it.
    pub rel_id: String,
    /// The relationship to an SVG version of the picture, shown by
    /// applications that can; `rel_id` is then the fallback.
    pub svg_rel_id: Option<String>,
    /// What is cut off at the left, top, right and bottom, in 1000ths of a
    /// percent of the picture.
    pub crop: [i32; 4],
    /// Opacity in 1000ths of a percent; `None` is opaque.
    pub alpha: Option<u32>,
}

impl PictureFill {
    /// Writes the content of a `blipFill` element under the given name,
    /// `a:blipFill`, `p:blipFill` or `pic:blipFill`.
    pub fn write(&self, w: &mut XmlWriter, tag: &str) {
        w.start(tag);
        w.start("a:blip");
        if !self.rel_id.is_empty() {
            w.attr("r:embed", &self.rel_id);
        }
        if let Some(a) = self.alpha {
            w.start("a:alphaModFix").attr("amt", a.min(100_000)).end();
        }
        if let Some(svg) = &self.svg_rel_id {
            w.start("a:extLst");
            w.start("a:ext")
                .attr("uri", "{96DAC541-7B7A-43D3-8B79-37D633B846F1}");
            w.start("asvg:svgBlip")
                .attr("xmlns:asvg", crate::ns::ASVG)
                .attr("r:embed", svg)
                .end();
            w.end();
            w.end();
        }
        w.end();
        if self.crop != [0; 4] {
            let [l, t, r, b] = self.crop.map(|v| v.clamp(-1_000_000, 100_000));
            w.start("a:srcRect")
                .attr("l", l)
                .attr("t", t)
                .attr("r", r)
                .attr("b", b)
                .end();
        }
        w.start("a:stretch");
        w.start("a:fillRect").end();
        w.end();
        w.end();
    }
}

/// How an area is filled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fill {
    /// Not at all.
    None,
    /// One colour.
    Solid(Color),
    /// A gradient.
    Gradient(Gradient),
    /// A preset pattern by name, such as `ltUpDiag`, with foreground and background.
    Pattern(&'static str, Color, Color),
    /// A picture.
    Picture(PictureFill),
}

impl Fill {
    /// Writes the fill element.
    pub fn write(&self, w: &mut XmlWriter) {
        match self {
            Self::None => {
                w.start("a:noFill").end();
            }
            Self::Solid(c) => c.write_solid(w),
            Self::Gradient(g) => {
                w.start("a:gradFill").attr("rotWithShape", 1);
                w.start("a:gsLst");
                let mut stops: Vec<&(u32, Color)> = g.stops.iter().collect();
                stops.sort_by_key(|s| s.0);
                for (pos, color) in stops {
                    w.start("a:gs").attr("pos", (*pos).min(100_000));
                    color.write(w);
                    w.end();
                }
                w.end();
                match g.kind {
                    GradientKind::Linear(angle) => {
                        w.start("a:lin")
                            .attr("ang", angle.rem_euclid(21_600_000))
                            .attr("scaled", 0)
                            .end();
                    }
                    GradientKind::Radial => {
                        w.start("a:path").attr("path", "circle");
                        w.start("a:fillToRect")
                            .attr("l", 50_000)
                            .attr("t", 50_000)
                            .attr("r", 50_000)
                            .attr("b", 50_000)
                            .end();
                        w.end();
                    }
                }
                w.end();
            }
            Self::Pattern(name, fg, bg) => {
                w.start("a:pattFill").attr("prst", name);
                w.start("a:fgClr");
                fg.write(w);
                w.end();
                w.start("a:bgClr");
                bg.write(w);
                w.end();
                w.end();
            }
            Self::Picture(p) => p.write(w, "a:blipFill"),
        }
    }
}

/// The end of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineEnd {
    /// `triangle`, `stealth`, `diamond`, `oval` or `arrow`.
    pub kind: &'static str,
    /// The size: `sm`, `med` or `lg`.
    pub size: &'static str,
}

/// An outline or a line.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Line {
    /// The width. The format allows up to 1584 points.
    pub width: Option<Emu>,
    /// The colour or other fill. `None` leaves it to the style.
    pub fill: Option<Fill>,
    /// A preset dash by name, such as `dash` or `sysDot`.
    pub dash: Option<&'static str>,
    /// The ends of an open line: `rnd`, `sq` or `flat`.
    pub cap: Option<&'static str>,
    /// How corners are joined: `round`, `bevel` or `miter`.
    pub join: Option<&'static str>,
    /// The start of an open line.
    pub head: Option<LineEnd>,
    /// The end of an open line.
    pub tail: Option<LineEnd>,
}

impl Line {
    /// No line at all.
    pub fn none() -> Self {
        Self {
            fill: Some(Fill::None),
            ..Self::default()
        }
    }

    /// A solid line.
    pub fn solid(color: Color, width: Emu) -> Self {
        Self {
            width: Some(width),
            fill: Some(Fill::Solid(color)),
            ..Self::default()
        }
    }

    /// Writes the line under the given element name, usually `a:ln`.
    pub fn write(&self, w: &mut XmlWriter, tag: &str) {
        w.start(tag);
        if let Some(width) = self.width {
            w.attr("w", width.0.clamp(0, 20_116_800));
        }
        if let Some(cap) = self.cap {
            w.attr("cap", cap);
        }
        if let Some(fill) = &self.fill {
            match fill {
                // A line cannot carry a picture.
                Fill::Picture(_) => {}
                f => f.write(w),
            }
        }
        if let Some(dash) = self.dash {
            w.val("a:prstDash", dash);
        }
        match self.join {
            Some("round") => {
                w.start("a:round").end();
            }
            Some("bevel") => {
                w.start("a:bevel").end();
            }
            Some("miter") => {
                w.start("a:miter").attr("lim", 800_000).end();
            }
            _ => {}
        }
        for (name, end) in [("a:headEnd", self.head), ("a:tailEnd", self.tail)] {
            if let Some(e) = end {
                w.start(name)
                    .attr("type", e.kind)
                    .attr("w", e.size)
                    .attr("len", e.size)
                    .end();
            }
        }
        w.end();
    }
}

/// A shadow behind a shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shadow {
    /// The colour, usually black with some transparency.
    pub color: Color,
    /// How soft the edge is.
    pub blur: Emu,
    /// How far the shadow is moved.
    pub distance: Emu,
    /// The direction it is moved in, in 60 000ths of a degree; 5 400 000 is down.
    pub direction: i32,
    /// Whether it falls into the shape instead of behind it.
    pub inner: bool,
}

impl Shadow {
    /// The shadow used where nothing else is said: soft, close, downwards.
    pub fn soft() -> Self {
        Self {
            color: Color::rgb(0, 0, 0).with_alpha(0.18),
            blur: Emu::from_pt(12.0),
            distance: Emu::from_pt(3.0),
            direction: 5_400_000,
            inner: false,
        }
    }
}

/// A reflection below a shape, as on a polished table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reflection {
    /// How much of the shape is seen in it, in 1000ths of a percent.
    pub size: i32,
    /// How strong it begins, in 1000ths of a percent. It fades to nothing.
    pub opacity: i32,
    /// The gap between the shape and its reflection.
    pub distance: Emu,
    /// How soft it is.
    pub blur: Emu,
}

/// Effects of a shape.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Effects {
    /// A shadow.
    pub shadow: Option<Shadow>,
    /// A glow of this radius and colour.
    pub glow: Option<(Emu, Color)>,
    /// A reflection.
    pub reflection: Option<Reflection>,
    /// Edges that fade out over this distance.
    pub soft_edge: Option<Emu>,
    /// How it stands in space.
    pub space: Option<Space>,
}

impl Effects {
    /// Writes `a:effectLst`, and how the shape stands in space.
    pub fn write(&self, w: &mut XmlWriter) {
        w.start("a:effectLst");
        if let Some((radius, color)) = &self.glow {
            w.start("a:glow").attr("rad", radius.0.clamp(0, Emu::MAX));
            color.write(w);
            w.end();
        }
        if let Some(s) = &self.shadow {
            w.start(if s.inner {
                "a:innerShdw"
            } else {
                "a:outerShdw"
            })
            .attr("blurRad", s.blur.0.clamp(0, Emu::MAX))
            .attr("dist", s.distance.0.clamp(0, Emu::MAX))
            .attr("dir", s.direction.rem_euclid(21_600_000));
            if !s.inner {
                w.attr("algn", "ctr").attr("rotWithShape", 0);
            }
            s.color.write(w);
            w.end();
        }
        if let Some(r) = &self.reflection {
            w.start("a:reflection")
                .attr("blurRad", r.blur.0.clamp(0, Emu::MAX))
                .attr("stA", r.opacity.clamp(0, 100_000))
                .attr("endA", 0)
                .attr("endPos", r.size.clamp(0, 100_000))
                .attr("dist", r.distance.0.clamp(0, Emu::MAX))
                .attr("dir", 5_400_000)
                .attr("sy", -100_000)
                .attr("algn", "bl")
                .attr("rotWithShape", 0)
                .end();
        }
        if let Some(r) = self.soft_edge {
            w.start("a:softEdge")
                .attr("rad", r.0.clamp(0, Emu::MAX))
                .end();
        }
        w.end();
        if let Some(space) = &self.space {
            space.write(w);
        }
    }
}

/// The visual properties of a shape. Whatever is `None` is left out, so the
/// style or the placeholder decides.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShapeProps {
    /// Position and size.
    pub transform: Option<Transform>,
    /// The outline.
    pub geometry: Option<Geometry>,
    /// The fill.
    pub fill: Option<Fill>,
    /// The line around it.
    pub line: Option<Line>,
    /// Effects.
    pub effects: Option<Effects>,
}

impl ShapeProps {
    /// Writes the properties under the given element name, such as `p:spPr`.
    pub fn write(&self, w: &mut XmlWriter, tag: &str) {
        w.start(tag);
        if let Some(t) = &self.transform {
            t.write(w, "a:xfrm");
        }
        if let Some(g) = &self.geometry {
            g.write(w);
        }
        if let Some(f) = &self.fill {
            f.write(w);
        }
        if let Some(l) = &self.line {
            l.write(w, "a:ln");
        }
        if let Some(e) = &self.effects {
            e.write(w);
        }
        w.end();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::SchemeColor;

    #[test]
    fn presets_are_sorted_and_complete() {
        assert!(PRESETS.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(PRESETS.len(), 187);
        assert_eq!(preset("roundRect"), Some("roundRect"));
        assert_eq!(preset("nope"), None);
    }

    #[test]
    fn shape_properties_come_out_in_schema_order() {
        let props = ShapeProps {
            transform: Some(Transform {
                rot: 5_400_000,
                ..Transform::new(Emu(1), Emu(2), Emu(-3), Emu(4))
            }),
            geometry: Some(Geometry::Preset("roundRect", vec![("adj", 10_000)])),
            fill: Some(Fill::Solid(Color::scheme(SchemeColor::Accent(1)))),
            line: Some(Line::none()),
            effects: Some(Effects::default()),
        };
        let mut w = XmlWriter::new();
        props.write(&mut w, "p:spPr");
        assert_eq!(
            w.finish(),
            concat!(
                r#"<p:spPr><a:xfrm rot="5400000"><a:off x="1" y="2"/><a:ext cx="0" cy="4"/></a:xfrm>"#,
                r#"<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 10000"/></a:avLst></a:prstGeom>"#,
                r#"<a:solidFill><a:schemeClr val="accent1"/></a:solidFill>"#,
                r#"<a:ln><a:noFill/></a:ln><a:effectLst/></p:spPr>"#
            )
        );
    }

    #[test]
    fn gradients_sort_their_stops() {
        let g = Fill::Gradient(Gradient {
            stops: vec![
                (100_000, Color::rgb(0, 0, 0)),
                (0, Color::rgb(255, 255, 255)),
            ],
            kind: GradientKind::Linear(-5_400_000),
        });
        let mut w = XmlWriter::new();
        g.write(&mut w);
        let xml = w.finish();
        assert!(xml.find("FFFFFF").unwrap() < xml.find("000000").unwrap());
        assert!(xml.contains(r#"<a:lin ang="16200000" scaled="0"/>"#));
    }
}
