//! Ink: lines drawn by hand, as InkML keeps them. They become an SVG, which
//! is drawn as any other.

use std::collections::HashMap;
use std::fmt::Write;

use kheru_ooxml::xml::Element;

/// The name of the parts of InkML.
const NS: &str = "http://www.w3.org/2003/InkML";
/// The most points of all lines together.
const MAX_POINTS: usize = 500_000;
/// The most of them in lines whose width changes, which take more room.
const MAX_SWELLING: usize = 60_000;

/// Whether the bytes of a part begin as ink does.
pub fn is_one(data: &[u8]) -> bool {
    let start = &data[..data.len().min(4096)];
    start.windows(NS.len()).any(|w| w == NS.as_bytes())
}

/// How a line looks: lengths in centimetres.
#[derive(Debug, Clone, PartialEq)]
struct Brush {
    width: f64,
    height: f64,
    color: String,
    opacity: f64,
    flat: bool,
    marks: bool,
    /// Whether the width does not follow the pressure.
    even: bool,
}

impl Default for Brush {
    fn default() -> Self {
        Self {
            width: 0.05,
            height: 0.05,
            color: "#000000".into(),
            opacity: 1.0,
            flat: false,
            marks: false,
            even: false,
        }
    }
}

fn centimetres(value: f64, unit: Option<&str>) -> f64 {
    value
        * match unit {
            Some("mm") => 0.1,
            Some("m") => 100.0,
            Some("in") => 2.54,
            Some("pt") => 2.54 / 72.0,
            Some("himetric") => 0.001,
            _ => 1.0,
        }
}

/// A side of the tip of a pen. None is wider than a metre.
fn side(value: Option<f64>, unit: Option<&str>) -> f64 {
    centimetres(value.unwrap_or(0.05), unit).abs().min(100.0)
}

fn brush(e: &Element) -> Brush {
    let mut b = Brush::default();
    for p in e.elements().filter(|p| p.local() == "brushProperty") {
        let value = p.attr("value").unwrap_or_default();
        let number = value.parse::<f64>().ok().filter(|v| v.is_finite());
        match p.attr("name") {
            Some("width") => b.width = side(number, p.attr("units")),
            Some("height") => b.height = side(number, p.attr("units")),
            Some("color")
                if value.len() == 7
                    && value.starts_with('#')
                    && value[1..].chars().all(|c| c.is_ascii_hexdigit()) =>
            {
                b.color = value.to_owned();
            }
            // From 0, which hides all, to 255.
            Some("transparency") => {
                b.opacity = 1.0 - number.unwrap_or(0.0).clamp(0.0, 255.0) / 255.0;
            }
            Some("tip") => b.flat = value == "rectangle",
            Some("ignorePressure") => b.even = !matches!(value, "0" | "false"),
            Some("rasterOp") => b.marks = value == "maskPen",
            _ => {}
        }
    }
    b
}

/// A point of a line and how hard the pen was pressed there, from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Dot {
    x: f64,
    y: f64,
    press: Option<f64>,
}

