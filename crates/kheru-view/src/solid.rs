//! Shapes in space, drawn as PowerPoint for Mac draws them: turned, with
//! depth, with edges that are rounded or cut, lit by lamps.
//!
//! A shape is drawn flat first. Then, for every point of the picture, the way
//! of the eye is followed until it meets the body the flat shape gives.
//! The lamps, the forms of the edges and the perspective are not guessed:
//! they were worked out from balls and blocks PowerPoint drew.

use kheru_ooxml::ns;
use kheru_ooxml::space::Space;
use kheru_ooxml::xml::Element;

use crate::canvas::{Cover, Layer};
use crate::style::{Look, length, number};

type Vec3 = [f64; 3];

/// One kind of light: what comes from everywhere, and lamps with their
/// direction, their colour on a dull surface, and that of their reflex.
struct Rig {
    name: &'static str,
    around: Vec3,
    lamps: &'static [(Vec3, Vec3, Vec3)],
}

#[rustfmt::skip]
const RIGS: &[Rig] = &[
    Rig {
        name: "threePt",
        around: [0.00, 0.00, 0.00],
        lamps: &[
            ([-0.28, 0.65, 0.71], [1.13, 1.13, 1.13], [1.00, 1.00, 1.00]),
            ([-0.31, -0.62, -0.72], [0.87, 0.87, 0.87], [0.96, 0.96, 0.96]),
            ([0.24, -0.84, 0.48], [0.48, 0.48, 0.48], [0.42, 0.42, 0.42]),
        ],
    },
    Rig {
        name: "balanced",
        around: [0.17, 0.17, 0.17],
        lamps: &[
            ([-0.43, -0.52, 0.74], [0.99, 0.99, 0.99], [0.99, 0.99, 0.99]),
            ([0.32, 0.95, 0.02], [0.96, 0.96, 0.96], [0.93, 0.93, 0.93]),
            ([0.79, -0.09, -0.61], [0.43, 0.43, 0.43], [0.44, 0.44, 0.44]),
        ],
    },
    Rig {
        name: "soft",
        around: [0.66, 0.66, 0.66],
        lamps: &[
            ([0.25, 0.69, 0.68], [0.44, 0.44, 0.44], [0.76, 0.76, 0.76]),
        ],
    },
    Rig {
        name: "harsh",
        around: [0.27, 0.27, 0.27],
        lamps: &[
            ([-0.74, 0.60, 0.32], [0.88, 0.88, 0.88], [0.81, 0.81, 0.81]),
            ([-0.67, -0.67, 0.32], [0.88, 0.88, 0.88], [0.78, 0.78, 0.78]),
        ],
    },
    Rig {
        name: "flood",
        around: [0.13, 0.13, 0.13],
        lamps: &[
            ([-0.96, 0.24, 0.14], [1.08, 1.08, 1.08], [0.98, 0.98, 0.98]),
            ([-0.77, -0.56, 0.31], [1.10, 1.10, 1.10], [0.96, 0.96, 0.96]),
            ([0.12, 0.91, 0.40], [0.55, 0.55, 0.55], [0.51, 0.51, 0.51]),
        ],
    },
    Rig {
        name: "contrasting",
        around: [1.00, 1.00, 1.00],
        lamps: &[
            ([1.00, 0.01, 0.02], [0.00, 0.00, 0.00], [0.96, 0.96, 0.96]),
            ([-1.00, 0.00, 0.00], [0.00, 0.00, 0.00], [0.90, 0.90, 0.90]),
        ],
    },
    Rig {
        name: "morning",
        around: [0.11, 0.10, 0.10],
        lamps: &[
            ([0.97, 0.19, -0.17], [0.78, 0.74, 0.62], [0.86, 0.81, 0.71]),
            ([-0.74, -0.65, 0.19], [0.65, 0.64, 0.57], [0.63, 0.62, 0.58]),
            ([-0.48, -0.10, 0.87], [0.44, 0.44, 0.36], [0.00, 0.00, 0.00]),
            ([-0.72, -0.59, 0.36], [0.70, 0.65, 0.68], [0.00, 0.00, 0.00]),
        ],
    },
    Rig {
        name: "sunrise",
        around: [0.11, 0.09, 0.08],
        lamps: &[
            ([-0.74, -0.65, 0.19], [0.82, 0.84, 0.68], [0.64, 0.60, 0.52]),
            ([0.95, 0.20, -0.25], [1.45, 1.29, 0.99], [0.00, 0.00, 0.00]),
            ([-0.39, -0.05, 0.92], [0.47, 0.49, 0.39], [0.00, 0.00, 0.00]),
            ([-0.71, -0.60, 0.37], [0.43, 0.30, 0.33], [0.00, 0.00, 0.00]),
        ],
    },
    Rig {
        name: "sunset",
        around: [0.01, 0.02, 0.01],
        lamps: &[
            ([-0.74, -0.65, 0.19], [1.27, 0.71, 0.48], [0.59, 0.20, 0.18]),
            ([0.46, 0.29, 0.84], [0.52, 0.48, 0.35], [0.00, 0.00, 0.00]),
            ([0.82, 0.21, -0.53], [0.35, 0.32, 0.13], [0.00, 0.00, 0.00]),
            ([-0.74, -0.58, 0.34], [0.43, 0.44, 0.48], [0.00, 0.00, 0.00]),
        ],
    },
    Rig {
        name: "chilly",
        around: [0.14, 0.14, 0.15],
        lamps: &[
            ([0.80, 0.58, -0.17], [0.19, 0.23, 0.22], [0.40, 0.43, 0.46]),
            ([-0.74, -0.65, 0.19], [0.71, 0.71, 0.81], [0.30, 0.30, 0.31]),
            ([-0.50, -0.29, 0.82], [0.86, 0.86, 0.88], [0.00, 0.00, 0.00]),
            ([0.62, 0.68, -0.39], [0.64, 0.63, 0.66], [0.00, 0.00, 0.00]),
        ],
    },
    Rig {
        name: "freezing",
        around: [0.06, 0.05, 0.08],
        lamps: &[
            ([0.97, 0.19, -0.14], [0.89, 1.05, 1.19], [0.93, 0.98, 0.99]),
            ([-0.74, -0.65, 0.19], [0.92, 0.90, 1.22], [0.52, 0.55, 0.63]),
            ([-0.57, -0.13, 0.81], [0.52, 0.62, 0.62], [0.00, 0.00, 0.00]),
            ([0.62, 0.59, -0.52], [0.19, 0.24, 0.19], [0.00, 0.00, 0.00]),
        ],
    },
    Rig {
        name: "flat",
        around: [1.00, 1.00, 1.00],
        lamps: &[
            ([-0.74, -0.64, 0.20], [0.00, 0.00, 0.00], [1.00, 1.00, 1.00]),
            ([0.88, -0.08, -0.48], [0.00, 0.00, 0.00], [0.92, 0.97, 1.00]),
            ([-0.17, 0.95, 0.25], [0.00, 0.00, 0.00], [0.75, 0.75, 0.75]),
            ([0.86, 0.17, -0.48], [0.00, 0.00, 0.00], [0.35, 0.41, 0.47]),
        ],
    },
    Rig {
        name: "twoPt",
        around: [0.24, 0.24, 0.24],
        lamps: &[
            ([-0.41, -0.53, 0.74], [0.84, 0.84, 0.84], [0.81, 0.81, 0.81]),
            ([0.23, 0.90, 0.37], [0.31, 0.31, 0.31], [0.29, 0.29, 0.29]),
        ],
    },
    Rig {
        name: "glow",
        around: [0.99, 0.99, 0.99],
        lamps: &[
            ([-1.00, 0.00, -0.01], [1.01, 1.01, 1.01], [0.91, 0.91, 0.91]),
            ([1.00, 0.01, 0.02], [0.70, 0.70, 0.70], [0.67, 0.67, 0.67]),
        ],
    },
    Rig {
        name: "brightRoom",
        around: [1.83, 1.83, 1.83],
        lamps: &[
            ([-0.20, -0.81, 0.55], [-0.58, -0.58, -0.58], [0.94, 0.94, 0.94]),
            ([0.32, 0.62, 0.72], [-0.58, -0.58, -0.58], [0.00, 0.00, 0.00]),
            ([-0.95, -0.20, -0.24], [0.97, 0.97, 0.97], [0.00, 0.00, 0.00]),
            ([0.98, -0.01, -0.19], [0.42, 0.42, 0.42], [0.00, 0.00, 0.00]),
        ],
    },
];

