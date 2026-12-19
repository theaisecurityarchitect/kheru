//! Formulas in a text and as elements of their own.

use std::sync::Arc;

use serde_json::{Map, Value, json};

use kheru_ooxml::color::Color;
use kheru_ooxml::drawing::Geometry;

use crate::decode::{Cx, Decode, Defs, object};
use crate::layout::Builder;
use crate::math::{self, Formula};
use crate::model::{Align, Fit, Place, TextStyle, VAlign};
use crate::scene::{Rect, Shape, ShapeKind, TextShape};
use crate::text::{CharStyle, Marker, Para, Run, RunKind, Text, measure, natural_width};

/// The size a formula has at most among other content.
const LARGEST: f64 = 28.0;
/// The size it has at most where it has much room to itself.
const ALONE: f64 = 40.0;
/// The size of its number.
const NUMBER: f64 = 18.0;
/// What is said of a formula such as "{}".
const BLANK: &str = "the formula shows nothing";
/// The size it is made smaller to.
const SMALLEST: f64 = 12.0;

object! {
    /// A formula in a line of text.
    pub struct MathEl {
        /// The formula in the notation of LaTeX, such as "\\frac{a}{b}".
        pub tex: String,
        /// What is shown instead where only plain text is possible, such as
        /// in speaker notes. By default the formula in plain characters.
        pub alt: Option<String>,
    }
    flatten(style: TextStyle)
    required(tex)
}

object! {
    /// A formula on a line of its own.
    pub struct EquationEl {
        /// The formula in the notation of LaTeX. "&" aligns several lines,
        /// "\\\\" ends a line.
        pub tex: String,
        /// The formula in words, for those who cannot see it. By default it
        /// is written in plain characters.
        pub alt: Option<String>,
        /// The number at the right end of the line. In "(1)" the 1 is
        /// counted through the presentation; another number, as in "(7)",
        /// stays as it is. "none" is no number.
        pub numbering: Option<String>,
        /// A name for a `ref` in a text to lead to. A formula with one has a
        /// number, "(1)" unless `numbering` says otherwise.
        pub label: Option<String>,
    }
    flatten(place: Place, style: TextStyle)
    required(tex)
}

/// An element with its formula, read.
#[derive(Debug, Clone, PartialEq)]
pub struct Read<T>(pub T, pub Arc<Formula>);

fn formula(
    tex: &str,
    m: &Map<String, Value>,
    cx: &mut Cx,
    then: fn(Formula) -> Formula,
) -> Option<Arc<Formula>> {
    // A formula that is missing or no text was reported already.
    if !m.get("tex").is_some_and(Value::is_string) {
        return None;
    }
    if tex.trim().is_empty() {
        cx.key("tex", |cx| cx.error("there is no formula", None));
        return None;
    }
    match math::parse(tex) {
        Ok(f) if f.is_blank() => {
            cx.key("tex", |cx| cx.error(BLANK, None));
            None
        }
        Ok(f) => Some(Arc::new(then(f))),
        Err((message, hint)) => {
            cx.key("tex", |cx| cx.error(message, hint));
            None
        }
    }
}

impl Read<MathEl> {
    pub(crate) fn decode(m: &Map<String, Value>, cx: &mut Cx) -> Option<Self> {
        let e: MathEl = crate::decode::decode_map(m, cx, &["type"]);
        let f = formula(&e.tex, m, cx, |f| f)?;
        Some(Self(e, f))
    }

    /// The formula where only plain text is possible.
    pub fn words(&self) -> &str {
        said(self.0.alt.as_deref(), &self.1)
    }
}

impl Read<EquationEl> {
    pub(crate) fn decode(m: &Map<String, Value>, cx: &mut Cx) -> Option<Self> {
        let e: EquationEl = crate::decode::decode_map(m, cx, &["type"]);
        let f = formula(&e.tex, m, cx, Formula::displayed)?;
        Some(Self(e, f))
    }
}

fn said<'a>(alt: Option<&'a str>, f: &'a Formula) -> &'a str {
    alt.filter(|a| !a.trim().is_empty()).unwrap_or(&f.words)
}