/// The points of a line. A number may stand for itself, for the way from the
/// point before or for how that way changes; a sign before it says so, for
/// all that follow in its column.
fn points(text: &str, columns: (usize, usize, usize), most: usize) -> Vec<Dot> {
    let mut how: Vec<u8> = Vec::new();
    let mut at: Vec<(f64, f64)> = Vec::new();
    let mut out: Vec<Dot> = Vec::new();
    for one in text.split(',').take(most) {
        let bytes = one.as_bytes();
        let (mut i, mut column) = (0, 0);
        let mut values = Vec::new();
        while i < bytes.len() && column < 16 {
            if how.len() <= column {
                how.push(b'!');
                at.push((0.0, 0.0));
            }
            match bytes[i] {
                c @ (b'\'' | b'"' | b'!') => {
                    how[column] = c;
                    i += 1;
                }
                b'-' | b'0'..=b'9' | b'.' | b'#' => {
                    let start = i;
                    i += 1;
                    while i < bytes.len() && matches!(bytes[i], b'0'..=b'9' | b'.') {
                        i += 1;
                    }
                    values.push(one[start..i].parse::<f64>().unwrap_or(0.0));
                    column += 1;
                }
                // The same as before.
                b'*' => {
                    values.push(if how[column] == b'!' {
                        at[column].0
                    } else {
                        at[column].1
                    });
                    i += 1;
                    column += 1;
                }
                _ => i += 1,
            }
        }
        for (k, v) in values.iter().enumerate() {
            let (old, way) = at[k];
            at[k] = match how[k] {
                b'\'' => (old + v, *v),
                b'"' => (old + way + v, way + v),
                _ => (*v, v - old),
            };
        }
        if values.len() > columns.0.max(columns.1) {
            let p = (at[columns.0].0, at[columns.1].0);
            if p.0.abs() < 1.0e9 && p.1.abs() < 1.0e9 {
                let press = values
                    .get(columns.2)
                    .map(|_| (at[columns.2].0 / 32_767.0).clamp(0.0, 1.0));
                out.push(Dot {
                    x: p.0,
                    y: p.1,
                    press,
                });
            }
        }
    }
    out
}

/// What the numbers of the lines mean.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Scale {
    /// Those of the places and of the pressure.
    columns: (usize, usize, usize),
    /// Centimetres for one.
    per: (f64, f64),
}

impl Default for Scale {
    fn default() -> Self {
        Self {
            columns: (0, 1, 2),
            per: (0.001, 0.001),
        }
    }
}

fn scale(e: &Element) -> Scale {
    let mut out = Scale::default();
    let mut k = 0;
    e.walk(&mut |e| match e.local() {
        "channel" => {
            match e.attr("name") {
                Some("X") => out.columns.0 = k,
                Some("Y") => out.columns.1 = k,
                Some("F") => out.columns.2 = k,
                _ => {}
            }
            k += 1;
        }
        "channelProperty" if e.attr("name") == Some("resolution") => {
            let per = e.attr("value").and_then(|v| v.parse::<f64>().ok());
            let per = per.filter(|v| v.is_finite() && *v > 0.0);
            let unit = e.attr("units").and_then(|u| u.strip_prefix("1/"));
            if let Some(per) = per.map(|v| centimetres(1.0 / v, unit).clamp(1.0e-9, 1.0e3)) {
                match e.attr("channel") {
                    Some("X") => out.per.0 = per,
                    Some("Y") => out.per.1 = per,
                    _ => {}
                }
            }
        }
        _ => {}
    });
    out
}

/// Ink as it was read. Lengths are thousandths of a centimetre.
#[derive(Debug, PartialEq)]
pub struct Ink {
    /// Its lines, in the writing of SVG; its box is that of the ink.
    pub svg: String,
    /// How wide and high the box around the points is.
    pub size: (f64, f64),
    /// How far the lines reach beyond it.
    pub edge: f64,
    /// Whether there were too many points for all to be read.
    pub cut: bool,
}

/// The smallest figure without dents around some points, always the same way
/// around.
fn hull(mut p: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    p.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let half = |list: &mut dyn Iterator<Item = (f64, f64)>| {
        let mut out: Vec<(f64, f64)> = Vec::new();
        for c in list {
            while let [.., a, b] = out[..] {
                if (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0) > 0.0 {
                    break;
                }
                out.pop();
            }
            out.push(c);
        }
        out.pop();
        out
    };
    let mut out = half(&mut p.iter().copied());
    out.extend(half(&mut p.iter().rev().copied()));
    out
}

