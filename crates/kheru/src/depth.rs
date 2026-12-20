//! Elements in space: how bevels, depth and turning are written in JSON.

use kheru_ooxml::color::{Color, SchemeColor};
use kheru_ooxml::space::{Bevel, Camera, Space};
use kheru_ooxml::units::Emu;
use serde_json::{Value, json};

use crate::decode::{Cx, Decode, Defs, decode_map, object, words};
use crate::values::{Length, Paint, StrokeSpec};

/// The largest bevel and the greatest depth, in points.
const MAX_BEVEL: f64 = 100.0;
const MAX_DEPTH: f64 = 600.0;

words! {
    /// The form of an edge.
    pub enum BevelKind {
        /// Rounded off.
        Round = "round",
        /// Rounded off, with the face lying lower.
        RelaxedInset = "relaxed_inset",
        /// Cut off straight.
        Angle = "angle",
        /// A narrow rim, and the face hollow behind it.
        SoftRound = "soft_round",
        /// A raised frame around the face.
        Slope = "slope",
        /// Two fine steps.
        Cross = "cross",
        /// Rounded off, with a fine step before the face.
        Riblet = "riblet",
        /// Hollow, rising to the face.
        Convex = "convex",
        /// A raised frame with sharp edges.
        HardEdge = "hard_edge",
        /// Two rounded steps.
        ArtDeco = "art_deco",
        /// Rounded off, with a groove.
        Divot = "divot",
        /// A narrow rounded edge.
        CoolSlant = "cool_slant",
    }
}

impl BevelKind {
    fn preset(self) -> &'static str {
        match self {
            Self::Round => "circle",
            Self::RelaxedInset => "relaxedInset",
            Self::Angle => "angle",
            Self::SoftRound => "softRound",
            Self::Slope => "slope",
            Self::Cross => "cross",
            Self::Riblet => "riblet",
            Self::Convex => "convex",
            Self::HardEdge => "hardEdge",
            Self::ArtDeco => "artDeco",
            Self::Divot => "divot",
            Self::CoolSlant => "coolSlant",
        }
    }
}

object! {
    /// How an edge is formed.
    pub struct BevelParts {
        /// The form.
        pub kind: BevelKind,
        /// How far it reaches into the element, up to 100 points. 6 by
        /// default.
        pub width: Option<Length>,
        /// How high it is, up to 100 points. 6 by default.
        pub height: Option<Length>,
    }
}

/// A bevel.
///
/// In JSON: `true`, `false`, the name of a form, or an object
/// `{"kind": "round", "width": 8, "height": 4}`.
#[derive(Debug, Clone, PartialEq)]
pub struct BevelSpec(pub Option<BevelParts>);

impl Decode for BevelSpec {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        let parts = match v {
            Value::Bool(false) => return Some(Self(None)),
            Value::String(s) if s.trim().eq_ignore_ascii_case("none") => return Some(Self(None)),
            Value::Bool(true) => BevelParts::default(),
            Value::Object(m) => decode_map(m, cx, &[]),
            other => BevelParts {
                kind: BevelKind::decode(other, cx)?,
                ..BevelParts::default()
            },
        };
        let mut ok = true;
        for (key, v) in [("width", parts.width), ("height", parts.height)] {
            ok &= crate::values::within(v, key, MAX_BEVEL, cx);
        }
        ok.then_some(Self(Some(parts)))
    }
    fn schema(defs: &mut Defs) -> Value {
        let (kind, parts) = (BevelKind::schema(defs), BevelParts::schema(defs));
        defs.named("Bevel", |_| {
            json!({
                "description": "A bevel: true, false or \"none\", the name of a form such as \"round\", or an object with kind, width and height.",
                "anyOf": [{ "type": "boolean" }, { "const": "none" }, kind, parts]
            })
        })
    }
}

impl BevelSpec {
    fn bevel(&self) -> Option<Bevel> {
        let p = self.0.as_ref()?;
        let size = |l: Option<Length>| Emu::from_pt(l.map_or(6.0, |l| l.0));
        let made = Bevel {
            kind: p.kind.preset(),
            width: size(p.width),
            height: size(p.height),
        };
        (made.width.0 > 0 && made.height.0 > 0).then_some(made)
    }
}

words! {
    /// What an element seems to be made of.
    pub enum Material {
        WarmMatte = "warm_matte",
        Matte = "matte",
        Plastic = "plastic",
        Metal = "metal",
        DarkEdge = "dark_edge",
        SoftEdge = "soft_edge",
        Flat = "flat",
        Powder = "powder",
        TranslucentPowder = "translucent_powder",
        Clear = "clear",
    }
}

