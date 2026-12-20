//! Shapes in space: bevels, depth, contours, what a shape seems to be made
//! of, how it is lit and from where it is seen.

use crate::color::Color;
use crate::units::Emu;
use crate::xml::XmlWriter;

/// An edge that is cut or rounded off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bevel {
    /// The preset name in DrawingML, such as `circle`.
    pub kind: &'static str,
    /// How far it reaches into the shape.
    pub width: Emu,
    /// How high it is.
    pub height: Emu,
}

/// From where a shape is seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Camera {
    /// The preset name in DrawingML, such as `orthographicFront`.
    pub preset: &'static str,
    /// The field of view in 60000ths of a degree, if it is not the usual one.
    pub view: Option<i32>,
    /// Turned about the upright axis, the level axis and the line of sight,
    /// in 60000ths of a degree; as the preset has it if `None`.
    pub turn: Option<[i32; 3]>,
}

/// A shape in space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Space {
    /// From where it is seen.
    pub camera: Camera,
    /// The preset name of the light in DrawingML, such as `threePt`.
    pub light: &'static str,
    /// How the light is turned, in 60000ths of a degree.
    pub light_turn: i32,
    /// The edge in front.
    pub front: Option<Bevel>,
    /// The edge at the back.
    pub back: Option<Bevel>,
    /// How deep the shape is, and the colour of its sides.
    pub depth: Emu,
    /// The colour of the sides; that of the shape if `None`.
    pub depth_color: Option<Color>,
    /// A line along all edges.
    pub contour: Option<(Emu, Color)>,
    /// The preset name of the material in DrawingML.
    pub material: &'static str,
}

/// What PowerPoint for Mac makes of a surface seen from the front under each
/// light: by how much it takes the colours, and what powder and translucent
/// powder add. Measured on 900 shapes.
const LIGHTS: &[(&str, [f64; 3], [f64; 3], f64)] = &[
    ("threePt", [1.04; 3], [178.0; 3], 47.0),
    ("balanced", [0.953; 3], [165.0; 3], 43.0),
    ("soft", [0.969; 3], [149.0; 3], 25.0),
    ("harsh", [0.835; 3], [122.0; 3], 16.0),
    ("flood", [0.859; 3], [132.0; 3], 22.0),
    ("contrasting", [1.0; 3], [132.0; 3], 4.0),
    ("morning", [0.871, 0.851, 0.773], [115.0, 112.0, 102.0], 4.0),
    ("sunrise", [0.835, 0.788, 0.675], [110.0, 103.0, 88.0], 3.0),
    ("sunset", [0.831, 0.702, 0.557], [109.0, 89.0, 71.0], 1.0),
    ("chilly", [1.0, 0.992, 1.04], [130.0, 128.0, 134.0], 2.0),
    ("freezing", [0.686, 0.745, 0.863], [91.0, 100.0, 115.0], 4.0),
    ("flat", [1.0; 3], [155.0; 3], 27.0),
    ("twoPt", [0.984; 3], [161.0; 3], 35.0),
    ("glow", [1.0; 3], [132.0; 3], 4.0),
    ("brightRoom", [1.0; 3], [148.0; 3], 20.0),
];

impl Default for Space {
    fn default() -> Self {
        Self {
            camera: Camera {
                preset: "orthographicFront",
                view: None,
                turn: None,
            },
            light: "threePt",
            light_turn: 0,
            front: None,
            back: None,
            depth: Emu(0),
            depth_color: None,
            contour: None,
            material: "warmMatte",
        }
    }
}

impl Space {
    /// Whether the shape itself is more than flat, not only seen from
    /// somewhere else.
    pub fn solid(&self) -> bool {
        self.front.is_some()
            || self.back.is_some()
            || self.depth.0 > 0
            || self.contour.is_some()
            || self.material != Self::default().material
    }

    /// Whether it is seen from anywhere but the front.
    pub fn turned(&self) -> bool {
        self.camera != Self::default().camera
    }

    /// The colour a surface of this colour has when it is seen from the
    /// front, and how much of what is behind it it hides, from 0 to 1.
    pub fn face(&self, color: [f64; 3]) -> ([f64; 3], f64) {
        let (_, light, powder, veil) = LIGHTS
            .iter()
            .find(|l| l.0 == self.light)
            .unwrap_or(&LIGHTS[0]);
        let lit = [0, 1, 2].map(|i| color[i] * light[i]);
        let (made, hides) = match self.material {
            "flat" => (color, 1.0),
            "powder" => ([0, 1, 2].map(|i| lit[i] * 0.5 + powder[i]), 1.0),
            "translucentPowder" => (lit.map(|c| c + veil / 0.7), 0.7),
            "clear" => (lit, 0.1),
            _ => (lit, 1.0),
        };
        (made.map(|c| c.clamp(0.0, 255.0)), hides)
    }