/// A line as the tip of the pen leaves it, pressed more or less.
fn swelling(list: &[Dot], b: &Brush, place: impl Fn(&Dot) -> (f64, f64), out: &mut String) {
    let tip = |d: &Dot| -> Vec<(f64, f64)> {
        let by = d.press.map_or(1.0, |p| 0.25 + 1.5 * p) * 500.0;
        let (w, h) = (b.width * by, b.height * by);
        let (x, y) = place(d);
        if b.flat {
            return vec![
                (x - w, y - h),
                (x + w, y - h),
                (x + w, y + h),
                (x - w, y + h),
            ];
        }
        (0..20)
            .map(|i| {
                let (s, c) = (f64::from(i) * std::f64::consts::PI / 10.0).sin_cos();
                (x + c * w, y + s * h)
            })
            .collect()
    };
    let mut before: Option<Vec<(f64, f64)>> = None;
    for d in list {
        let now = tip(d);
        let mut all = now.clone();
        match before.replace(now) {
            Some(b) => all.extend(b),
            None if list.len() > 1 => continue,
            None => {}
        }
        for (i, (x, y)) in hull(all).into_iter().enumerate() {
            let _ = write!(out, "{}{x:.1} {y:.1}", if i == 0 { 'M' } else { 'L' });
        }
        out.push('Z');
    }
}