impl Material {
    fn preset(self) -> &'static str {
        match self {
            Self::WarmMatte => "warmMatte",
            Self::Matte => "matte",
            Self::Plastic => "plastic",
            Self::Metal => "metal",
            Self::DarkEdge => "dkEdge",
            Self::SoftEdge => "softEdge",
            Self::Flat => "flat",
            Self::Powder => "powder",
            Self::TranslucentPowder => "translucentPowder",
            Self::Clear => "clear",
        }
    }
}

words! {
    /// How an element is lit.
    pub enum Light {
        ThreePoint = "three_point",
        Balanced = "balanced",
        Soft = "soft",
        Harsh = "harsh",
        Flood = "flood",
        Contrasting = "contrasting",
        Morning = "morning",
        Sunrise = "sunrise",
        Sunset = "sunset",
        Chilly = "chilly",
        Freezing = "freezing",
        Flat = "flat",
        TwoPoint = "two_point",
        Glow = "glow",
        BrightRoom = "bright_room",
    }
}

impl Light {
    fn preset(self) -> &'static str {
        match self {
            Self::ThreePoint => "threePt",
            Self::Balanced => "balanced",
            Self::Soft => "soft",
            Self::Harsh => "harsh",
            Self::Flood => "flood",
            Self::Contrasting => "contrasting",
            Self::Morning => "morning",
            Self::Sunrise => "sunrise",
            Self::Sunset => "sunset",
            Self::Chilly => "chilly",
            Self::Freezing => "freezing",
            Self::Flat => "flat",
            Self::TwoPoint => "twoPt",
            Self::Glow => "glow",
            Self::BrightRoom => "brightRoom",
        }
    }
}

words! {
    /// From where an element is seen.
    pub enum View {
        /// From the front.
        Front = "front",
        /// As the left side of a box, without perspective.
        IsometricLeft = "isometric_left",
        /// As the right side of a box, without perspective.
        IsometricRight = "isometric_right",
        /// As the top of a box, without perspective.
        IsometricTop = "isometric_top",
        /// From the left, what is far off being smaller.
        Left = "left",
        /// From the right, what is far off being smaller.
        Right = "right",
        /// From above, what is far off being smaller.
        Above = "above",
        /// From below, what is far off being smaller.
        Below = "below",
        /// Leaning back, as lying on a table.
        Relaxed = "relaxed",
    }
}

impl View {
    fn preset(self) -> &'static str {
        match self {
            Self::Front => "orthographicFront",
            Self::IsometricLeft => "isometricLeftDown",
            Self::IsometricRight => "isometricRightUp",
            Self::IsometricTop => "isometricTopUp",
            Self::Left => "perspectiveLeft",
            Self::Right => "perspectiveRight",
            Self::Above => "perspectiveAbove",
            Self::Below => "perspectiveBelow",
            Self::Relaxed => "perspectiveRelaxed",
        }
    }
}

object! {
    /// How an element is turned in space, in degrees, as in PowerPoint's
    /// pane for 3-D rotation.
    pub struct Turn {
        /// About the upright axis: to the left and to the right.
        pub x: Option<f64>,
        /// About the level axis: forwards and backwards.
        pub y: Option<f64>,
        /// About the line of sight.
        pub z: Option<f64>,
    }
}

object! {
    /// An element in space.
    pub struct ThreeDParts {
        /// The edge in front: `true`, the name of a form, or how it looks.
        pub bevel: Option<BevelSpec>,
        /// The edge at the back, seen where the element is turned.
        pub bevel_back: Option<BevelSpec>,
        /// How deep the element is, up to 600 points; seen where it is
        /// turned.
        pub depth: Option<Length>,
        /// The colour of its sides. That of the element by default.
        pub depth_paint: Option<Paint>,
        /// A line along all its edges: a colour, a width, or both.
        pub contour: Option<StrokeSpec>,
        /// What it seems to be made of.
        pub material: Material,
        /// How it is lit.
        pub light: Light,
        /// How far the light is turned about the line of sight, in degrees.
        pub light_angle: Option<f64>,
        /// From where it is seen, by a name.
        pub view: Option<View>,
        /// How it is turned, instead of a `view`.
        pub turn: Option<Turn>,
        /// How strongly what is far off becomes smaller: the field of view
        /// from 0 (not at all) to 120 degrees. Only with `turn`.
        pub perspective: Option<f64>,
    }
}

/// An element in space.
///
/// In JSON: `true` for a soft round edge, `false`, or an object
/// `{"bevel": "round", "depth": 20, "turn": {"x": 30, "y": 10}}`.
#[derive(Debug, Clone, PartialEq)]
pub struct ThreeDSpec(pub Option<ThreeDParts>);