    /// Writes `a:scene3d` and, where the shape itself is more than flat,
    /// `a:sp3d`.
    pub fn write(&self, w: &mut XmlWriter) {
        let angle = |a: i32| a.rem_euclid(21_600_000);
        w.start("a:scene3d");
        w.start("a:camera").attr("prst", self.camera.preset);
        if let Some(view) = self.camera.view {
            w.attr("fov", view.clamp(0, 10_800_000));
        }
        if let Some([upright, level, sight]) = self.camera.turn {
            w.start("a:rot")
                .attr("lat", angle(level))
                .attr("lon", angle(upright))
                .attr("rev", angle(sight))
                .end();
        }
        w.end();
        w.start("a:lightRig")
            .attr("rig", self.light)
            .attr("dir", "t");
        if self.light_turn != 0 {
            w.start("a:rot")
                .attr("lat", 0)
                .attr("lon", 0)
                .attr("rev", angle(self.light_turn))
                .end();
        }
        w.end();
        w.end();
        if !self.solid() {
            return;
        }
        w.start("a:sp3d");
        if self.depth.0 > 0 {
            w.attr("extrusionH", self.depth.0.min(Emu::MAX));
        }
        if let Some((width, _)) = self.contour {
            w.attr("contourW", width.0.clamp(0, Emu::MAX));
        }
        if self.material != Self::default().material {
            w.attr("prstMaterial", self.material);
        }
        for (tag, bevel) in [("a:bevelT", self.front), ("a:bevelB", self.back)] {
            if let Some(b) = bevel {
                w.start(tag)
                    .attr("w", b.width.0.clamp(0, Emu::MAX))
                    .attr("h", b.height.0.clamp(0, Emu::MAX))
                    .attr("prst", b.kind)
                    .end();
            }
        }
        if let Some(color) = self.depth_color.filter(|_| self.depth.0 > 0) {
            w.start("a:extrusionClr");
            color.write(w);
            w.end();
        }
        if let Some((_, color)) = self.contour {
            w.start("a:contourClr");
            color.write(w);
            w.end();
        }
        w.end();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_comes_in_the_order_of_the_schema() {
        let mut w = XmlWriter::new();
        let bevel = Bevel {
            kind: "circle",
            width: Emu(5),
            height: Emu(6),
        };
        Space {
            camera: Camera {
                preset: "perspectiveFront",
                view: Some(2_700_000),
                turn: Some([-60_000, 60_000, 0]),
            },
            light_turn: 60_000,
            front: Some(bevel),
            back: Some(bevel),
            depth: Emu(7),
            depth_color: Some(Color::rgb(1, 2, 3)),
            contour: Some((Emu(8), Color::rgb(4, 5, 6))),
            material: "metal",
            ..Space::default()
        }
        .write(&mut w);
        assert_eq!(
            w.finish(),
            concat!(
                r#"<a:scene3d><a:camera prst="perspectiveFront" fov="2700000"><a:rot lat="60000" lon="21540000" rev="0"/></a:camera>"#,
                r#"<a:lightRig rig="threePt" dir="t"><a:rot lat="0" lon="0" rev="60000"/></a:lightRig></a:scene3d>"#,
                r#"<a:sp3d extrusionH="7" contourW="8" prstMaterial="metal"><a:bevelT w="5" h="6" prst="circle"/><a:bevelB w="5" h="6" prst="circle"/>"#,
                r#"<a:extrusionClr><a:srgbClr val="010203"/></a:extrusionClr><a:contourClr><a:srgbClr val="040506"/></a:contourClr></a:sp3d>"#
            )
        );
    }

    #[test]
    fn surfaces_look_as_measured() {
        let face = |material, light, c: f64| {
            let s = Space {
                material,
                light,
                ..Space::default()
            };
            let (rgb, a) = s.face([c; 3]);
            // On white.
            rgb.map(|v| (v * a + 255.0 * (1.0 - a)).round() as i32)
        };
        for (material, light, c, seen) in [
            ("matte", "harsh", 128.0, [106; 3]),
            ("metal", "sunset", 192.0, [160, 134, 106]),
            ("flat", "sunset", 64.0, [64; 3]),
            ("powder", "threePt", 0.0, [178; 3]),
            ("powder", "freezing", 64.0, [112, 124, 141]),
            ("translucentPowder", "threePt", 64.0, [170; 3]),
            ("clear", "threePt", 0.0, [230; 3]),
        ] {
            let made = face(material, light, c);
            for (a, b) in made.into_iter().zip(seen) {
                assert!(
                    (a - b).abs() <= 12,
                    "{material} {light} {c}: {made:?} {seen:?}"
                );
            }
        }
    }

    #[test]
    fn what_is_only_turned_has_no_body() {
        let mut w = XmlWriter::new();
        Space::default().write(&mut w);
        assert!(!w.finish().contains("sp3d"));
    }
}