/// Reads ink.
pub fn read(root: &Element) -> Result<Ink, String> {
    let mut brushes: HashMap<String, Brush> = HashMap::new();
    let mut scales: HashMap<String, Scale> = HashMap::new();
    root.walk(&mut |e| {
        let id = e
            .attrs
            .iter()
            .find(|a| a.name == "xml:id" || a.name == "id")
            .map(|a| a.value.clone());
        match (e.local(), id) {
            ("brush", Some(id)) => {
                brushes.insert(id, brush(e));
            }
            ("context", Some(id)) => {
                scales.insert(id, scale(e));
            }
            _ => {}
        }
    });
    let usual = (Brush::default(), Scale::default());
    let only = scales
        .values()
        .next()
        .copied()
        .filter(|_| scales.len() == 1);
    let (mut left, mut swelling_left) = (MAX_POINTS, MAX_SWELLING);
    let mut body = String::new();
    let mut reach: Option<[f64; 4]> = None;
    let mut edge: f64 = 0.0;
    root.walk(&mut |e| {
        if e.local() != "trace" {
            return;
        }
        let named = |n: &str| e.attr(n).and_then(|v| v.split('#').next_back());
        let b = named("brushRef")
            .and_then(|id| brushes.get(id))
            .unwrap_or(&usual.0);
        let s = named("contextRef")
            .and_then(|id| scales.get(id).copied())
            .or(only)
            .unwrap_or(usual.1);
        let mut list = points(&e.text(), s.columns, left);
        left = left.saturating_sub(list.len());
        let Some(first) = list.first().copied() else {
            return;
        };
        if b.even {
            for d in &mut list {
                d.press = None;
            }
        }
        let at = |p: &Dot| {
            let far = |v: f64| (v * 1000.0).clamp(-1.0e8, 1.0e8);
            (far(p.x * s.per.0), far(p.y * s.per.1))
        };
        let wide = (b.width.max(b.height) * 1000.0).clamp(1.0, 1.0e5);
        let by = |d: &Dot| d.press.map_or(1.0, |p| 0.25 + 1.5 * p);
        let most = list.iter().map(by).fold(0.0, f64::max);
        edge = edge.max(wide * most / 2.0);
        for p in &list {
            let (x, y) = at(p);
            let [l, t, r, d] = reach.unwrap_or([x, y, x, y]);
            reach = Some([l.min(x), t.min(y), r.max(x), d.max(y)]);
        }
        let opacity = if b.marks { b.opacity.min(0.5) } else { b.opacity };
        let changes = list.iter().any(|d| d.press != first.press);
        let round = !b.flat && (b.width - b.height).abs() < 1.0e-6;
        if (changes || !round) && list.len() <= swelling_left {
            swelling_left -= list.len();
            let _ = write!(body, "<path fill=\"{}\" fill-opacity=\"{opacity:.3}\" d=\"", b.color);
            swelling(&list, b, at, &mut body);
        } else {
            let _ = write!(
                body,
                "<path fill=\"none\" stroke=\"{}\" stroke-opacity=\"{opacity:.3}\" stroke-width=\"{:.1}\" stroke-linejoin=\"round\" stroke-linecap=\"round\" d=\"M",
                b.color,
                wide * by(&first),
            );
            // A dot is a line that goes nowhere.
            let again = (list.len() == 1).then_some(&first);
            for (i, p) in list.iter().chain(again).enumerate() {
                let (x, y) = at(p);
                let _ = write!(body, "{}{x:.1} {y:.1}", if i == 0 { "" } else { "L" });
            }
        }
        body.push_str("\"/>");
    });
    let [l, t, r, b] = reach.ok_or("there is no ink")?;
    let (w, h) = (r - l + 2.0 * edge, b - t + 2.0 * edge);
    let pt = |v: f64| (v / 1000.0 / 2.54 * 72.0).clamp(1.0, 20_000.0);
    Ok(Ink {
        svg: format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{:.1} {:.1} {w:.1} {h:.1}\" width=\"{:.2}pt\" height=\"{:.2}pt\" preserveAspectRatio=\"none\">{body}</svg>",
            l - edge,
            t - edge,
            pt(w),
            pt(h)
        ),
        size: (r - l, b - t),
        edge,
        cut: left == 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_are_places_ways_and_changes_of_ways() {
        let of = |t: &str| -> Vec<(f64, f64)> {
            points(t, (0, 1, 2), 99)
                .iter()
                .map(|d| (d.x, d.y))
                .collect()
        };
        assert_eq!(of("1 2,3 4"), [(1.0, 2.0), (3.0, 4.0)]);
        assert_eq!(
            of("10 20 0,'1'2'0,1-2 0"),
            [(10.0, 20.0), (11.0, 22.0), (12.0, 20.0)]
        );
        assert_eq!(
            of("0 0,'5'0,\"1\"0,1 0"),
            [(0.0, 0.0), (5.0, 0.0), (11.0, 0.0), (18.0, 0.0)]
        );
        assert_eq!(of("x,,-,1"), []);
    }

    #[test]
    fn ink_becomes_lines() {
        let xml = r##"<i:ink xmlns:i="http://www.w3.org/2003/InkML"><i:definitions><i:brush xml:id="b"><i:brushProperty name="width" value="0.1" units="cm"/><i:brushProperty name="height" value="0.1" units="cm"/><i:brushProperty name="color" value="#FF0000"/></i:brush><i:brush xml:id="c"><i:brushProperty name="color" value="&quot;/>"/></i:brush></i:definitions><i:trace brushRef="#b">0 0,1000 500</i:trace><i:trace brushRef="#c">5 5</i:trace><i:trace brushRef="#b">0 0 0,900 0 32767</i:trace></i:ink>"##;
        let root = kheru_ooxml::xml::parse(xml.as_bytes(), &Default::default()).unwrap();
        let ink = read(&root).unwrap();
        // Pressed hardest, the line is 1.75 times as wide.
        assert_eq!((ink.size, ink.edge), ((1000.0, 500.0), 87.5));
        assert!(ink.svg.contains("stroke=\"#FF0000\"") && ink.svg.contains("stroke=\"#000000\""));
        assert!(ink.svg.contains("fill=\"#FF0000\""));
    }

    #[test]
    fn a_hull_goes_always_the_same_way() {
        let square = vec![(0.0, 0.0), (4.0, 4.0), (4.0, 0.0), (1.0, 1.0), (0.0, 4.0)];
        assert_eq!(
            hull(square),
            [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)]
        );
        assert!(hull(vec![(1.0, 1.0); 5]).len() <= 2);
    }
}
