//! Shapes with an outline of their own: the formulas of DrawingML that give
//! their points, and the paths through them.

use std::collections::HashMap;

use kheru_ooxml::{Element, ns};

use crate::canvas::{Matrix, Outline, Step};
use crate::preset::{Part, Shade};

/// The most formulas and the most steps of one shape.
const MAX_GUIDES: usize = 2000;
const MAX_STEPS: usize = 100_000;

struct Guides<'a> {
    known: HashMap<&'a str, f64>,
    w: f64,
    h: f64,
}

impl<'a> Guides<'a> {
    /// A number, a name the frame gives, or a formula worked out before.
    fn get(&self, name: &str) -> f64 {
        if let Ok(v) = name.parse::<f64>() {
            return if v.is_finite() { v } else { 0.0 };
        }
        if let Some(v) = self.known.get(name) {
            return *v;
        }
        let (w, h) = (self.w, self.h);
        let side = w.min(h);
        let part = |of: f64, n: &str| n.parse::<f64>().ok().filter(|n| *n > 0.0).map(|n| of / n);
        match name {
            "l" | "t" => 0.0,
            "r" | "w" => w,
            "b" | "h" => h,
            "hc" => w / 2.0,
            "vc" => h / 2.0,
            "ss" => side,
            "ls" => w.max(h),
            "cd2" => 10_800_000.0,
            "cd4" => 5_400_000.0,
            "cd8" => 2_700_000.0,
            "3cd4" => 16_200_000.0,
            "3cd8" => 8_100_000.0,
            "5cd8" => 13_500_000.0,
            "7cd8" => 18_900_000.0,
            _ => {
                let found = if let Some(n) = name.strip_prefix("wd") {
                    part(w, n)
                } else if let Some(n) = name.strip_prefix("hd") {
                    part(h, n)
                } else if let Some(n) = name.strip_prefix("ssd") {
                    part(side, n)
                } else {
                    None
                };
                found.unwrap_or(0.0)
            }
        }
    }

    fn work(&mut self, list: Option<&'a Element>) {
        for g in list
            .into_iter()
            .flat_map(Element::elements)
            .take(MAX_GUIDES)
        {
            let (Some(name), Some(formula)) = (g.attr("name"), g.attr("fmla")) else {
                continue;
            };
            let mut words = formula.split_whitespace();
            let op = words.next().unwrap_or_default();
            let v: Vec<f64> = words.take(3).map(|n| self.get(n)).collect();
            let at = |i: usize| v.get(i).copied().unwrap_or(0.0);
            let (a, b, c) = (at(0), at(1), at(2));
            let turn = |v: f64| (v / 60_000.0).to_radians();
            let back = |v: f64| v.to_degrees() * 60_000.0;
            let value = match op {
                "val" => a,
                "*/" => a * b / c,
                "+-" => a + b - c,
                "+/" => (a + b) / c,
                "?:" => {
                    if a > 0.0 {
                        b
                    } else {
                        c
                    }
                }
                "abs" => a.abs(),
                "at2" => back(b.atan2(a)),
                "cos" => a * turn(b).cos(),
                "sin" => a * turn(b).sin(),
                "tan" => a * turn(b).tan(),
                "cat2" => a * c.atan2(b).cos(),
                "sat2" => a * c.atan2(b).sin(),
                "max" => a.max(b),
                "min" => a.min(b),
                "mod" => (a * a + b * b + c * c).sqrt(),
                "pin" => b.max(a).min(c.max(a)),
                "sqrt" => a.max(0.0).sqrt(),
                _ => 0.0,
            };
            self.known
                .insert(name, if value.is_finite() { value } else { 0.0 });
        }
    }
}

/// A rectangle: x, y, width and height.
pub type Area = (f64, f64, f64, f64);