/// A formula as the body of a slide: its text, or the whole element.
#[derive(Debug, Clone, PartialEq)]
pub struct EquationShort(
    pub Read<EquationEl>,
    /// Whether it was given as a text alone.
    pub bool,
);

impl Decode for EquationShort {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::String(tex) => match math::parse(tex) {
                Ok(f) if f.is_blank() => {
                    let said = if tex.trim().is_empty() {
                        "there is no formula"
                    } else {
                        BLANK
                    };
                    cx.error(said, None);
                    None
                }
                Ok(f) => Some(Self(
                    Read(
                        EquationEl {
                            tex: tex.clone(),
                            ..EquationEl::default()
                        },
                        Arc::new(f.displayed()),
                    ),
                    true,
                )),
                Err((message, hint)) => {
                    cx.error(message, hint);
                    None
                }
            },
            Value::Object(m) => Read::<EquationEl>::decode(m, cx).map(|e| Self(e, false)),
            _ => {
                cx.expected("a formula in the notation of LaTeX, or an object", v);
                None
            }
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        json!({ "anyOf": [{ "type": "string" }, EquationEl::schema(defs)] })
    }
}

impl Builder<'_> {
    /// Says what of a formula PowerPoint has no way to show.
    pub(crate) fn formula_losses(&mut self, f: &Formula, path: &str) {
        for what in math::lost(f) {
            self.warn(
                path,
                format!("PowerPoint formulas do not have: {what}"),
                Some("use a table, or shapes, if that matters"),
            );
        }
    }

    /// The number of a formula as a text, and how wide it is.
    fn equation_number(&self, e: &Read<EquationEl>) -> Option<(Text, f64)> {
        let number = e.0.numbering.as_deref()?.trim();
        if number.is_empty() || number.eq_ignore_ascii_case("none") {
            return None;
        }
        let size = e.0.style.size.map_or(f64::INFINITY, |s| s.0.max(1.0));
        let mut text = self.equation_text(e, size.min(NUMBER * self.scale()));
        let para = &mut text.paras[0];
        para.style.align = Align::Right;
        para.runs[0].kind = RunKind::Text;
        number.clone_into(&mut para.runs[0].text);
        let wide = natural_width(&text, &self.fonts) * 1.05 + 2.0;
        Some((text, wide))
    }

    /// The part of a frame a formula has beside its number. It stays in the
    /// middle of the whole if it is short enough.
    fn equation_room(&self, e: &Read<EquationEl>, frame: Rect) -> Rect {
        let Some((_, wide)) = self.equation_number(e) else {
            return frame;
        };
        let side = (wide + 12.0 * self.scale()).min(frame.w / 2.0);
        let beside = Rect {
            w: frame.w - side,
            ..frame
        };
        let size = self.equation_size(e, beside.w, Some(frame.h));
        let long = e.1.pieces.iter().sum::<f64>() * size * 1.08;
        let middle = e.0.style.align.is_none_or(|a| a == Align::Center);
        if middle && long <= frame.w - 2.0 * side {
            return Rect {
                x: frame.x + side,
                w: frame.w - 2.0 * side,
                ..frame
            };
        }
        beside
    }

    fn equation_text(&self, e: &Read<EquationEl>, size: f64) -> Text {
        let level = self.design.other.clone();
        let mut chars = level.chars.clone();
        chars.size = size;
        let mut para = level.para.clone();
        para.align = Align::Center;
        para.marker = Marker::None;
        (para.margin, para.indent) = (0.0, 0.0);
        (para.before, para.after) = (0.0, 0.0);
        Text {
            paras: vec![Para {
                level: 0,
                depth: 0,
                style: para,
                runs: vec![Run {
                    kind: RunKind::Math(e.1.clone()),
                    text: said(e.0.alt.as_deref(), &e.1).to_owned(),
                    style: chars,
                    link: None,
                }],
                base: level,
            }],
            insets: [0.0; 4],
            anchor: VAlign::Middle,
            fit: Fit::Report,
            ..Text::empty()
        }
    }

    /// The size in which a formula fits a room.
    fn equation_size(&self, e: &Read<EquationEl>, width: f64, height: Option<f64>) -> f64 {
        if let Some(s) = e.0.style.size {
            return s.0.clamp(1.0, 400.0);
        }
        let s = self.scale();
        let most = if height.is_some_and(|h| h >= 200.0 * s) {
            ALONE
        } else {
            LARGEST
        } * s;
        // A line that is too long breaks, so a little is kept free.
        let wide = e.1.pieces.iter().sum::<f64>() * 1.08;
        let high = e.1.reach.0 + e.1.reach.1;
        let size = most
            .min(width / wide.max(0.1))
            .min(height.map_or(most, |h| h / high.max(0.1)));
        ((size * 2.0 + 1e-6).floor() / 2.0).max(SMALLEST * s)
    }

    /// The height a formula takes in a column: as it would like, and at
    /// least.
    pub(crate) fn equation_height(&self, e: &Read<EquationEl>, width: f64) -> (f64, f64) {
        let width = self.equation_room(e, Rect::new(0.0, 0.0, width, 1.0e4)).w;
        let size = self.equation_size(e, width, None);
        let high = |size| measure(&self.equation_text(e, size), width, &self.fonts).height;
        let least = if e.0.style.size.is_some() {
            size
        } else {
            size.min(SMALLEST * self.scale())
        };
        let air = 8.0 * self.scale();
        (high(size) + air, high(least))
    }

    /// A formula in a box of its own.
    pub(crate) fn equation(
        &mut self,
        e: &Read<EquationEl>,
        whole: Rect,
        ink: Color,
        path: &str,
        out: &mut Vec<Shape>,
    ) {
        let number = self.equation_number(e);
        if !self.count_added(if number.is_some() { 3 } else { 1 }, e.1.parts(), path) {
            return;
        }
        if number.as_ref().is_some_and(|n| n.1 > whole.w / 3.0) {
            self.error(
                &format!("{path}/numbering"),
                "the number of a formula takes at most a third of its width",
                Some("a short one, such as \"(1)\""),
            );
            return;
        }
        let frame = self.equation_room(e, whole);
        self.formula_losses(&e.1, path);
        let size = self.equation_size(e, frame.w, Some(frame.h));
        let mut text = self.equation_text(e, size);
        let para = &mut text.paras[0];
        let style = &mut para.runs[0].style;
        style.color = ink;
        style.lang.clone_from(&self.lang);
        self.apply(
            &mut para.runs[0].style,
            &TextStyle {
                size: None,
                ..e.0.style.clone()
            },
            path,
        );
        self.apply_para(&mut para.style, &e.0.style);
        let wide = e.1.pieces.iter().sum::<f64>() * size;
        let high = (e.1.reach.0 + e.1.reach.1) * size;
        if wide > frame.w * 1.05 || high > frame.h * 1.05 {
            self.warn(
                path,
                format!(
                    "the formula needs about {wide:.0} by {high:.0} points but has {:.0} by {:.0}",
                    frame.w, frame.h
                ),
                Some("give it more room, or divide it over several lines with \\\\"),
            );
        }
        let boxed = |name: &str, frame: Rect, text: Text| {
            let kind = ShapeKind::Text(Box::new(TextShape {
                text,
                ph: None,
                inherit_frame: false,
                geometry: Geometry::rect(),
                fill: None,
                line: None,
                effects: None,
            }));
            let mut shape = Shape::new(name, frame, kind);
            shape.path = path.to_owned();
            shape
        };
        let style = text.paras[0].runs[0].style.clone();
        let mut shape = boxed("Formula", frame, text);
        let alt = said(e.0.alt.as_deref(), &e.1);
        shape.alt = self.described(Some(alt), path);
        if let Some((mut text, wide)) = number {
            let run = &mut text.paras[0].runs[0];
            run.style = CharStyle {
                size: run.style.size,
                ..style
            };
            let at = Rect {
                x: whole.x + whole.w - wide,
                w: wide,
                ..whole
            };
            // One thing, so that it moves and appears together.
            let parts = vec![shape, boxed("Number", at, text)];
            shape = Shape::new("Formula with number", whole, ShapeKind::Group(parts));
            shape.path = path.to_owned();
        }
        Self::finish_place(&mut shape, &e.0.place);
        out.push(shape);
    }
}