impl Decode for ThreeDSpec {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        let p: ThreeDParts = match v {
            Value::Bool(true) => ThreeDParts {
                bevel: Some(BevelSpec(Some(BevelParts::default()))),
                ..ThreeDParts::default()
            },
            Value::Bool(false) => return Some(Self(None)),
            Value::String(s) if s.trim().eq_ignore_ascii_case("none") => return Some(Self(None)),
            Value::Object(m) => decode_map(m, cx, &[]),
            other => {
                cx.expected("true, false or an object with bevel, depth or turn", other);
                return None;
            }
        };
        let mut ok = crate::values::within(p.depth, "depth", MAX_DEPTH, cx);
        let mut angle = |key: &'static str, v: Option<f64>, cx: &mut Cx| {
            if v.is_some_and(|a| !(-360.0..=360.0).contains(&a)) {
                cx.key(key, |cx| {
                    cx.error("an angle goes from -360 to 360 degrees", None)
                });
                ok = false;
            }
        };
        angle("light_angle", p.light_angle, cx);
        if let Some(t) = &p.turn {
            cx.key("turn", |cx| {
                for (key, v) in [("x", t.x), ("y", t.y), ("z", t.z)] {
                    angle(key, v, cx);
                }
            });
        }
        if p.perspective.is_some_and(|a| !(0.0..=120.0).contains(&a)) {
            cx.key("perspective", |cx| {
                cx.error("the field of view goes from 0 to 120 degrees", None)
            });
            ok = false;
        }
        if p.view.is_some() && p.turn.is_some() {
            cx.key("view", |cx| {
                cx.error("give either a \"view\" or a \"turn\"", None)
            });
            ok = false;
        }
        if p.perspective.is_some() && p.turn.is_none() {
            cx.key("perspective", |cx| {
                cx.error(
                    "nothing is seen of it without a \"turn\"",
                    Some("add \"turn\": {\"x\": 30}".into()),
                )
            });
            ok = false;
        }
        if let Some(StrokeSpec::Line(s)) = &p.contour
            && s.dash.is_some()
        {
            cx.key("contour", |cx| {
                cx.key("dash", |cx| {
                    cx.error("a contour has no pattern", Some("leave it out".into()))
                })
            });
            ok = false;
        }
        ok.then_some(Self(Some(p)))
    }
    fn schema(defs: &mut Defs) -> Value {
        let parts = ThreeDParts::schema(defs);
        defs.named("ThreeD", |_| {
            json!({
                "description": "An element in space: true for a round edge, false or \"none\" for flat, or an object with bevel, depth, contour, material, light, and view or turn.",
                "anyOf": [{ "type": "boolean" }, { "const": "none" }, parts]
            })
        })
    }
}

fn degrees(a: f64) -> i32 {
    (a.rem_euclid(360.0) * 60_000.0).round() as i32
}

/// What is meant by `spec`; `None` if the element stays flat.
pub(crate) fn space_of(spec: &ThreeDSpec) -> Option<Space> {
    let p = spec.0.as_ref()?;
    let perspective = p.perspective.filter(|a| *a > 0.0);
    let camera = match (&p.turn, p.view) {
        (Some(t), _) => Camera {
            preset: if perspective.is_some() {
                "perspectiveFront"
            } else {
                "orthographicFront"
            },
            view: perspective.map(|a| (a * 60_000.0).round() as i32),
            turn: Some([t.x, t.y, t.z].map(|a| degrees(a.unwrap_or(0.0)))),
        },
        (None, view) => Camera {
            preset: view.unwrap_or_default().preset(),
            view: None,
            turn: None,
        },
    };
    let contour = p.contour.as_ref().and_then(|s| match s {
        StrokeSpec::None => None,
        StrokeSpec::Line(s) => Some((
            Emu::from_pt(s.thickness.map_or(1.0, |t| t.0)),
            s.paint.map_or(Color::scheme(SchemeColor::Dk1), |p| p.0),
        )),
    });
    let made = Space {
        camera,
        light: p.light.preset(),
        light_turn: degrees(p.light_angle.unwrap_or(0.0)),
        front: p.bevel.as_ref().and_then(BevelSpec::bevel),
        back: p.bevel_back.as_ref().and_then(BevelSpec::bevel),
        depth: Emu::from_pt(p.depth.map_or(0.0, |d| d.0)),
        depth_color: p.depth_paint.map(|p| p.0),
        contour: contour.filter(|c| c.0.0 > 0),
        material: p.material.preset(),
    };
    (made != Space::default()).then_some(made)
}