/// The parts of an `a:custGeom` in a frame, in points, and where its text
/// stands, if it says so.
pub fn parts(el: &Element, w: f64, h: f64) -> (Vec<Part>, Option<Area>) {
    // The formulas count in units of the file.
    let mut guides = Guides {
        known: HashMap::new(),
        w: w * 12_700.0,
        h: h * 12_700.0,
    };
    guides.work(el.child(ns::A, "avLst"));
    guides.work(el.child(ns::A, "gdLst"));
    let mut out = Vec::new();
    let mut left = MAX_STEPS;
    let paths = el.child(ns::A, "pathLst");
    for path in paths.into_iter().flat_map(Element::elements).take(1000) {
        let size = |name: &str, full: f64| {
            let own = crate::style::number(path, name).unwrap_or(0.0);
            if own > 0.0 {
                full / own
            } else {
                1.0 / 12_700.0
            }
        };
        let (sx, sy) = (size("w", w), size("h", h));
        let mut outline = Outline::default();
        let mut at = (0.0, 0.0);
        let mut begin = at;
        for step in path.elements() {
            if left == 0 {
                break;
            }
            left -= 1;
            let points: Vec<(f64, f64)> = step
                .children_named(ns::A, "pt")
                .take(3)
                .map(|p| {
                    let of = |n: &str| p.attr(n).map_or(0.0, |v| guides.get(v));
                    (of("x"), of("y"))
                })
                .collect();
            match (step.local(), points.as_slice()) {
                ("moveTo", [p, ..]) => {
                    outline.0.push(Step::Move(p.0, p.1));
                    (at, begin) = (*p, *p);
                }
                ("lnTo", [p, ..]) => {
                    outline.0.push(Step::Line(p.0, p.1));
                    at = *p;
                }
                ("quadBezTo", [a, p]) => {
                    outline.0.push(Step::Quad(a.0, a.1, p.0, p.1));
                    at = *p;
                }
                ("cubicBezTo", [a, b, p]) => {
                    outline.0.push(Step::Cubic(a.0, a.1, b.0, b.1, p.0, p.1));
                    at = *p;
                }
                ("arcTo", _) => {
                    let of = |n: &str| step.attr(n).map_or(0.0, |v| guides.get(v));
                    at = outline.arc_from(
                        at,
                        of("wR").abs(),
                        of("hR").abs(),
                        of("stAng") / 60_000.0,
                        of("swAng") / 60_000.0,
                    );
                }
                ("close", _) => {
                    outline.0.push(Step::Close);
                    at = begin;
                }
                _ => {}
            }
        }
        out.push(Part {
            // Angles of arcs are those before the path is scaled.
            outline: outline.moved(&Matrix::scale(sx, sy)),
            fill: path.attr("fill") != Some("none"),
            stroke: crate::style::yes(path, "stroke").unwrap_or(true),
            shade: path.attr("fill").map_or(Shade::None, Shade::named),
        });
    }
    let room = el.child(ns::A, "rect").map(|r| {
        let of = |n: &str, usual: &str| guides.get(r.attr(n).unwrap_or(usual)) / 12_700.0;
        let (x, y) = (of("l", "l"), of("t", "t"));
        (
            x,
            y,
            (of("r", "r") - x).max(0.0),
            (of("b", "b") - y).max(0.0),
        )
    });
    (out, room)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_give_points() {
        let xml = format!(
            r#"<a:custGeom xmlns:a="{}"><a:avLst><a:gd name="adj" fmla="val 25000"/></a:avLst>
            <a:gdLst><a:gd name="x" fmla="*/ w adj 100000"/><a:gd name="y" fmla="+- b 0 hd4"/><a:gd name="bad" fmla="*/ 1 1 0"/></a:gdLst>
            <a:rect l="x" t="0" r="r" b="vc"/><a:pathLst><a:path><a:moveTo><a:pt x="x" y="y"/></a:moveTo><a:lnTo><a:pt x="r" y="bad"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom>"#,
            ns::A
        );
        let el = kheru_ooxml::xml::parse(xml.as_bytes(), &Default::default()).unwrap();
        let (parts, room) = parts(&el, 100.0, 40.0);
        assert_eq!(room, Some((25.0, 0.0, 75.0, 20.0)));
        assert_eq!(
            parts[0].outline.0,
            [Step::Move(25.0, 30.0), Step::Line(100.0, 0.0), Step::Close]
        );
    }
}