/// How many steps the form of an edge is given in.
const STEPS: usize = 25;

/// The forms of edges: how steep they are, from outside to inside, in
/// degrees, for an edge that is as high as it is wide.
#[rustfmt::skip]
const FORMS: &[(&str, [i8; STEPS])] = &[
    ("circle", [79, 70, 64, 59, 55, 51, 48, 44, 41, 38, 35, 33, 30, 27, 25, 22, 20, 17, 15, 13, 10, 8, 6, 3, 1]),
    ("relaxedInset", [83, 77, 70, 68, 62, 56, 49, 43, 37, 33, 30, 27, 24, -55, -55, -55, -55, -55, -39, -32, -26, -21, -14, -7, -2]),
    ("angle", [45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45, 45]),
    ("softRound", [86, 81, 77, 68, -21, -36, -50, -65, -60, -55, -50, -46, -41, -36, -33, -29, -27, -23, -19, -16, -13, -10, -7, -4, -2]),
    ("slope", [81, 81, 81, 77, 65, 44, 22, 7, 3, 1, 0, 0, 0, -2, -6, -16, -31, -53, -75, -81, -81, -81, -68, -32, -12]),
    ("cross", [65, 27, 5, 0, 0, 0, 0, 0, 0, 0, 5, 27, 68, 42, 15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
    ("riblet", [81, 73, 68, 65, 61, 58, 54, 50, 46, 42, 39, 35, 32, 24, 17, 10, 4, 2, 0, 0, 0, 0, 9, 65, 11]),
    ("convex", [65, 19, 2, 3, 8, 12, 17, 20, 25, 27, 29, 32, 34, 36, 40, 44, 48, 52, 56, 60, 64, 68, 75, 34, 10]),
    ("hardEdge", [83, 81, 81, 81, 81, 15, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, -31, -30, -30, -24, -18, -14, -10, -5, -2]),
    ("artDeco", [75, 65, 49, 33, 27, 19, 13, 7, 5, 70, 68, 60, 52, 43, 35, 32, 29, 26, 21, 18, 14, 12, 9, 5, 2]),
    ("divot", [81, 77, 73, 68, 65, 58, 50, 42, 35, 31, 26, 21, 15, 11, 0, 0, 0, 0, 0, 0, 0, 0, 24, 10, 5]),
    ("coolSlant", [79, 73, 68, 68, 68, 68, 68, 68, 56, 43, 31, 23, 14, 7, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
];

/// How cameras look by default, as PowerPoint tells it to a script: turned about the upright axis, the level
/// axis and the line of sight, and the field of view, in degrees.
#[rustfmt::skip]
const CAMERAS: &[(&str, [f64; 3], f64)] = &[
    ("orthographicFront", [0.0; 3], 0.0),
    ("isometricTopUp", [314.7, 324.6, 60.2], 0.0),
    ("isometricTopDown", [45.3, 324.6, 299.8], 0.0),
    ("isometricBottomUp", [45.3, 35.4, 60.2], 0.0),
    ("isometricBottomDown", [314.7, 35.4, 299.8], 0.0),
    ("isometricLeftUp", [45.0, 325.0, 0.0], 0.0),
    ("isometricLeftDown", [45.0, 35.0, 0.0], 0.0),
    ("isometricRightUp", [315.0, 35.0, 0.0], 0.0),
    ("isometricRightDown", [315.0, 325.0, 0.0], 0.0),
    ("isometricOffAxis1Left", [64.0, 18.0, 0.0], 0.0),
    ("isometricOffAxis1Right", [334.0, 18.0, 0.0], 0.0),
    ("isometricOffAxis1Top", [306.5, 301.3, 57.6], 0.0),
    ("isometricOffAxis2Left", [26.0, 18.0, 0.0], 0.0),
    ("isometricOffAxis2Right", [296.0, 18.0, 0.0], 0.0),
    ("isometricOffAxis2Top", [53.5, 301.3, 302.4], 0.0),
    ("isometricOffAxis3Left", [64.0, 342.0, 0.0], 0.0),
    ("isometricOffAxis3Right", [334.0, 342.0, 0.0], 0.0),
    ("isometricOffAxis3Bottom", [306.5, 58.7, 302.4], 0.0),
    ("isometricOffAxis4Left", [26.0, 342.0, 0.0], 0.0),
    ("isometricOffAxis4Right", [296.0, 342.0, 0.0], 0.0),
    ("isometricOffAxis4Bottom", [53.5, 58.7, 57.6], 0.0),
    ("perspectiveFront", [0.0, 0.0, 0.0], 45.0),
    ("perspectiveLeft", [20.0, 0.0, 0.0], 45.0),
    ("perspectiveRight", [340.0, 0.0, 0.0], 45.0),
    ("perspectiveAbove", [0.0, 340.0, 0.0], 45.0),
    ("perspectiveBelow", [0.0, 20.0, 0.0], 45.0),
    ("perspectiveAboveLeftFacing", [14.3, 39.3, 341.1], 45.0),
    ("perspectiveAboveRightFacing", [345.7, 39.3, 18.9], 45.0),
    ("perspectiveContrastingLeftFacing", [43.9, 10.4, 356.4], 45.0),
    ("perspectiveContrastingRightFacing", [316.1, 10.4, 3.6], 45.0),
    ("perspectiveHeroicLeftFacing", [14.3, 349.0, 2.6], 45.0),
    ("perspectiveHeroicRightFacing", [345.7, 349.0, 357.4], 45.0),
    ("perspectiveHeroicExtremeLeftFacing", [34.5, 8.1, 357.1], 80.0),
    ("perspectiveHeroicExtremeRightFacing", [325.5, 8.1, 2.9], 80.0),
    ("perspectiveRelaxed", [0.0, 309.6, 0.0], 45.0),
    ("perspectiveRelaxedModerately", [0.0, 324.8, 0.0], 45.0),
];

/// What a material does with light: how strong and how small reflexes are,
/// and what happens where the surface turns away: darker or lighter.
struct Matter {
    gloss: f64,
    small: f64,
    rim: f64,
}

fn matter(name: &str) -> Matter {
    let (gloss, small, rim) = match name {
        "warmMatte" => (0.35, 60.0, 0.0),
        "plastic" => (0.7, 60.0, 0.0),
        "metal" => (1.6, 60.0, 0.6),
        "dkEdge" => (1.0, 250.0, -0.6),
        "softEdge" => (1.0, 250.0, 0.6),
        "flat" => (1.0, 250.0, -0.6),
        "powder" => (0.35, 20.0, 0.4),
        "translucentPowder" => (0.35, 20.0, 0.0),
        "clear" => (1.0, 60.0, 0.0),
        _ => (0.0, 1.0, 0.0),
    };
    Matter { gloss, small, rim }
}

/// An edge: how far it reaches in and how high it is, in points.
#[derive(Debug, Clone, PartialEq)]
struct Edge {
    width: f64,
    height: f64,
    /// How steep it is, and its height from the rim on, for a height of 1.
    slope: [f64; STEPS],
    rise: [f64; STEPS + 1],
}

impl Edge {
    fn of(el: Option<&Element>) -> Option<Self> {
        let el = el?;
        let size = |n| length(el, n).unwrap_or(6.0).clamp(0.0, 4000.0);
        let (width, height) = (size("w"), size("h"));
        if width <= 0.0 || height <= 0.0 {
            return None;
        }
        let name = el.attr("prst").unwrap_or("circle");
        let form = &FORMS.iter().find(|f| f.0 == name).unwrap_or(&FORMS[0]).1;
        let slope = form.map(|a| f64::from(a).to_radians().tan());
        let mut rise = [0.0; STEPS + 1];
        for i in 0..STEPS {
            rise[i + 1] = rise[i] + slope[i] / STEPS as f64;
        }
        Some(Self {
            width,
            height,
            slope,
            rise,
        })
    }

    /// Its height so far from the rim, seen from the rim.
    fn at(&self, inside: f64) -> f64 {
        let u = (inside / self.width).clamp(0.0, 1.0) * STEPS as f64;
        let i = (u as usize).min(STEPS - 1);
        let part = u - i as f64;
        (self.rise[i] * (1.0 - part) + self.rise[i + 1] * part) * self.height
    }

    /// How steep it is there.
    fn steep(&self, inside: f64) -> f64 {
        if inside >= self.width {
            return 0.0;
        }
        let u = (inside / self.width * STEPS as f64 - 0.5).clamp(0.0, (STEPS - 1) as f64);
        let i = (u as usize).min(STEPS - 2);
        let part = u - i as f64;
        let (a, b) = (self.slope[i], self.slope[i + 1]);
        // A kink stays one.
        let steep = if (a - b).abs() > 1.5 && a.min(b) < 1.5 {
            if part < 0.5 { a } else { b }
        } else {
            a * (1.0 - part) + b * part
        };
        steep * self.height / self.width
    }

    fn top(&self) -> f64 {
        self.rise.iter().copied().fold(0.0, f64::max) * self.height
    }
}

/// How something stands in space.
#[derive(Debug, Clone, PartialEq)]
pub struct Solid {
    /// The turn from the shape to the eye.
    turn: [Vec3; 3],
    /// How far the eye is away, in points; nothing if everything is seen
    /// from straight ahead.
    eye: Option<f64>,
    /// How far what lies behind is moved to the right and up, for its depth.
    lean: (f64, f64),
    front: Option<Edge>,
    back: Option<Edge>,
    depth: f64,
    sides: Option<Vec3>,
    contour: Option<(f64, Vec3)>,
    /// Material and light; nothing if the colours stay as they are.
    surface: Option<Space>,
    light_turn: f64,
}

/// How a slanting view moves what lies behind, measured in PowerPoint.
fn leaning(preset: &str) -> (f64, f64) {
    let Some(way) = preset.strip_prefix("oblique") else {
        return (0.0, 0.0);
    };
    let to = |less: &str, more: &str| {
        f64::from(u8::from(way.contains(more))) - f64::from(u8::from(way.contains(less)))
    };
    let (x, y) = (to("Left", "Right"), to("Bottom", "Top"));
    let far = if x != 0.0 && y != 0.0 { 0.25 } else { 0.3 };
    (x * far, y * far)
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: Vec3) -> Vec3 {
    let n = dot(a, a).sqrt().max(1e-9);
    a.map(|v| v / n)
}

/// What is turned about the upright, the level and the far axis, in degrees.
fn turned([x, y, z]: Vec3) -> [Vec3; 3] {
    let ((sx, cx), (sy, cy), (sz, cz)) = (
        x.to_radians().sin_cos(),
        y.to_radians().sin_cos(),
        z.to_radians().sin_cos(),
    );
    let first = [[cx, 0.0, -sx], [0.0, 1.0, 0.0], [sx, 0.0, cx]];
    let second = [[1.0, 0.0, 0.0], [0.0, cy, -sy], [0.0, sy, cy]];
    let third = [[cz, -sz, 0.0], [sz, cz, 0.0], [0.0, 0.0, 1.0]];
    times(third, times(second, first))
}

fn times(a: [Vec3; 3], b: [Vec3; 3]) -> [Vec3; 3] {
    a.map(|row| [0, 1, 2].map(|i| row[0] * b[0][i] + row[1] * b[1][i] + row[2] * b[2][i]))
}

impl Solid {
    /// Reads `a:scene3d` and `a:sp3d`; nothing if the shape is flat and seen
    /// from ahead.
    pub fn of(scene: Option<&Element>, body: Option<&Element>, look: &Look) -> Option<Self> {
        let camera = scene.and_then(|s| s.child(ns::A, "camera"));
        let preset = camera
            .and_then(|c| c.attr("prst"))
            .unwrap_or("orthographicFront");
        let known = CAMERAS.iter().find(|c| c.0 == preset);
        let degrees = |el: &Element, n: &str| number(el, n).unwrap_or(0.0) / 60_000.0;
        let own = camera
            .and_then(|c| c.child(ns::A, "rot"))
            .map(|r| [degrees(r, "lon"), degrees(r, "lat"), degrees(r, "rev")]);
        if known.is_none()
            && own.is_none()
            && !preset.starts_with("legacy")
            && !preset.starts_with("oblique")
        {
            look.note(format!("the view \"{preset}\" is drawn from the front"));
        }
        let (angles, view) = known.map_or(([0.0; 3], 0.0), |c| (c.1, c.2));
        let perspective = preset.starts_with("perspective");
        let view = camera
            .filter(|_| perspective)
            .and_then(|c| number(c, "fov"))
            .map_or(if perspective { 45.0 } else { view }, |v| v / 60_000.0)
            .clamp(0.0, 170.0);
        let angles = own.unwrap_or(angles);
        let rig = scene.and_then(|s| s.child(ns::A, "lightRig"));
        let light = rig.and_then(|r| r.attr("rig")).unwrap_or("threePt");
        let light = RIGS.iter().find(|r| r.name == light).unwrap_or(&RIGS[0]);
        let light_turn = rig
            .and_then(|r| r.child(ns::A, "rot"))
            .map_or(0.0, |r| degrees(r, "rev"));
        let material = body
            .and_then(|b| b.attr("prstMaterial"))
            .unwrap_or("warmMatte");
        let material = MATERIALS
            .iter()
            .copied()
            .find(|m| *m == material)
            .unwrap_or("matte");
        let part = |n| body.and_then(|b| b.child(ns::A, n));
        let color = |n| {
            let c = look.color_in(part(n)?, None)?;
            Some([c[0], c[1], c[2]].map(f64::from))
        };
        let size = |n| {
            body.and_then(|b| length(b, n))
                .unwrap_or(0.0)
                .clamp(0.0, 4000.0)
        };
        let flat = angles.iter().all(|a| a.rem_euclid(360.0) == 0.0);
        let solid = Self {
            turn: turned(angles),
            lean: leaning(preset),
            eye: (view > 0.1).then(|| 450.0 / (view.to_radians() / 2.0).tan()),
            front: Edge::of(part("bevelT")),
            back: Edge::of(part("bevelB")),
            depth: size("extrusionH"),
            sides: color("extrusionClr"),
            contour: Some((size("contourW"), color("contourClr").unwrap_or([0.0; 3])))
                .filter(|c| c.0 > 0.0),
            surface: Some(Space {
                material,
                light: light.name,
                ..Space::default()
            }),
            light_turn,
        };
        let plain = flat
            && solid.depth == 0.0
            && solid.front.is_none()
            && solid.contour.is_none()
            && body.is_none_or(|b| b.attr("prstMaterial").is_none());
        (!plain).then_some(solid)
    }

    /// Seen with the camera of the group around it.
    pub fn seen_as(self, group: &Self) -> Self {
        Self {
            turn: group.turn,
            eye: group.eye,
            lean: group.lean,
            ..self
        }
    }

    /// Whether it would look as it does flat.
    fn is_plain(&self) -> bool {
        self.surface.is_none()
            && self.front.is_none()
            && self.contour.is_none()
            && self.turn == turned([0.0; 3])
    }

    /// The same view of something flat that keeps its colours, such as the
    /// words on a shape.
    pub fn plane(&self) -> Self {
        Self {
            front: None,
            back: None,
            depth: 0.0,
            sides: None,
            contour: None,
            surface: None,
            ..self.clone()
        }
    }

    /// The colour of a surface that looks into this direction, seen from
    /// `eye`, both as the shape has them: the lamps turn with it.
    fn lit(&self, color: Vec3, normal: Vec3, eye: Vec3) -> Vec3 {
        let Some(surface) = &self.surface else {
            return color;
        };
        let rig = RIGS
            .iter()
            .find(|r| r.name == surface.light)
            .unwrap_or(&RIGS[0]);
        let made = matter(surface.material);
        // The light is turned clockwise.
        let (sin, cos) = (-self.light_turn).to_radians().sin_cos();
        let mut dull = rig.around;
        let mut gloss = [0.0; 3];
        for (from, color, shine) in rig.lamps {
            let from = [
                from[0] * cos - from[1] * sin,
                from[0] * sin + from[1] * cos,
                from[2],
            ];
            // The reflex is seen where the light is thrown to the eye. Around
            // a ball that is as wide as with four to five times the power on
            // the way halfway between the two, by which it was measured.
            let hits = dot(normal, from);
            let thrown = 2.0 * hits * dot(normal, eye) - dot(from, eye);
            let shines = thrown.max(0.0).powf(made.small / 5.0) * made.gloss * 255.0;
            let hits = hits.max(0.0);
            for i in 0..3 {
                dull[i] += color[i] * hits;
                gloss[i] += shine[i] * shines;
            }
        }
        let dull = dull.map(|v| v.max(0.0));
        let away = (1.0 - dot(normal, eye).clamp(0.0, 1.0)).powi(4);
        let (powder, _) = match surface.material {
            "powder" | "translucentPowder" => surface.face([0.0; 3]),
            _ => ([0.0; 3], 1.0),
        };
        // What powder adds was measured from the front, with the reflexes
        // there.
        let (mut ahead, mut seen) = (rig.around, [0.0; 3]);
        for (from, color, shine) in rig.lamps {
            let shines = from[2].max(0.0).powf(made.small / 5.0) * made.gloss * 255.0;
            for i in 0..3 {
                ahead[i] += color[i] * from[2].max(0.0);
                seen[i] += shine[i] * shines;
            }
        }
        let ahead = ahead.map(|v| v.max(0.2));
        let powder = [0, 1, 2].map(|i| (powder[i] - seen[i]).max(0.0));
        [0, 1, 2].map(|i| {
            let base = match surface.material {
                "flat" => color[i],
                "powder" => (color[i] * 0.5 + powder[i] / ahead[i]) * dull[i],
                _ => color[i] * dull[i] + powder[i] * dull[i] / ahead[i],
            };
            let base = base + gloss[i];
            if made.rim < 0.0 {
                base * (1.0 + made.rim * away)
            } else {
                base + (255.0 - base).max(0.0) * made.rim * away
            }
            .clamp(0.0, 255.0)
        })
    }

    /// What is drawn flat, standing in space. `center` is the middle of the
    /// shape and `zoom` how many pixels a point has.
    pub fn stand(
        &self,
        flat: &Layer,
        center: (f64, f64),
        zoom: f64,
        size: (usize, usize),
        late: impl Fn() -> bool,
    ) -> Option<Layer> {
        if self.is_plain() {
            return Some(flat.clone());
        }
        let field = Field::of(flat.cover());
        let scaled = |e: &Option<Edge>| {
            e.as_ref().map(|e| Edge {
                width: e.width * zoom,
                height: e.height * zoom,
                ..e.clone()
            })
        };
        let body = Body {
            front: scaled(&self.front),
            back: scaled(&self.back),
            depth: self.depth * zoom,
            field: &field,
            center,
        };
        let eye = self.eye.map(|e| e * zoom);
        let sheet = body.is_sheet();
        let line = self.contour.map(|(w, c)| (w * zoom, c));
        let hides = self.surface.as_ref().map_or(1.0, |s| s.face([0.0; 3]).1);

        // The part of the picture it can be seen in.
        let (low, high) = body.reach();
        let cover = flat.cover();
        let box_x = [
            cover.left as f64 - center.0,
            cover.left as f64 + cover.width as f64 - center.0,
        ];
        let box_y = [
            center.1 - cover.top as f64 - cover.height as f64,
            center.1 - cover.top as f64,
        ];
        let (mut l, mut t, mut r, mut b) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for x in box_x {
            for y in box_y {
                for z in [low, high] {
                    let (x, y) = (x - z * self.lean.0, y - z * self.lean.1);
                    let [x, y, z] = self.turn.map(|row| dot(row, [x, y, z]));
                    let near = match eye {
                        // What is behind the eye fills everything.
                        Some(e) if z > e * 0.9 => 1.0e4,
                        Some(e) => e / (e - z),
                        None => 1.0,
                    };
                    (l, r) = (l.min(x * near), r.max(x * near));
                    (t, b) = (t.min(-y * near), b.max(-y * near));
                }
            }
        }
        let edge = |v: f64, max: usize| v.clamp(0.0, max as f64) as usize;
        let (left, right) = (
            edge((l + center.0).floor() - 1.0, size.0),
            edge((r + center.0).ceil() + 1.0, size.0),
        );
        let (top, bottom) = (
            edge((t + center.1).floor() - 1.0, size.1),
            edge((b + center.1).ceil() + 1.0, size.1),
        );
        if left >= right || top >= bottom {
            return None;
        }
        // The turn back, from the eye to the shape.
        let back = [0, 1, 2].map(|i| self.turn.map(|row| row[i]));
        let (width, height) = (right - left, bottom - top);
        let mut color = vec![[0u8; 3]; width * height];
        let mut alpha = vec![0u8; width * height];
        const SPOTS: [(f64, f64); 4] = [
            (0.375, 0.125),
            (0.875, 0.375),
            (0.125, 0.625),
            (0.625, 0.875),
        ];
        for y in 0..height {
            if late() {
                break;
            }
            for x in 0..width {
                let mut sum = [0.0; 4];
                for (dx, dy) in SPOTS {
                    let sx = (left + x) as f64 + dx - center.0;
                    let sy = center.1 - ((top + y) as f64 + dy);
                    let (from, way) = match eye {
                        Some(e) => ([0.0, 0.0, e], [sx, sy, -e]),
                        None => ([sx, sy, 0.0], [-self.lean.0, -self.lean.1, -1.0]),
                    };
                    let from = back.map(|row| dot(row, from));
                    let way = unit(back.map(|row| dot(row, way)));
                    let Some(hit) = body.hit(from, way, eye.is_some()) else {
                        continue;
                    };
                    let (rgb, a) = if sheet {
                        flat.between_pixels(hit.at[0] + center.0, center.1 - hit.at[1])
                    } else {
                        flat_color(flat, &field, center, hit.at)
                    };
                    if a == 0.0 {
                        continue;
                    }
                    let rgb = match (line, self.sides) {
                        (Some((w, c)), _) if hit.rim < w => c,
                        (_, Some(c)) if hit.side => c,
                        _ => rgb,
                    };
                    let eye = way.map(|v| -v);
                    // The back of something thin looks to the eye as well.
                    let normal = if dot(hit.normal, eye) < 0.0 && !hit.side {
                        hit.normal.map(|v| -v)
                    } else {
                        hit.normal
                    };
                    let rgb = self.lit(rgb, normal, eye);
                    // Clear things hide more of what is behind them the more they
                    // turn away, and powder the less.
                    let faces = dot(normal, eye).clamp(0.0, 1.0);
                    let a = a * match hides {
                        h if h >= 1.0 => 1.0,
                        h if h < 0.5 => 1.0 - (1.0 - h) * faces,
                        h => h * faces,
                    };
                    for i in 0..3 {
                        sum[i] += rgb[i] * a;
                    }
                    sum[3] += a;
                }
                let i = y * width + x;
                alpha[i] = (sum[3] / 4.0 * 255.0).round() as u8;
                color[i] = [sum[0], sum[1], sum[2]].map(|c| (c / 4.0).round().min(255.0) as u8);
            }
        }
        Some(Layer::new(
            color,
            Cover {
                alpha,
                left: left as i64,
                top: top as i64,
                width,
                height,
            },
        ))
    }
}

/// The colour of a flat shape at a place, or just inside of it, and how much
/// it covers.
fn flat_color(flat: &Layer, field: &Field, center: (f64, f64), at: Vec3) -> (Vec3, f64) {
    let (mut x, mut y) = (at[0] + center.0, center.1 - at[1]);
    let inside = field.at(x, y);
    if inside < 1.5 {
        let (gx, gy) = field.grows(x, y);
        (x, y) = (x + gx * (1.5 - inside), y + gy * (1.5 - inside));
    }
    flat.at(x, y)
}

/// How far each pixel is inside the edge of something, in pixels.
struct Field {
    inside: Vec<f32>,
    left: f64,
    top: f64,
    width: usize,
    height: usize,
}

impl Field {
    fn of(cover: &Cover) -> Self {
        // One more pixel all around, which is outside.
        let (w, h) = (cover.width + 2, cover.height + 2);
        const FAR: f32 = 1.0e12;
        let mut far = vec![0.0f32; w * h];
        // What lets light through is as solid as it gets.
        let full = cover.alpha.iter().copied().max().unwrap_or(0);
        for y in 0..cover.height {
            for x in 0..cover.width {
                if cover.alpha[y * cover.width + x] > full / 2 {
                    far[(y + 1) * w + x + 1] = FAR;
                }
            }
        }
        let mut line = Vec::new();
        for x in 0..w {
            line.clear();
            line.extend((0..h).map(|y| far[y * w + x]));
            nearest(&mut line);
            for (y, v) in line.iter().enumerate() {
                far[y * w + x] = *v;
            }
        }
        for row in far.chunks_exact_mut(w) {
            nearest(row);
        }
        for v in &mut far {
            *v = v.sqrt() - 0.5;
        }
        // The rim itself goes through the pixels it covers in part.
        for y in 0..cover.height {
            for x in 0..cover.width {
                let v = &mut far[(y + 1) * w + x + 1];
                let part = f32::from(cover.alpha[y * cover.width + x]) / f32::from(full.max(1));
                if part < 1.0 {
                    *v = part - 0.5;
                } else if *v < 1.0 {
                    *v = v.max(0.5);
                }
            }
        }
        Self {
            inside: far,
            left: cover.left as f64 - 1.0,
            top: cover.top as f64 - 1.0,
            width: w,
            height: h,
        }
    }

    /// How far a place is inside, less than zero outside.
    fn at(&self, x: f64, y: f64) -> f64 {
        let (x, y) = (x - self.left - 0.5, y - self.top - 0.5);
        if x < 0.0 || y < 0.0 {
            return -0.5;
        }
        let (i, j) = (x as usize, y as usize);
        if i + 1 >= self.width || j + 1 >= self.height {
            return -0.5;
        }
        let (u, v) = (x - i as f64, y - j as f64);
        let p = |i: usize, j: usize| f64::from(self.inside[j * self.width + i]);
        (p(i, j) * (1.0 - u) + p(i + 1, j) * u) * (1.0 - v)
            + (p(i, j + 1) * (1.0 - u) + p(i + 1, j + 1) * u) * v
    }

    /// The way inwards at a place.
    fn grows(&self, x: f64, y: f64) -> (f64, f64) {
        // Further inside, the steps of the rim should not show.
        let r = (self.at(x, y) * 0.25).clamp(1.5, 8.0);
        let dx = self.at(x + r, y) - self.at(x - r, y);
        let dy = self.at(x, y + r) - self.at(x, y - r);
        let n = dx.hypot(dy);
        if n < 1e-6 {
            return (0.0, 0.0);
        }
        (dx / n, dy / n)
    }
}

/// The squares of the distances to the nearest zero of a line, where each
/// place has the square of a distance across it already.
fn nearest(line: &mut [f32]) {
    let n = line.len();
    if n == 0 {
        return;
    }
    let f: Vec<f64> = line.iter().map(|v| f64::from(*v)).collect();
    // The lowest of the parabolas that stand on each place.
    let mut feet = vec![0usize; n];
    let mut from = vec![0.0f64; n + 1];
    let mut k = 0;
    from[0] = f64::NEG_INFINITY;
    from[1] = f64::INFINITY;
    for q in 1..n {
        loop {
            let p = feet[k];
            let (qq, pp) = (q as f64, p as f64);
            let meet = ((f[q] + qq * qq) - (f[p] + pp * pp)) / (2.0 * (qq - pp));
            if meet <= from[k] && k > 0 {
                k -= 1;
                continue;
            }
            k += 1;
            feet[k] = q;
            from[k] = meet;
            from[k + 1] = f64::INFINITY;
            break;
        }
    }
    let mut k = 0;
    for (q, v) in line.iter_mut().enumerate() {
        while from[k + 1] < q as f64 {
            k += 1;
        }
        let d = q as f64 - feet[k] as f64;
        *v = (d * d + f[feet[k]]) as f32;
    }
}

/// Where the eye meets a body.
struct Hit {
    at: Vec3,
    normal: Vec3,
    side: bool,
    /// How far it is from the nearest rim.
    rim: f64,
}

/// What a flat shape becomes with depth and edges, in pixels. The face in
/// front lies at zero, and the rest behind it.
struct Body<'a> {
    front: Option<Edge>,
    back: Option<Edge>,
    depth: f64,
    field: &'a Field,
    center: (f64, f64),
}

impl Body<'_> {
    fn top(&self, inside: f64) -> f64 {
        self.front
            .as_ref()
            .map_or(0.0, |e| e.at(inside) - e.at(e.width))
    }

    /// The lowest place of the side in front, from where the depth goes on.
    fn base(&self) -> f64 {
        self.top(0.0).min(0.0)
    }

    fn bottom(&self, inside: f64) -> f64 {
        self.base() - self.depth - self.back.as_ref().map_or(0.0, |e| e.at(inside))
    }

    /// Whether it has no depth at all.
    fn is_sheet(&self) -> bool {
        let (low, high) = self.reach();
        high - low < 0.5
    }

    /// The lowest and the highest it goes.
    fn reach(&self) -> (f64, f64) {
        let high = self
            .front
            .as_ref()
            .map_or(0.0, |e| (e.top() - e.at(e.width)).max(0.0));
        let low = self.base() - self.depth - self.back.as_ref().map_or(0.0, Edge::top);
        (low, high)
    }

    fn inside(&self, [x, y, _]: Vec3) -> f64 {
        self.field.at(x + self.center.0, self.center.1 - y)
    }

    fn hit(&self, from: Vec3, way: Vec3, near: bool) -> Option<Hit> {
        let (low, high) = self.reach();
        let at = |t: f64| [0, 1, 2].map(|i| from[i] + way[i] * t);
        if self.is_sheet() {
            if way[2].abs() < 1e-6 {
                return None;
            }
            let t = -from[2] / way[2];
            let p = at(t);
            let inside = self.inside(p);
            return ((!near || t > 0.0) && inside > -0.5).then_some(Hit {
                at: p,
                normal: [0.0, 0.0, 1.0],
                side: false,
                rim: inside,
            });
        }
        // The part of the way that is within the box around it.
        let f = self.field;
        let sides = [
            (
                f.left - self.center.0,
                f.left + f.width as f64 - self.center.0,
            ),
            (
                self.center.1 - f.top - f.height as f64,
                self.center.1 - f.top,
            ),
            (low, high),
        ];
        let (mut start, mut end) = (if near { 0.0 } else { f64::MIN }, f64::MAX);
        for i in 0..3 {
            if way[i].abs() < 1e-9 {
                if from[i] < sides[i].0 || from[i] > sides[i].1 {
                    return None;
                }
                continue;
            }
            let (a, b) = (
                (sides[i].0 - from[i]) / way[i],
                (sides[i].1 - from[i]) / way[i],
            );
            (start, end) = (start.max(a.min(b)), end.min(a.max(b)));
        }
        if start >= end {
            return None;
        }
        let within = |p: Vec3| {
            let d = self.inside(p);
            d > 0.0 && p[2] <= self.top(d) + 1e-6 && p[2] >= self.bottom(d) - 1e-6
        };
        let steps = ((end - start).ceil().max(1.0) as usize).min(600);
        let step = (end - start) / steps as f64;
        let mut before = start;
        let mut found = None;
        for i in 0..=steps {
            let t = start + step * i as f64;
            if within(at(t)) {
                found = Some(t);
                break;
            }
            before = t;
        }
        let mut t = found?;
        if t > before {
            for _ in 0..6 {
                let half = (before + t) / 2.0;
                if within(at(half)) {
                    t = half;
                } else {
                    before = half;
                }
            }
        }
        let p = at(t);
        let inside = self.inside(p).max(0.0);
        let (gx, gy) = self.field.grows(p[0] + self.center.0, self.center.1 - p[1]);
        let outwards = [-gx, gy];
        let tilted = |steep: f64, way: f64| unit([outwards[0] * steep, outwards[1] * steep, way]);
        let (top, bottom) = (self.top(inside), self.bottom(inside));
        let (rim, side, normal) = if p[2] >= top - 1.0 - 0.02 * (high - low).min(50.0) {
            let steep = self.front.as_ref().map_or(0.0, |e| e.steep(inside));
            (inside, false, tilted(steep, 1.0))
        } else if p[2] <= bottom + 1.0 && way[2] > 0.0 {
            let steep = self.back.as_ref().map_or(0.0, |e| e.steep(inside));
            (inside, self.back.is_some(), tilted(steep, -1.0))
        } else {
            let rim = (self.top(0.0) - p[2]).min(p[2] - self.bottom(0.0));
            (rim.max(0.0), true, [outwards[0], outwards[1], 0.0])
        };
        Some(Hit {
            at: p,
            normal,
            side,
            rim,
        })
    }
}

const MATERIALS: [&str; 10] = [
    "warmMatte",
    "matte",
    "plastic",
    "metal",
    "dkEdge",
    "softEdge",
    "flat",
    "powder",
    "translucentPowder",
    "clear",
];
