//! The model: what a presentation written in JSON may contain.
//!
//! Words that mean the same as in Medu, the sibling project for typeset
//! documents, are spelled the same: `type`, `text`, `content`, `items`,
//! `size`, `weight`, `italic`, `color`, `fill`, `stroke`, `align`, `list`,
//! `enum`, `strong`, `emph`, `link` with `to`, and so on.

use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

use crate::code::{CodeEl, CodeShort};
use crate::curve::{CurvePath, RelPoint};
use crate::decode::{Cx, Decode, Defs, Object, decode_map, object, object_body, suggest, words};
use crate::diagram::{DiagramShort, DiagramSource};
use crate::equation::{EquationEl, EquationShort, MathEl, Read};
use crate::motion::{Animate, EffectSpec, Transition};
use crate::refs::RefEl;
use crate::values::{
    ChartFinish, Dim, Factor, FillSpec, Finish, GlowSpec, Length, OneOrMany, Paint, ReflectionSpec,
    ShadowSpec, StrokeSpec, Weight,
};

words! {
    /// Horizontal alignment.
    pub enum Align { Left = "left", Center = "center", Right = "right", Justify = "justify" }
}

words! {
    /// Vertical alignment.
    pub enum VAlign { Top = "top", Middle = "middle", Bottom = "bottom" }
}

words! {
    /// A change of letter case.
    pub enum Case { None = "none", Upper = "upper" }
}

words! {
    /// The base direction of text.
    pub enum Dir { Ltr = "ltr", Rtl = "rtl" }
}

object! {
    /// Properties of text. Set on an element they apply to all text inside it.
    pub struct TextStyle {
        /// The font family. "heading" and "body" name the fonts of the theme.
        pub font: Option<String>,
        /// The font size.
        pub size: Option<Length>,
        /// The font weight.
        pub weight: Option<Weight>,
        /// Whether the text is italic.
        pub italic: Option<bool>,
        /// The text colour.
        pub color: Option<Paint>,
        /// A line under the text.
        pub underline: Option<bool>,
        /// A line through the text.
        pub strike: Option<bool>,
        /// A background colour behind the text.
        pub highlight: Option<Paint>,
        /// Extra space between characters.
        pub tracking: Option<Length>,
        /// A change of letter case.
        pub case: Option<Case>,
        /// Whether lowercase letters are set as small capitals.
        pub smallcaps: Option<bool>,
        /// The language as a code such as "en" or "de-DE". It selects the spelling check.
        pub lang: Option<String>,
        /// The alignment of the text.
        pub align: Option<Align>,
        /// The space between lines as a factor of the usual: 1 is single spacing.
        pub leading: Option<Factor>,
        /// The base direction of text.
        pub dir: Option<Dir>,
    }
}

impl TextStyle {
    /// The names of what is set.
    pub(crate) fn given(&self) -> Vec<&'static str> {
        [
            ("font", self.font.is_some()),
            ("size", self.size.is_some()),
            ("weight", self.weight.is_some()),
            ("italic", self.italic.is_some()),
            ("color", self.color.is_some()),
            ("underline", self.underline.is_some()),
            ("strike", self.strike.is_some()),
            ("highlight", self.highlight.is_some()),
            ("tracking", self.tracking.is_some()),
            ("case", self.case.is_some()),
            ("smallcaps", self.smallcaps.is_some()),
            ("lang", self.lang.is_some()),
            ("align", self.align.is_some()),
            ("leading", self.leading.is_some()),
            ("dir", self.dir.is_some()),
        ]
        .into_iter()
        .filter_map(|(name, set)| set.then_some(name))
        .collect()
    }

    /// This style with `over` on top: what `over` sets wins.
    pub fn merged(&self, over: &Self) -> Self {
        Self {
            font: over.font.clone().or_else(|| self.font.clone()),
            size: over.size.or(self.size),
            weight: over.weight.or(self.weight),
            italic: over.italic.or(self.italic),
            color: over.color.or(self.color),
            underline: over.underline.or(self.underline),
            strike: over.strike.or(self.strike),
            highlight: over.highlight.or(self.highlight),
            tracking: over.tracking.or(self.tracking),
            case: over.case.or(self.case),
            smallcaps: over.smallcaps.or(self.smallcaps),
            lang: over.lang.clone().or_else(|| self.lang.clone()),
            align: over.align.or(self.align),
            leading: over.leading.or(self.leading),
            dir: over.dir.or(self.dir),
        }
    }
}

/// The element names of styled runs of text.
pub const SPAN_KINDS: &[&str] = &[
    "span",
    "strong",
    "emph",
    "underline",
    "strike",
    "highlight",
    "sub",
    "super",
    "code",
];

/// The element names that may stand inside a line of text.
pub const INLINE_KINDS: &[&str] = &[
    "span",
    "strong",
    "emph",
    "underline",
    "strike",
    "highlight",
    "sub",
    "super",
    "code",
    "math",
    "link",
    "ref",
    "icon",
    "linebreak",
    "slide_number",
];

/// A piece of a line of text.
#[derive(Debug, Clone, PartialEq)]
pub enum Span {
    /// Plain text.
    Text(String),
    /// Text with its own style.
    Styled(Box<Styled>),
    /// A link.
    Link(Box<Link>),
    /// A formula.
    Math(Box<Read<MathEl>>),
    /// An icon.
    Icon(Box<IconInText>),
    /// A forced line break.
    Break,
    /// The number of the slide.
    SlideNumber,
}

/// A line of text made of runs.
///
/// In JSON: a string, an element such as `{"type": "strong", "text": "..."}`,
/// or an array of these.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Inline(pub Vec<Span>);

impl Inline {
    /// Plain text.
    pub fn plain(text: &str) -> Self {
        Self(vec![Span::Text(text.to_owned())])
    }

    /// Whether there is no text at all.
    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|s| match s {
            Span::Text(t) => t.is_empty(),
            Span::Styled(s) => s.text.is_empty(),
            Span::Link(l) => l.text.is_empty() && l.to.is_empty(),
            Span::Math(_) | Span::Icon(_) => false,
            Span::Break => true,
            Span::SlideNumber => false,
        })
    }

    /// The text without any styling.
    pub fn to_plain(&self) -> String {
        let mut out = String::new();
        self.push_plain(&mut out);
        out
    }

    fn push_plain(&self, out: &mut String) {
        for s in &self.0 {
            match s {
                Span::Text(t) => out.push_str(t),
                Span::Styled(s) => s.text.push_plain(out),
                Span::Link(l) => {
                    if l.text.is_empty() {
                        out.push_str(&l.to);
                    } else {
                        l.text.push_plain(out);
                    }
                }
                Span::Math(m) => out.push_str(m.words()),
                Span::Icon(_) => {}
                Span::Break => out.push(' '),
                Span::SlideNumber => out.push('#'),
            }
        }
    }
}

object! {
    /// A run of text with its own style. The element names strong, emph,
    /// underline, strike, highlight, sub, super and code are spans with a
    /// preset style.
    pub struct Styled {
        /// The text.
        pub text: Inline,
        /// Set by the element name.
        pub kind: String,
    }
    flatten(style: TextStyle)
}

object! {
    /// A link to a web address or to another slide.
    pub struct Link {
        /// The target: a web or mail address, or a slide: "#3" for the third
        /// slide, "#next", "#previous", "#first" or "#last".
        pub to: String,
        /// The text shown. The target itself by default.
        pub text: Inline,
        /// Text shown while the pointer rests on the link.
        pub tooltip: Option<String>,
    }
    flatten(style: TextStyle)
    required(to)
}

fn decode_inline_into(v: &Value, cx: &mut Cx, out: &mut Vec<Span>) {
    match v {
        Value::String(s) => out.push(Span::Text(s.clone())),
        Value::Number(n) => out.push(Span::Text(n.to_string())),
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                if cx.is_full() {
                    break;
                }
                cx.index(i, |cx| decode_inline_into(item, cx, out));
            }
        }
        Value::Object(m) => {
            let Some(tag) = tag_of(m, cx, INLINE_KINDS) else {
                return;
            };
            let span = cx.nested(|cx| {
                Some(match tag {
                    "linebreak" => {
                        only_type(m, cx);
                        Span::Break
                    }
                    "slide_number" => {
                        only_type(m, cx);
                        Span::SlideNumber
                    }
                    "math" => Span::Math(Box::new(Read::<MathEl>::decode(m, cx)?)),
                    "icon" => Span::Icon(Box::new(icon_in_text(m, cx))),
                    "ref" => crate::refs::decode(m, cx)?,
                    "link" => Span::Link(Box::new(decode_map(m, cx, &["type"]))),
                    kind => {
                        let mut s: Styled = decode_map(m, cx, &["type", "kind"]);
                        s.kind = kind.to_owned();
                        Span::Styled(Box::new(s))
                    }
                })
            });
            out.extend(span);
        }
        Value::Null => {}
        Value::Bool(_) => cx.expected("text", v),
    }
}

/// An icon in a line: its name may stand under `name` as well, which is
/// nothing else there.
fn icon_in_text(m: &Map<String, Value>, cx: &mut Cx) -> IconInText {
    match m.get("name") {
        Some(name) if !m.contains_key("icon") => {
            let mut m = m.clone();
            m.insert("icon".into(), name.clone());
            m.remove("name");
            decode_map(&m, cx, &["type"])
        }
        _ => decode_map(m, cx, &["type"]),
    }
}

fn only_type(m: &Map<String, Value>, cx: &mut Cx) {
    for k in m.keys().filter(|k| *k != "type") {
        cx.key(k, |cx| {
            cx.error(format!("\"{k}\" is not a property of this element"), None)
        });
    }
}

/// Reads the `type` of an element and checks it against what is allowed here.
fn tag_of<'a>(m: &'a Map<String, Value>, cx: &mut Cx, allowed: &[&str]) -> Option<&'a str> {
    match m.get("type") {
        Some(Value::String(t)) if allowed.contains(&t.as_str()) => Some(t),
        Some(Value::String(t)) => {
            let known = ELEMENT_KINDS.contains(&t.as_str()) || INLINE_KINDS.contains(&t.as_str());
            cx.key("type", |cx| {
                if known {
                    cx.error(
                        format!("a \"{t}\" element cannot be used here"),
                        suggest(t, allowed),
                    );
                } else {
                    let mut all: Vec<&str> = allowed.to_vec();
                    all.extend(ELEMENT_KINDS.iter().filter(|k| !allowed.contains(k)));
                    let hint = crate::decode::closest(t, all.iter().copied())
                        .map(|c| format!("did you mean \"{c}\"?"))
                        .or_else(|| suggest(t, allowed));
                    cx.error(format!("\"{t}\" is not a type of element"), hint);
                }
            });
            None
        }
        Some(other) => {
            cx.key("type", |cx| {
                cx.expected("the name of an element type", other)
            });
            None
        }
        None => {
            cx.error("the element has no \"type\"", suggest("", allowed));
            None
        }
    }
}

impl Decode for Inline {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        let mut out = Vec::new();
        decode_inline_into(v, cx, &mut out);
        Some(Self(out))
    }
    fn schema(defs: &mut Defs) -> Value {
        defs.named("Inline", |defs| {
            let mut options = vec![json!({ "type": "string" }), json!({ "type": "number" })];
            for kind in SPAN_KINDS {
                options.push(tagged_schema::<Styled>(defs, kind, &["kind"]));
            }
            options.push(tagged_schema::<MathEl>(defs, "math", &[]));
            options.push(tagged_schema::<IconInText>(defs, "icon", &[]));
            options.push(tagged_schema::<Link>(defs, "link", &[]));
            options.push(tagged_schema::<RefEl>(defs, "ref", &[]));
            options.push(json!({ "type": "object", "properties": { "type": { "enum": ["linebreak", "slide_number"] } }, "required": ["type"], "additionalProperties": false }));
            options.push(json!({ "type": "array", "items": { "$ref": "#/$defs/Inline" } }));
            json!({
                "description": "A line of text: a string, a styled run such as {\"type\": \"strong\", \"text\": \"...\"}, a link, or an array of these.",
                "anyOf": options
            })
        })
    }
}

/// The schema of an object type used under a `type` tag.
fn tagged_schema<T: Object>(defs: &mut Defs, tag: &str, hide: &[&str]) -> Value {
    let mut body = object_body::<T>(defs);
    if let Some(Value::Object(props)) = body.get_mut("properties") {
        for h in hide {
            props.remove(*h);
        }
        props.insert("type".into(), json!({ "const": tag }));
    }
    let mut required = vec![json!("type")];
    required.extend(T::REQUIRED.iter().map(|r| json!(r)));
    body.insert("required".into(), Value::Array(required));
    Value::Object(body)
}

object! {
    /// A paragraph of text.
    pub struct Par {
        /// The text.
        pub text: Inline,
    }
    flatten(style: TextStyle)
}

object! {
    /// A heading inside the body of a slide.
    pub struct Heading {
        /// The text of the heading.
        pub text: Inline,
        /// The level, 1 for the top.
        pub level: u8 = 1,
    }
    flatten(style: TextStyle)
}

object! {
    /// A bulleted list.
    pub struct List {
        /// The items. An item may hold further lists.
        pub items: Vec<Content>,
        /// The marker: one character such as "•" or "–", or the name of an
        /// icon such as "check". The theme's by default.
        pub marker: Option<String>,
    }
    flatten(style: TextStyle)
}

words! {
    /// A numbering pattern.
    pub enum Numbering {
        Arabic = "1.",
        ArabicParen = "1)",
        LowerAlpha = "a.",
        LowerAlphaParen = "a)",
        UpperAlpha = "A.",
        LowerRoman = "i.",
        UpperRoman = "I.",
    }
}

impl Numbering {
    /// The name of the scheme in DrawingML.
    pub fn scheme(self) -> &'static str {
        match self {
            Self::Arabic => "arabicPeriod",
            Self::ArabicParen => "arabicParenR",
            Self::LowerAlpha => "alphaLcPeriod",
            Self::LowerAlphaParen => "alphaLcParenR",
            Self::UpperAlpha => "alphaUcPeriod",
            Self::LowerRoman => "romanLcPeriod",
            Self::UpperRoman => "romanUcPeriod",
        }
    }
}

object! {
    /// A numbered list.
    pub struct Enum {
        /// The items. An item may hold further lists.
        pub items: Vec<Content>,
        /// The numbering pattern: "1.", "1)", "a.", "a)", "A.", "i." or "I.".
        pub numbering: Numbering,
        /// The number of the first item.
        pub start: u32 = 1,
    }
    flatten(style: TextStyle)
}

object! {
    /// Where an element sits. Without these the layout decides.
    pub struct Place {
        /// The left edge, from the left edge of the slide.
        pub x: Option<Dim>,
        /// The top edge, from the top of the slide.
        pub y: Option<Dim>,
        /// The width.
        pub width: Option<Dim>,
        /// The height.
        pub height: Option<Dim>,
        /// A place on the grid of the slide's content area, which has 12
        /// columns and 6 rows: [column, row, columns, rows], counting from 1.
        pub area: Option<Vec<u8>>,
        /// Clockwise rotation in degrees.
        pub rotate: Option<f64>,
        /// Mirrors a shape, a drawing, an icon, a picture or a film:
        /// "horizontal" swaps left and right, "vertical" top and bottom.
        /// Text stays readable.
        pub flip: Option<Flip>,
        /// A name for the element, shown in PowerPoint's selection pane.
        pub name: Option<String>,
        /// What the element does when the slide is presented: an effect
        /// such as "fade", an object, or several of them.
        pub animate: Animate,
    }
}

words! {
    /// How an element is mirrored.
    pub enum Flip {
        /// Left and right are swapped.
        Horizontal = "horizontal",
        /// Top and bottom are swapped.
        Vertical = "vertical",
        /// Both are swapped.
        Both = "both",
    }
}

impl Flip {
    /// Whether left and right, and whether top and bottom are swapped.
    pub fn ways(self) -> (bool, bool) {
        (self != Self::Vertical, self != Self::Horizontal)
    }
}

/// Where the handles of a shape stand, in their order: what PowerPoint
/// shows as yellow points. `null` leaves one where it usually stands.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Adjust(pub Vec<Option<f64>>);

impl Decode for Adjust {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        let one = |v: &Value, cx: &mut Cx| match v {
            Value::Null => None,
            v => f64::decode(v, cx),
        };
        match v {
            Value::Array(items) => Some(Self(
                items
                    .iter()
                    .take(64)
                    .enumerate()
                    .map(|(i, item)| cx.index(i, |cx| one(item, cx)))
                    .collect(),
            )),
            Value::Number(_) => Some(Self(vec![one(v, cx)])),
            other => {
                cx.expected("a number or a list of numbers", other);
                None
            }
        }
    }
    fn schema(_: &mut Defs) -> Value {
        json!({ "anyOf": [
            { "type": "number" },
            { "type": "array", "items": { "type": ["number", "null"] }, "maxItems": 8 },
        ] })
    }
}

impl Place {
    /// Whether the element is placed by hand instead of by the layout.
    pub fn is_explicit(&self) -> bool {
        self.area.is_some() || self.x.is_some() || self.y.is_some()
    }
}

words! {
    /// What happens when text does not fit its box.
    pub enum Fit {
        /// The text is made smaller, down to the smallest size allowed.
        Shrink = "shrink",
        /// The text stays as it is; a warning says that it does not fit.
        Report = "report",
        /// The box grows downwards with the text.
        Grow = "grow",
    }
}

object! {
    /// A box of text placed on the slide.
    pub struct TextBox {
        /// What is inside.
        pub content: Content,
        /// The background.
        pub fill: Option<FillSpec>,
        /// The border.
        pub stroke: Option<StrokeSpec>,
        /// How round the corners are.
        pub radius: Option<Length>,
        /// The space between the edge and the text.
        pub inset: Option<Length>,
        /// The vertical position of the text in the box.
        pub valign: Option<VAlign>,
        /// What happens when the text does not fit.
        pub fit: Option<Fit>,
        /// The number of columns the text flows through.
        pub columns: Option<u8>,
    }
    flatten(place: Place, finish: Finish, style: TextStyle)
}

object! {
    /// A preset shape, optionally with text inside.
    pub struct ShapeEl {
        /// The shape: "rect", "rounded", "ellipse", "triangle", "diamond",
        /// "arrow_right", "chevron", "star", "hexagon", "cloud", "callout",
        /// or any preset name of DrawingML such as "flowChartDecision".
        pub shape: String = "rect".to_owned(),
        /// Text inside the shape.
        pub content: Content,
        /// The fill. The theme's first accent colour by default.
        pub fill: Option<FillSpec>,
        /// The outline. None by default.
        pub stroke: Option<StrokeSpec>,
        /// How round the corners of a rounded shape are.
        pub radius: Option<Length>,
        /// Where the handles of the shape stand, such as how far the head
        /// of an arrow reaches: a number for each, in their order. Most
        /// are shares (0.5 is half), some are angles in degrees; null
        /// keeps the usual value.
        pub adjust: Option<Adjust>,
        /// The space between the edge and the text.
        pub inset: Option<Length>,
        /// The vertical position of the text.
        pub valign: Option<VAlign>,
        /// A description for people who cannot see the shape.
        pub alt: Option<String>,
    }
    flatten(place: Place, finish: Finish, style: TextStyle)
}

words! {
    /// The end of a line.
    pub enum Arrow { None = "none", Arrow = "arrow", Triangle = "triangle", Circle = "circle", Diamond = "diamond" }
}

words! {
    /// A side of an element.
    pub enum Side { Auto = "auto", Top = "top", Right = "right", Bottom = "bottom", Left = "left" }
}

words! {
    /// The way a line takes between its ends.
    pub enum Route {
        /// Straight.
        Straight = "straight",
        /// With right angles.
        Elbow = "elbow",
        /// In a curve.
        Curved = "curved",
    }
}

/// An end of a line.
///
/// In JSON: a point `[x, y]`; the name of an element, to which the line
/// then stays attached; or `{"shape": "Name", "side": "right"}`.
#[derive(Debug, Clone, PartialEq)]
pub enum End {
    /// A point of the slide.
    At(Dim, Dim),
    /// The middle of a side of the element of this name.
    Shape(String, Side),
}

impl Default for End {
    fn default() -> Self {
        Self::At(Dim::Pt(0.0), Dim::Pt(0.0))
    }
}

impl Decode for End {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::Array(a) if a.len() == 2 => {
                let x = cx.index(0, |cx| Dim::decode(&a[0], cx));
                let y = cx.index(1, |cx| Dim::decode(&a[1], cx));
                Some(Self::At(x?, y?))
            }
            Value::String(name) if !name.trim().is_empty() => Some(Self::Shape(
                name.trim().chars().take(120).collect(),
                Side::Auto,
            )),
            Value::Object(m) => {
                let mut name = None;
                let mut side = Side::Auto;
                for (key, value) in m {
                    match key.as_str() {
                        "shape" => {
                            name = cx.key("shape", |cx| String::decode(value, cx));
                        }
                        "side" => {
                            side = cx
                                .key("side", |cx| Side::decode(value, cx))
                                .unwrap_or_default();
                        }
                        _ => {
                            let shown: String = key.chars().take(64).collect();
                            cx.error(
                                format!("\"{shown}\" is not known in the end of a line"),
                                crate::decode::suggest(&shown, &["shape", "side"]),
                            );
                        }
                    }
                }
                match name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
                    Some(n) => Some(Self::Shape(n.chars().take(120).collect(), side)),
                    None => {
                        cx.error(
                            "the end of a line names its element with \"shape\"",
                            Some(
                                "for example {\"shape\": \"Start\", \"side\": \"right\"}"
                                    .to_owned(),
                            ),
                        );
                        None
                    }
                }
            }
            _ => {
                cx.error(
                    "the end of a line is a point [x, y] or the name of an element",
                    Some(
                        "for example \"from\": [\"10%\", \"50%\"] or \"from\": \"Start\""
                            .to_owned(),
                    ),
                );
                None
            }
        }
    }

    fn schema(defs: &mut Defs) -> Value {
        let dim = Dim::schema(defs);
        let side = Side::schema(defs);
        defs.named("End", |_| {
            json!({
                "description": "An end of a line: a point [x, y], the name of an element, or an element and one of its sides.",
                "anyOf": [
                    { "type": "array", "items": dim, "minItems": 2, "maxItems": 2 },
                    { "type": "string", "minLength": 1 },
                    { "type": "object", "properties": { "shape": { "type": "string", "minLength": 1 }, "side": side },
                      "required": ["shape"], "additionalProperties": false }
                ]
            })
        })
    }
}

object! {
    /// A line or arrow between two points of the slide or two elements.
    pub struct LineEl {
        /// Where the line starts: [x, y], or the name of an element.
        pub from: End,
        /// Where the line ends: [x, y], or the name of an element.
        pub to: End,
        /// The way the line takes: "straight", "elbow" or "curved".
        pub route: Route,
        /// The colour, width and pattern.
        pub stroke: Option<StrokeSpec>,
        /// What the start looks like.
        pub start: Arrow,
        /// What the end looks like.
        pub end: Arrow,
        /// A shadow: `true` for the one of the theme, or one of its own.
        pub shadow: Option<ShadowSpec>,
        /// A glow around the line.
        pub glow: Option<GlowSpec>,
        /// A reflection below the line: `true`, or how it looks.
        pub reflection: Option<ReflectionSpec>,
        /// A description for people who cannot see the line, if it means
        /// something. Without one the line is decoration.
        pub alt: Option<String>,
        /// A name for the element, shown in PowerPoint's selection pane.
        pub name: Option<String>,
        /// What the line does when the slide is presented.
        pub animate: Animate,
    }
    required(from, to)
}

object! {
    /// An outline of the author's own.
    pub struct CurveEl {
        /// The outline: steps such as {"move": [0, 30]}, {"line": [50, 30]},
        /// {"quad": [50, 0], "control": [25, 0]}, {"cubic": [9, 9], "from":
        /// [3, 0], "to": [6, 9]} and {"close": true}, or a string in the
        /// notation of SVG paths.
        pub path: CurvePath,
        /// The size of the area the outline was drawn in, such as [24, 24]
        /// for an icon. Without it the outline is as large as its points
        /// reach.
        pub view: Option<View>,
        /// Text inside the outline.
        pub content: Content,
        /// The fill. None by default.
        pub fill: Option<FillSpec>,
        /// The line. The colour of the text by default, unless there is a fill.
        pub stroke: Option<StrokeSpec>,
        /// What is filled where the outline crosses itself: "non_zero", so
        /// all of it, by default, or "even_odd".
        pub fill_rule: Option<FillRule>,
        /// The space between the edge and the text.
        pub inset: Option<Length>,
        /// The vertical position of the text.
        pub valign: Option<VAlign>,
        /// A description for people who cannot see the drawing.
        pub alt: Option<String>,
    }
    flatten(place: Place, finish: Finish, style: TextStyle)
    required(path)
}

/// The width and height of the area an outline was drawn in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View(pub f64, pub f64);

impl Decode for View {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        let side = |v: &Value| v.as_f64().filter(|n| (0.01..=1.0e5).contains(n));
        if let Some([w, h]) = v.as_array().map(Vec::as_slice)
            && let (Some(w), Some(h)) = (side(w), side(h))
        {
            return Some(Self(w, h));
        }
        cx.error(
            "\"view\" is the width and height the outline was drawn in, each from 0.01 to 100000",
            Some("for example [24, 24]".to_owned()),
        );
        None
    }
    fn schema(_: &mut Defs) -> Value {
        json!({ "type": "array", "items": { "type": "number", "minimum": 0.01, "maximum": 1.0e5 },
                "minItems": 2, "maxItems": 2 })
    }
}

/// An icon, by its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// One Kheru brings along: its drawing.
    Kheru(&'static str),
    /// One of the document: its place in [`Document::icons`].
    Own(usize),
}

impl Icon {
    /// The icon of a name, one of the document's own first.
    pub fn named<'n>(name: &str, own: impl IntoIterator<Item = &'n str>) -> Option<Self> {
        let key = icon_key(name);
        own.into_iter()
            .position(|n| n == key)
            .map(Self::Own)
            .or_else(|| crate::icons::find(name).map(Self::Kheru))
    }
}

/// Names of icons are the same with `_`, `-` and spaces, in large and small
/// letters.
fn icon_key(name: &str) -> String {
    name.trim().to_lowercase().replace(['-', ' '], "_")
}

words! {
    /// What is filled where an outline goes around something twice.
    pub enum FillRule {
        /// It is filled, unless the outline goes around it once this way and
        /// once the other.
        NonZero = "non_zero",
        /// It is open.
        EvenOdd = "even_odd",
    }
}

object! {
    /// An icon of the author's own, drawn from an outline.
    pub struct OwnIcon {
        /// The outline, as for a `curve`: steps, or a string in the notation
        /// of SVG paths.
        pub path: CurvePath,
        /// The size of the area the outline was drawn in, such as [24, 24].
        /// Without it the icon is as large as its points reach.
        pub view: Option<View>,
        /// Whether the outline is filled, as in most signs of companies.
        /// Otherwise it is drawn with lines.
        pub filled: bool,
        /// What is filled where the outline goes around something twice:
        /// "non_zero" by default, or "even_odd".
        pub fill_rule: Option<FillRule>,
    }
    required(path)
}

/// The icons a document brings along: the name as it is looked for, the name
/// as it was written, and the drawing.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OwnIcons(pub Vec<(String, String, OwnIcon)>);

impl OwnIcons {
    /// The most icons of a document's own.
    const MOST: usize = 500;

    /// The names, in their order, before the rest of the document is read.
    pub fn names(document: &Map<String, Value>) -> Vec<String> {
        match document.get("icons") {
            Some(Value::Object(m)) => m.keys().take(Self::MOST).map(|n| icon_key(n)).collect(),
            _ => Vec::new(),
        }
    }
}

impl Decode for OwnIcons {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        let Value::Object(m) = v else {
            cx.expected("an object with a drawing for each name", v);
            return None;
        };
        if m.len() > Self::MOST {
            cx.error(
                format!("a presentation has at most {} icons of its own", Self::MOST),
                None,
            );
            return None;
        }
        let mut out: Vec<(String, String, OwnIcon)> = Vec::new();
        for (name, drawing) in m {
            let key = icon_key(name);
            cx.key(name, |cx| {
                // One character is a mark of its own in a list.
                if !(2..=60).contains(&key.chars().count()) {
                    cx.error("the name of an icon has 2 to 60 characters", None);
                } else if out.iter().any(|(n, ..)| *n == key) {
                    cx.error("two icons have this name", None);
                }
                let icon = OwnIcon::decode(drawing, cx).unwrap_or_default();
                out.push((key, name.clone(), icon));
            });
        }
        Some(Self(out))
    }
    fn schema(defs: &mut Defs) -> Value {
        json!({ "type": "object", "additionalProperties": OwnIcon::schema(defs) })
    }
}

impl Decode for Icon {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        let Some(name) = v.as_str() else {
            cx.expected("the name of an icon, such as \"chart\"", v);
            return None;
        };
        if let Some(icon) = Self::named(name, cx.icons.iter().map(String::as_str)) {
            return Some(icon);
        }
        let shown: String = name.chars().take(60).collect();
        let own = cx.icons.iter().map(String::as_str);
        let known = crate::icons::names().map(|n| -> &str { n }).chain(own);
        let hint = crate::decode::closest(&shown, known).map_or_else(
            || "the format description lists the names".to_owned(),
            |c| format!("did you mean \"{c}\"?"),
        );
        cx.error(format!("there is no icon \"{shown}\""), Some(hint));
        None
    }
    fn schema(defs: &mut Defs) -> Value {
        defs.named("Icon", |_| {
            json!({
                "description": "One of these, or of the document's own \"icons\".",
                "anyOf": [
                    { "type": "string", "enum": crate::icons::names().collect::<Vec<_>>() },
                    { "type": "string" },
                ]
            })
        })
    }
}

object! {
    /// An icon as high as the letters.
    pub struct IconInText {
        /// Its name.
        pub icon: Option<Icon>,
        /// That of the text by default.
        pub color: Option<Paint>,
        /// What it says, if the text does not.
        pub alt: Option<String>,
    }
    required(icon)
}

object! {
    /// An icon: a small drawing of plain lines that can be recoloured.
    pub struct IconEl {
        /// Which icon.
        pub icon: Option<Icon>,
        /// The colour of the lines. The accent colour by default, or on a
        /// background the colour that is easier to see on it.
        pub color: Option<Paint>,
        /// A round background in this colour.
        pub background: Option<Paint>,
        /// How thick the lines are. A twelfth of the icon's size by default.
        pub thickness: Option<Length>,
        /// Where the icon stands in a wider room: "left" by default.
        pub align: Option<Align>,
        /// A description for people who cannot see the icon, if it means
        /// something the text does not say. Without one it is decoration.
        pub alt: Option<String>,
    }
    flatten(place: Place, finish: Finish)
    required(icon)
}

/// The number of sides of a polygon, 3 to 100.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sides(pub u32);

impl Decode for Sides {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v.as_u64() {
            Some(n @ 3..=100) => Some(Self(n as u32)),
            Some(_) => {
                cx.error("a polygon has 3 to 100 sides", None);
                None
            }
            None => {
                cx.expected("a whole number from 3 to 100", v);
                None
            }
        }
    }
    fn schema(_: &mut Defs) -> Value {
        json!({ "type": "integer", "minimum": 3, "maximum": 100 })
    }
}

object! {
    /// A closed outline with straight sides.
    pub struct PolygonEl {
        /// The corners, three or more, each as [x, y].
        pub points: Vec<RelPoint>,
        /// Instead of points: the number of equal sides, 3 to 100.
        pub sides: Option<Sides>,
        /// Text inside the polygon.
        pub content: Content,
        /// The fill. The theme's first accent colour by default.
        pub fill: Option<FillSpec>,
        /// The outline. None by default.
        pub stroke: Option<StrokeSpec>,
        /// What is filled where the outline crosses itself: "non_zero", so
        /// all of it, by default, or "even_odd".
        pub fill_rule: Option<FillRule>,
        /// The space between the edge and the text.
        pub inset: Option<Length>,
        /// The vertical position of the text.
        pub valign: Option<VAlign>,
        /// A description for people who cannot see the polygon.
        pub alt: Option<String>,
    }
    flatten(place: Place, finish: Finish, style: TextStyle)
}

object! {
    /// Elements that belong together: PowerPoint moves and sizes them as one.
    pub struct GroupEl {
        /// The elements, each with a place of its own on the slide.
        pub elements: Content,
        /// A description of the whole group for people who cannot see it.
        pub alt: Option<String>,
        /// A name for the group, shown in PowerPoint's selection pane.
        pub name: Option<String>,
        /// The left edge the whole group is moved to.
        pub x: Option<Dim>,
        /// The top edge the whole group is moved to.
        pub y: Option<Dim>,
        /// The width the whole group is brought to, with its text, lines and
        /// effects. Without "height" it keeps its proportions.
        pub width: Option<Dim>,
        /// The height the whole group is brought to. With both, shapes are
        /// stretched, but never letters.
        pub height: Option<Dim>,
        /// Clockwise rotation of the whole group around its middle, in
        /// degrees.
        pub rotate: Option<f64>,
        /// Mirrors the whole group. Texts stay readable.
        pub flip: Option<Flip>,
        /// What the group does when the slide is presented. The elements
        /// inside a group cannot be animated by themselves.
        pub animate: Animate,
    }
    flatten(finish: Finish)
    required(elements)
}

words! {
    /// How a picture fills its frame.
    pub enum PictureFit {
        /// The whole picture is shown; the frame may stay partly empty.
        Contain = "contain",
        /// The frame is filled; the picture is cropped at the edges.
        Cover = "cover",
        /// The picture is stretched to the frame.
        Stretch = "stretch",
    }
}

words! {
    /// The outline a picture is cut to.
    pub enum Mask { None = "none", Rounded = "rounded", Circle = "circle" }
}

object! {
    /// A picture. The file is handed over by the caller under a name.
    pub struct Picture {
        /// The name of the picture among the files handed over, or a
        /// `data:` address holding a PNG, JPEG, GIF, BMP or SVG.
        pub src: String,
        /// For an SVG: a PNG or JPEG of your own for programs that cannot show
        /// SVG, named like `src`; without one Kheru draws it.
        pub fallback: Option<String>,
        /// A description for people who cannot see the picture. Give "" for
        /// a picture that is only decoration.
        pub alt: Option<String>,
        /// How the picture fills its frame.
        pub fit: PictureFit,
        /// The outline the picture is cut to.
        pub mask: Mask,
        /// How opaque the picture is, from 0 to 1.
        pub opacity: Option<f64>,
        /// A border.
        pub stroke: Option<StrokeSpec>,
        /// A caption below the picture.
        pub caption: Inline,
    }
    flatten(place: Place, finish: Finish)
    required(src)
}

words! {
    /// What starts a sound or a film.
    pub enum ClipStart {
        /// Somebody clicks on it.
        Press = "press",
        /// The next click, like an effect.
        Click = "click",
        /// The slide, together with the effect before it.
        With = "with",
        /// The slide by itself, once the effects before it are over.
        After = "after",
    }
}

/// Whether a clip plays again and again. Written as "loop", which is a word
/// of its own in Rust.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Again(pub bool);

impl crate::decode::Object for Again {
    const NAME: &'static str = "Again";
    const DOC: &'static str = "Whether a clip plays again and again.";
    const REQUIRED: &'static [&'static str] = &[];

    fn set(&mut self, key: &str, v: &Value, cx: &mut Cx) -> bool {
        if key == "loop" {
            self.0 = bool::decode(v, cx).unwrap_or_default();
        }
        key == "loop"
    }

    fn keys(out: &mut Vec<&'static str>) {
        out.push("loop");
    }

    fn properties(defs: &mut Defs, out: &mut Map<String, Value>) {
        out.insert(
            "loop".to_owned(),
            crate::decode::described(
                bool::schema(defs),
                "Plays from the beginning again until it is stopped or the slide is left.",
            ),
        );
    }
}

object! {
    /// A place in a sound or a film that effects can start at.
    pub struct Bookmark {
        /// Its name, which effects give as "bookmark".
        pub name: String,
        /// The second it stands at, counted from the beginning of the file.
        pub at: f64,
    }
    required(name, at)
}

object! {
    /// How a sound or a film plays.
    pub struct Playing {
        /// What starts it: "press", a click on it, by default.
        pub start: ClipStart,
        /// How loud it is, from 0 to 100. 80 by default.
        pub volume: Option<f64>,
        /// The second at which it begins, such as 2.5.
        pub from: Option<f64>,
        /// The second at which it ends, counted from the beginning of the file.
        pub to: Option<f64>,
        /// How many seconds it takes to fade in.
        pub fade_in: Option<f64>,
        /// How many seconds it takes to fade out.
        pub fade_out: Option<f64>,
        /// Goes back to the beginning when it is over.
        pub rewind: bool,
        /// Places to jump to, and to start effects at.
        pub bookmarks: Vec<Bookmark>,
    }
    flatten(again: Again)
}

object! {
    /// Subtitles of a film in one language.
    pub struct Subtitle {
        /// The name of a WebVTT (`.vtt`) or SubRip (`.srt`) file among the
        /// files handed over, or a `data:` address.
        pub src: String,
        /// The language, such as "de". The one of the presentation if it is
        /// left out.
        pub lang: Option<String>,
    }
    required(src)
}

object! {
    /// A film that plays on the slide. It has a "src" and is stored in the
    /// presentation, or a "web" address it is played from.
    pub struct VideoEl {
        /// The name of an MP4 or MOV file among the files handed over, or a
        /// `data:` address. H.264 with AAC sound plays everywhere.
        pub src: Option<String>,
        /// The address of a film on YouTube, Vimeo or TED, instead of "src".
        pub web: Option<String>,
        /// The picture that is shown until the film plays, named like
        /// `src`. Without one Kheru draws a dark one with a sign to play.
        pub poster: Option<String>,
        /// What the film shows, for people who cannot see it.
        pub alt: Option<String>,
        /// Subtitles, which the viewer turns on and chooses by language.
        pub subtitles: Vec<Subtitle>,
        /// Plays without sound.
        pub muted: bool,
        /// Fills the whole screen while it plays.
        pub full_screen: bool,
        /// How the film fills its frame. "contain" by default.
        pub fit: PictureFit,
        /// The outline the film is cut to.
        pub mask: Mask,
        /// A border.
        pub stroke: Option<StrokeSpec>,
        /// A caption below the film.
        pub caption: Inline,
    }
    flatten(playing: Playing, place: Place, finish: Finish)
}

/// On how many slides a sound goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slides {
    /// This one and all that follow.
    All,
    /// So many, with this one.
    Number(u32),
}

impl Decode for Slides {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match (v.as_str(), v.as_u64()) {
            (Some("all"), _) => Some(Self::All),
            (_, Some(n @ 1..=998)) => Some(Self::Number(n as u32)),
            _ => {
                cx.expected("a number of slides from 1 to 998, or \"all\"", v);
                None
            }
        }
    }
    fn schema(_: &mut Defs) -> Value {
        json!({ "anyOf": [{ "const": "all" }, { "type": "integer", "minimum": 1, "maximum": 998 }] })
    }
}

object! {
    /// A sound. It is stored in the presentation.
    pub struct AudioEl {
        /// The name of an MP3, M4A or WAV file among the files handed over,
        /// or a `data:` address.
        pub src: String,
        /// What is to be heard, for people who cannot hear it or see the
        /// sign.
        pub alt: Option<String>,
        /// On how many slides it goes on, counting this one, or "all".
        pub slides: Option<Slides>,
        /// Shows no loudspeaker. The sound then needs a "start".
        pub hidden: bool,
        /// The colour of the round sign with the loudspeaker. The accent
        /// colour by default.
        pub color: Option<Paint>,
        /// Where the sign stands in a wider room: "left" by default.
        pub align: Option<Align>,
    }
    flatten(playing: Playing, place: Place, finish: Finish)
    required(src)
}

object! {
    /// A cell of a table with its own settings. A cell without settings is
    /// written as its text alone.
    pub struct Cell {
        /// What is inside.
        pub content: Content,
        /// How many columns the cell covers.
        pub colspan: u32 = 1,
        /// How many rows the cell covers.
        pub rowspan: u32 = 1,
        /// The background.
        pub fill: Option<FillSpec>,
        /// The vertical position of the text.
        pub valign: Option<VAlign>,
    }
    flatten(style: TextStyle)
}

/// A cell: its text alone, or `{"type": "cell", ...}` with settings.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CellSpec(pub Cell);

impl Decode for CellSpec {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        if let Value::Object(m) = v
            && m.get("type").and_then(Value::as_str) == Some("cell")
        {
            return cx.nested(|cx| Some(Self(decode_map(m, cx, &["type"]))));
        }
        Content::decode(v, cx).map(|content| {
            Self(Cell {
                content,
                ..Cell::default()
            })
        })
    }
    fn schema(defs: &mut Defs) -> Value {
        let content = Content::schema(defs);
        defs.named("Cell", |defs| {
            json!({
                "description": "A cell: its text alone, or {\"type\": \"cell\", ...} with settings.",
                "anyOf": [content, tagged_schema::<Cell>(defs, "cell", &[])]
            })
        })
    }
}

words! {
    /// The look of a table.
    pub enum TableStyle {
        /// A strong header and thin lines between rows.
        Lines = "lines",
        /// A strong header and rows that alternate in shade.
        Striped = "striped",
        /// Lines around every cell.
        Grid = "grid",
        /// No lines and no shading.
        Plain = "plain",
    }
}

object! {
    /// A table that stays editable in PowerPoint.
    pub struct TableEl {
        /// The columns: their number, or the relative width of each.
        pub columns: OneOrMany<f64>,
        /// Rows at the top that name the columns.
        pub header: Vec<Vec<CellSpec>>,
        /// The rows of the body. Each row is an array of cells.
        pub rows: Vec<Vec<CellSpec>>,
        /// Rows at the bottom, set off like totals.
        pub footer: Vec<Vec<CellSpec>>,
        /// The look.
        pub look: TableStyle,
        /// The alignment of each column, in order. The last one applies to
        /// further columns. Numbers are best aligned right.
        pub column_align: Vec<Align>,
        /// Whether the first column is emphasised.
        pub first_column: bool,
        /// A shadow: `true` for the one of the theme, or one of its own.
        pub shadow: Option<ShadowSpec>,
        /// A reflection below the table: `true`, or how it looks.
        pub reflection: Option<ReflectionSpec>,
        /// A description for people who cannot see the table.
        pub alt: Option<String>,
    }
    flatten(place: Place, style: TextStyle)
}

words! {
    /// The kind of a chart.
    pub enum ChartKind {
        /// Vertical bars.
        Column = "column",
        /// Horizontal bars.
        Bar = "bar",
        /// Lines.
        Line = "line",
        /// Filled areas.
        Area = "area",
        /// A pie.
        Pie = "pie",
        /// A ring.
        Doughnut = "doughnut",
        /// Points by x and y.
        Scatter = "scatter",
        /// Bubbles by x, y and size.
        Bubble = "bubble",
        /// A radar (spider) chart.
        Radar = "radar",
        /// Steps that lead from one total to the next.
        Waterfall = "waterfall",
        /// Stages that become fewer from one to the next.
        Funnel = "funnel",
        /// How often values fall into each of some ranges.
        Histogram = "histogram",
        /// How the values of each category spread: a box for the middle half.
        BoxPlot = "box_plot",
        /// Parts of parts as rings, the first level inside.
        Sunburst = "sunburst",
        /// Parts of parts as rectangles.
        Treemap = "treemap",
        /// Bars from the largest to the smallest, and a line of what they
        /// add up to.
        Pareto = "pareto",
    }
}

words! {
    /// How series share the space.
    pub enum Stacking {
        /// Side by side.
        None = "none",
        /// On top of each other.
        Stacked = "stacked",
        /// On top of each other as shares of 100 percent.
        Percent = "percent",
    }
}

words! {
    /// Where the legend sits. "direct": there is none, each line carries its
    /// name at its end.
    pub enum LegendPos { Auto = "auto", Direct = "direct", Bottom = "bottom", Top = "top", Left = "left", Right = "right", None = "none" }
}

words! {
    /// Which value axis a series uses.
    pub enum AxisChoice { Primary = "primary", Secondary = "secondary" }
}

words! {
    /// Where the label of a point sits.
    pub enum LabelPos { Auto = "auto", Outside = "outside", Inside = "inside", Center = "center", Above = "above", Below = "below" }
}

object! {
    /// Labels on the points of a chart.
    pub struct LabelSpec {
        /// Whether the value is shown.
        pub value: bool = true,
        /// Whether the category is shown.
        pub category: bool,
        /// Whether the share of the whole is shown, in pies and rings.
        pub percent: bool,
        /// Where the label sits.
        pub position: LabelPos,
        /// A number format such as "0.0", "#,##0" or "0%".
        pub format: Option<String>,
    }
}

/// Labels: `true` for the values, `false` for none, or an object.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Labels(
    pub Option<LabelSpec>,
    /// Whether the author said that there are none.
    pub bool,
);

impl Decode for Labels {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::Bool(false) => Some(Self(None, true)),
            Value::Bool(true) => Some(Self(Some(LabelSpec::default()), false)),
            other => LabelSpec::decode(other, cx).map(|l| Self(Some(l), false)),
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        json!({ "anyOf": [{ "type": "boolean" }, LabelSpec::schema(defs)] })
    }
}

object! {
    /// One series of a chart.
    pub struct SeriesSpec {
        /// The name, shown in the legend.
        pub name: String,
        /// The values, one per category; null leaves a gap. In scatter and
        /// bubble charts these are the y values; in a histogram all that was
        /// measured, in any order. Every kind but a box plot needs them.
        pub values: Vec<Option<f64>>,
        /// What was measured in each category of a box plot: one list of
        /// numbers per category.
        pub samples: Vec<Vec<Option<f64>>>,
        /// The x values of a scatter or bubble chart.
        pub x: Vec<Option<f64>>,
        /// The sizes of the bubbles of a bubble chart.
        pub sizes: Vec<Option<f64>>,
        /// The colour. By default the colours of the theme in order.
        pub color: Option<Paint>,
        /// Colours of single points, in order; null keeps the series colour.
        pub colors: Vec<Option<Paint>>,
        /// Draws this series differently from the chart: "line", "column" or
        /// "area", to combine kinds.
        pub kind: Option<ChartKind>,
        /// The value axis the series uses.
        pub axis: AxisChoice,
        /// Labels on this series.
        pub labels: Option<Labels>,
        /// The pattern of the line.
        pub dash: Option<crate::values::Dash>,
        /// A trend line: "linear", "exponential", "logarithmic" or "moving_average".
        pub trendline: Option<Trend>,
    }
    flatten(finish: ChartFinish)
}

words! {
    /// The kind of a trend line.
    pub enum Trend { Linear = "linear", Exponential = "exponential", Logarithmic = "logarithmic", MovingAverage = "moving_average" }
}

object! {
    /// An axis of a chart.
    pub struct AxisSpec {
        /// The title.
        pub title: Option<String>,
        /// The lowest value shown.
        pub min: Option<f64>,
        /// The highest value shown.
        pub max: Option<f64>,
        /// The distance between labelled values.
        pub step: Option<f64>,
        /// A number format such as "#,##0", "0.0" or "0%".
        pub format: Option<String>,
        /// Whether grid lines are drawn. By default for values only.
        pub gridlines: Option<bool>,
        /// Whether the axis is left out. By default only that of values
        /// which the bars say themselves.
        pub hidden: Option<bool>,
        /// Whether the axis runs the other way.
        pub reversed: bool,
        /// A logarithmic scale with this base.
        pub log: Option<f64>,
    }
}

object! {
    /// A part of a sunburst or a treemap.
    pub struct TreeNode {
        /// The name.
        pub name: String,
        /// How large it is, above zero. Left out where there are "children":
        /// it is their sum.
        pub value: Option<f64>,
        /// The parts it is made of.
        pub children: Vec<TreeNode>,
        /// The colour, also of the parts below it, which are lighter.
        pub color: Option<Paint>,
    }
    required(name)
}

object! {
    /// A chart that stays editable in PowerPoint: its data travels with it.
    pub struct ChartEl {
        /// The kind: "column" (vertical bars), "bar" (horizontal bars),
        /// "line", "area", "pie", "doughnut", "scatter", "bubble", "radar",
        /// "waterfall" (what adds to a total and what takes away from it),
        /// "funnel" (stages that become fewer), "histogram" (how often values
        /// fall into each range), "box_plot" (how values spread), "pareto"
        /// (sorted bars and what they add up to), or "sunburst" and
        /// "treemap" (parts made of parts, given in "tree").
        pub kind: ChartKind,
        /// A title inside the chart. Usually the slide title says it better.
        pub title: Option<String>,
        /// The categories along the axis, or the slices of a pie.
        pub categories: Vec<String>,
        /// The series of data. Every kind but "sunburst" and "treemap"
        /// needs them.
        pub series: Vec<SeriesSpec>,
        /// The parts of a sunburst or a treemap, each with its parts.
        pub tree: Vec<TreeNode>,
        /// The categories of a waterfall that are totals and stand on the
        /// axis. Their value may be null: it is worked out.
        pub totals: Vec<String>,
        /// Into how many ranges a histogram sorts its values, 1 to 100. By
        /// default as many as suit them.
        pub bins: Option<u16>,
        /// How wide each range of a histogram is, instead of "bins".
        pub bin_width: Option<f64>,
        /// How series share the space.
        pub stacking: Stacking,
        /// What the chart is about: the names of series or of categories.
        /// They keep their colours, everything else becomes grey.
        pub highlight: OneOrMany<String>,
        /// Where the legend sits. By default the lines of a line chart carry
        /// their names at their ends where there is room for that; otherwise
        /// the legend is at the bottom when there is more than one series.
        pub legend: LegendPos,
        /// Labels on the points.
        pub labels: Labels,
        /// The horizontal axis: the categories, or the values of a "bar"
        /// chart, or the x values of a scatter or bubble chart.
        pub x_axis: AxisSpec,
        /// The vertical axis: the values, or the categories of a "bar" chart.
        pub y_axis: AxisSpec,
        /// The second value axis, for series with "axis": "secondary".
        pub y2_axis: AxisSpec,
        /// Whether lines are curved.
        pub smooth: bool,
        /// Whether points carry markers. By default on lines with few points.
        pub markers: Option<bool>,
        /// The gap between groups of bars in percent of a bar's width.
        pub gap: Option<u16>,
        /// The size of the hole of a doughnut in percent, 10 to 90.
        pub hole: Option<u8>,
        /// Whether a radar chart is filled.
        pub filled: bool,
        /// The colours of the series in order, instead of the theme's. In a
        /// waterfall those of what is added, what is taken away and totals.
        pub colors: Vec<Paint>,
        /// A number format for values, used by the value axis and the labels
        /// unless they set their own.
        pub format: Option<String>,
        /// A description for people who cannot see the chart. By default
        /// the title and the names of the series.
        pub alt: Option<String>,
    }
    flatten(place: Place, finish: ChartFinish)
}

object! {
    /// A diagram, drawn with shapes that can be changed in PowerPoint.
    pub struct DiagramEl {
        /// The diagram in the Mermaid notation, or the same as an object in
        /// the JSON of Iteru.
        pub source: DiagramSource,
        /// A description for people who cannot see the diagram. By default
        /// what the diagram says about itself, or its kind and its words.
        pub alt: Option<String>,
    }
    flatten(place: Place)
    required(source)
}

words! {
    /// The direction of a change.
    pub enum Trending { None = "none", Up = "up", Down = "down", Flat = "flat" }
}

object! {
    /// One figure of a row of key figures.
    pub struct NumberItem {
        /// The figure itself, as it should be read: "4.2 M€", "38 %".
        pub value: String,
        /// What the figure is.
        pub label: Inline,
        /// A line of detail, such as the change since last year.
        pub detail: Inline,
        /// Whether the detail is good or bad news; it colours the detail.
        pub state: State,
        /// The direction of the change; it puts an arrow before the detail.
        pub trend: Trending,
        /// The colour of the figure. The accent colour by default.
        pub color: Option<Paint>,
        /// An icon beside the figure.
        pub icon: Option<Icon>,
    }
    required(value)
}

object! {
    /// A row of key figures, large and easy to read.
    pub struct Numbers {
        /// The figures, up to six.
        pub items: Vec<NumberItem>,
        /// Whether each figure stands on a card.
        pub cards: bool = true,
    }
    flatten(place: Place)
    required(items)
}

words! {
    /// A state: how something is going.
    pub enum State {
        /// No statement.
        Neutral = "neutral",
        /// On track.
        Good = "good",
        /// Needs attention.
        Warning = "warning",
        /// In trouble.
        Bad = "bad",
        /// Finished.
        Done = "done",
        /// Being worked on.
        Active = "active",
        /// Not started.
        Planned = "planned",
    }
}

object! {
    /// A step on a timeline.
    pub struct TimelineItem {
        /// When: a date, a quarter, a phase.
        pub when: Inline,
        /// What happens.
        pub title: Inline,
        /// A sentence of detail.
        pub text: Inline,
        /// Whether the step is done, active or planned.
        pub state: State,
        /// An icon in the dot of the step.
        pub icon: Option<Icon>,
    }
}

object! {
    /// A timeline: steps in order along a line.
    pub struct Timeline {
        /// The steps, up to eight.
        pub items: Vec<TimelineItem>,
    }
    flatten(place: Place)
    required(items)
}

object! {
    /// A line of a status overview.
    pub struct StatusItem {
        /// What is reported on, such as "Budget" or "Schedule".
        pub label: Inline,
        /// How it is going.
        pub state: State,
        /// A sentence of explanation.
        pub text: Inline,
        /// A short word shown in the state's badge. By default the state itself.
        pub badge: Option<String>,
        /// An icon before the topic.
        pub icon: Option<Icon>,
    }
}

object! {
    /// A status overview: one line per topic with a coloured badge.
    pub struct Status {
        /// The lines, up to ten.
        pub items: Vec<StatusItem>,
    }
    flatten(place: Place)
    required(items)
}

object! {
    /// A card: a small box with a title and text, optionally a picture.
    pub struct Card {
        /// The title.
        pub title: Inline,
        /// The text.
        pub text: Content,
        /// A picture at the top of the card.
        pub picture: Option<Picture>,
        /// A short line above the title, such as a number or a category.
        pub kicker: Inline,
        /// An icon above the text, or beside it where each card has a row
        /// of its own.
        pub icon: Option<Icon>,
        /// The colour of the icon and the kicker. The accent colour by
        /// default.
        pub color: Option<Paint>,
    }
}

object! {
    /// Cards side by side, wrapped into rows.
    pub struct Cards {
        /// The cards, up to twelve.
        pub items: Vec<Card>,
        /// How many cards stand in a row. Chosen by their number by default.
        pub columns: Option<u8>,
    }
    flatten(place: Place)
    required(items)
}

object! {
    /// A person.
    pub struct Member {
        /// The name.
        pub name: Inline,
        /// The role.
        pub role: Inline,
        /// A sentence about the person.
        pub text: Inline,
        /// A portrait, shown as a circle.
        pub picture: Option<Picture>,
        /// An icon in the circle, where there is no portrait. The initials
        /// of the name by default.
        pub icon: Option<Icon>,
    }
}

object! {
    /// People side by side.
    pub struct Team {
        /// The people, up to twelve.
        pub items: Vec<Member>,
        /// How many people stand in a row.
        pub columns: Option<u8>,
    }
    flatten(place: Place)
    required(items)
}

object! {
    /// A quotation.
    pub struct Quote {
        /// What was said.
        pub text: Inline,
        /// Who said it.
        pub by: Inline,
        /// Who that is: a role or a company.
        pub role: Inline,
    }
    flatten(place: Place)
    required(text)
}

object! {
    /// Content side by side in columns.
    pub struct Columns {
        /// The content of each column, up to six.
        pub columns: Vec<Content>,
        /// The relative width of each column. Equal by default.
        pub widths: Vec<f64>,
        /// The gap between columns.
        pub gap: Option<Length>,
    }
    flatten(place: Place)
    required(columns)
}

/// The element names that stand for an object on the slide.
pub const ELEMENT_KINDS: &[&str] = &[
    "paragraph",
    "heading",
    "list",
    "enum",
    "text",
    "picture",
    "image",
    "video",
    "audio",
    "table",
    "chart",
    "diagram",
    "code",
    "equation",
    "shape",
    "line",
    "curve",
    "polygon",
    "icon",
    "group",
    "numbers",
    "timeline",
    "status",
    "cards",
    "team",
    "quote",
    "columns",
];

/// An element of a slide.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    /// A paragraph.
    Par(Par),
    /// A heading.
    Heading(Heading),
    /// A bulleted list.
    List(List),
    /// A numbered list.
    Enum(Enum),
    /// A box of text.
    Text(Box<TextBox>),
    /// A picture.
    Picture(Box<Picture>),
    /// A film.
    Video(Box<VideoEl>),
    /// A sound.
    Audio(Box<AudioEl>),
    /// A table.
    Table(Box<TableEl>),
    /// A chart.
    Chart(Box<ChartEl>),
    /// A diagram.
    Diagram(Box<DiagramEl>),
    /// Program code.
    Code(Box<CodeEl>),
    /// A formula.
    Equation(Box<Read<EquationEl>>),
    /// A shape.
    Shape(Box<ShapeEl>),
    /// A line.
    Line(Box<LineEl>),
    /// An outline of the author's own.
    Curve(Box<CurveEl>),
    /// A polygon.
    Polygon(Box<PolygonEl>),
    /// An icon.
    Icon(Box<IconEl>),
    /// A group.
    Group(Box<GroupEl>),
    /// Key figures.
    Numbers(Box<Numbers>),
    /// A timeline.
    Timeline(Box<Timeline>),
    /// A status overview.
    Status(Box<Status>),
    /// Cards.
    Cards(Box<Cards>),
    /// People.
    Team(Box<Team>),
    /// A quotation.
    Quote(Box<Quote>),
    /// Columns.
    Columns(Box<Columns>),
}

impl Block {
    /// Whether the block is text that flows with its neighbours in one box.
    pub fn is_text(&self) -> bool {
        matches!(
            self,
            Self::Par(_) | Self::Heading(_) | Self::List(_) | Self::Enum(_)
        )
    }

    /// Whether the element says by itself where on the slide it is: a
    /// line, a group, and a curve or polygon whose numbers are points of
    /// the slide.
    pub fn places_itself(&self) -> bool {
        let free = |p: &Place| !p.is_explicit() && p.width.is_none() && p.height.is_none();
        match self {
            Self::Line(_) | Self::Group(_) => true,
            Self::Curve(e) => e.view.is_none() && free(&e.place),
            Self::Polygon(e) => e.sides.is_none() && free(&e.place),
            // A sound without a sign takes no room.
            Self::Audio(e) => e.hidden,
            _ => false,
        }
    }

    /// The placement of an element that can be placed.
    pub fn place(&self) -> Option<&Place> {
        Some(match self {
            Self::Text(e) => &e.place,
            Self::Picture(e) => &e.place,
            Self::Video(e) => &e.place,
            Self::Audio(e) => &e.place,
            Self::Table(e) => &e.place,
            Self::Chart(e) => &e.place,
            Self::Diagram(e) => &e.place,
            Self::Code(e) => &e.place,
            Self::Equation(e) => &e.0.place,
            Self::Shape(e) => &e.place,
            Self::Curve(e) => &e.place,
            Self::Polygon(e) => &e.place,
            Self::Icon(e) => &e.place,
            Self::Numbers(e) => &e.place,
            Self::Timeline(e) => &e.place,
            Self::Status(e) => &e.place,
            Self::Cards(e) => &e.place,
            Self::Team(e) => &e.place,
            Self::Quote(e) => &e.place,
            Self::Columns(e) => &e.place,
            Self::Par(_)
            | Self::Heading(_)
            | Self::List(_)
            | Self::Enum(_)
            | Self::Line(_)
            | Self::Group(_) => {
                return None;
            }
        })
    }

    fn decode_tagged(m: &Map<String, Value>, cx: &mut Cx) -> Option<Self> {
        let mut allowed: Vec<&str> = ELEMENT_KINDS.to_vec();
        allowed.extend(INLINE_KINDS);
        let tag = tag_of(m, cx, &allowed)?;
        // Code stands in a line among other text, and alone as a block.
        if INLINE_KINDS.contains(&tag) && !ELEMENT_KINDS.contains(&tag) {
            // A lone run of text is a paragraph of its own.
            let mut out = Vec::new();
            decode_inline_into(&Value::Object(m.clone()), cx, &mut out);
            return Some(Self::Par(Par {
                text: Inline(out),
                ..Par::default()
            }));
        }
        cx.nested(|cx| {
            let t = &["type"];
            Some(match tag {
                "paragraph" => Self::Par(decode_map(m, cx, t)),
                "heading" => Self::Heading(decode_map(m, cx, t)),
                "list" => Self::List(decode_map(m, cx, t)),
                "enum" => Self::Enum(decode_map(m, cx, t)),
                "text" => Self::Text(Box::new(decode_map(m, cx, t))),
                "picture" | "image" => Self::Picture(Box::new(decode_map(m, cx, t))),
                "video" => Self::Video(Box::new(decode_map(m, cx, t))),
                "audio" => Self::Audio(Box::new(decode_map(m, cx, t))),
                "table" => Self::Table(Box::new(decode_map(m, cx, t))),
                "chart" => Self::Chart(Box::new(decode_map(m, cx, t))),
                "diagram" => Self::Diagram(Box::new(decode_map(m, cx, t))),
                "code" => Self::Code(Box::new(decode_map(m, cx, t))),
                "equation" => Self::Equation(Box::new(Read::<EquationEl>::decode(m, cx)?)),
                "shape" => Self::Shape(Box::new(decode_map(m, cx, t))),
                "line" => Self::Line(Box::new(decode_map(m, cx, t))),
                "curve" => Self::Curve(Box::new(decode_map(m, cx, t))),
                "polygon" => Self::Polygon(Box::new(decode_map(m, cx, t))),
                "icon" => Self::Icon(Box::new(decode_map(m, cx, t))),
                "group" => Self::Group(Box::new(decode_map(m, cx, t))),
                "numbers" => Self::Numbers(Box::new(decode_map(m, cx, t))),
                "timeline" => Self::Timeline(Box::new(decode_map(m, cx, t))),
                "status" => Self::Status(Box::new(decode_map(m, cx, t))),
                "cards" => Self::Cards(Box::new(decode_map(m, cx, t))),
                "team" => Self::Team(Box::new(decode_map(m, cx, t))),
                "quote" => Self::Quote(Box::new(decode_map(m, cx, t))),
                "columns" => Self::Columns(Box::new(decode_map(m, cx, t))),
                _ => return None,
            })
        })
    }
}

/// The content of a slide, a box or a cell: blocks one below the other.
///
/// In JSON: a string (one paragraph), an element, or an array in which every
/// entry is one block. Inside the array a string is a paragraph and a nested
/// array is one paragraph made of several runs of text.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Content(pub Vec<Block>);

impl Content {
    /// Whether there is nothing.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// One paragraph of plain text.
    pub fn plain(text: &str) -> Self {
        Self(vec![Block::Par(Par {
            text: Inline::plain(text),
            ..Par::default()
        })])
    }

    /// One paragraph.
    pub fn inline(text: Inline) -> Self {
        Self(vec![Block::Par(Par {
            text,
            ..Par::default()
        })])
    }
}

/// Whether an element of code is meant as a block: it has several lines, or
/// settings that a piece of a line does not have.
fn is_code_block(v: &Value) -> bool {
    let mut keys = vec!["type", "text"];
    TextStyle::keys(&mut keys);
    let Value::Object(m) = v else {
        return false;
    };
    m.keys().any(|k| !keys.contains(&k.as_str()))
        || m.get("text")
            .and_then(Value::as_str)
            .is_some_and(|t| t.contains('\n'))
}

/// Whether an array holds pieces of one line: plain text together with at
/// least one marked piece, and nothing that is an element.
fn is_one_line(items: &[Value]) -> bool {
    let is_code = |v: &Value| v.get("type").and_then(Value::as_str) == Some("code");
    let text = |i: Option<usize>| i.and_then(|i| items.get(i)).and_then(Value::as_str);
    let marked = |i: usize, v: &Value| match v.get("type").and_then(Value::as_str) {
        // An icon is an element as well. It stands in a line where the text
        // beside it goes on with a space.
        Some("icon") => {
            let small = v.as_object().is_some_and(|m| {
                m.keys()
                    .all(|k| matches!(k.as_str(), "type" | "icon" | "name" | "color" | "alt"))
            });
            small
                && (text(i.checked_sub(1)).is_some_and(|t| t.ends_with(' '))
                    || text(Some(i + 1)).is_some_and(|t| t.starts_with(' ')))
        }
        Some(t) => INLINE_KINDS.contains(&t) && !(is_code(v) && is_code_block(v)),
        None => false,
    };
    // Pieces of code alone are blocks.
    if items.iter().all(is_code) {
        return false;
    }
    let mut any = false;
    items.iter().enumerate().all(|(i, v)| {
        let piece = marked(i, v);
        any |= piece;
        piece || v.is_string() || v.is_number()
    }) && any
}

fn par_of(v: &Value, cx: &mut Cx) -> Block {
    let mut out = Vec::new();
    decode_inline_into(v, cx, &mut out);
    Block::Par(Par {
        text: Inline(out),
        ..Par::default()
    })
}

impl Decode for Content {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        let mut out = Vec::new();
        match v {
            Value::Null => {}
            Value::String(_) | Value::Number(_) => out.push(par_of(v, cx)),
            Value::Object(m) => out.extend(Block::decode_tagged(m, cx)),
            // Text with a marked part, such as ["Costs fell by ", {"type":
            // "strong", "text": "a third"}], is one paragraph: its parts
            // cannot be anything but pieces of one line.
            Value::Array(items) if is_one_line(items) => out.push(par_of(v, cx)),
            Value::Array(items) => {
                for (i, item) in items.iter().enumerate() {
                    if cx.is_full() {
                        break;
                    }
                    cx.index(i, |cx| match item {
                        Value::Null => {}
                        Value::Object(m) => out.extend(Block::decode_tagged(m, cx)),
                        Value::String(_) | Value::Number(_) | Value::Array(_) => {
                            out.push(par_of(item, cx))
                        }
                        Value::Bool(_) => cx.expected("text or an element", item),
                    });
                }
            }
            Value::Bool(_) => {
                cx.expected("text or an element", v);
                return None;
            }
        }
        Some(Self(out))
    }
    fn schema(defs: &mut Defs) -> Value {
        let inline = Inline::schema(defs);
        let block = defs.named("Element", |defs| {
            let options = vec![
                tagged_schema::<Par>(defs, "paragraph", &[]),
                tagged_schema::<Heading>(defs, "heading", &[]),
                tagged_schema::<List>(defs, "list", &[]),
                tagged_schema::<Enum>(defs, "enum", &[]),
                tagged_schema::<TextBox>(defs, "text", &[]),
                tagged_schema::<Picture>(defs, "picture", &[]),
                tagged_schema::<VideoEl>(defs, "video", &[]),
                tagged_schema::<AudioEl>(defs, "audio", &[]),
                tagged_schema::<TableEl>(defs, "table", &[]),
                tagged_schema::<ChartEl>(defs, "chart", &[]),
                tagged_schema::<DiagramEl>(defs, "diagram", &[]),
                tagged_schema::<CodeEl>(defs, "code", &[]),
                tagged_schema::<EquationEl>(defs, "equation", &[]),
                tagged_schema::<ShapeEl>(defs, "shape", &[]),
                tagged_schema::<LineEl>(defs, "line", &[]),
                tagged_schema::<CurveEl>(defs, "curve", &[]),
                tagged_schema::<PolygonEl>(defs, "polygon", &[]),
                tagged_schema::<IconEl>(defs, "icon", &[]),
                tagged_schema::<GroupEl>(defs, "group", &[]),
                tagged_schema::<Numbers>(defs, "numbers", &[]),
                tagged_schema::<Timeline>(defs, "timeline", &[]),
                tagged_schema::<Status>(defs, "status", &[]),
                tagged_schema::<Cards>(defs, "cards", &[]),
                tagged_schema::<Team>(defs, "team", &[]),
                tagged_schema::<Quote>(defs, "quote", &[]),
                tagged_schema::<Columns>(defs, "columns", &[]),
            ];
            json!({
                "description": "An element, told apart by its \"type\".",
                "oneOf": options
            })
        });
        defs.named("Content", |_| {
            json!({
                "description": "Content: a string (one paragraph), an element, or an array in which every entry is one block. Inside the array a string is a paragraph and a nested array is one paragraph made of several runs.",
                "anyOf": [
                    { "type": "string" },
                    block,
                    { "type": "array", "items": { "anyOf": [{ "type": "string" }, block, inline, { "type": "null" }] } },
                    { "type": "null" }
                ]
            })
        })
    }
}

words! {
    /// What a slide is for. The layout follows from it.
    pub enum Layout {
        /// Chosen by what the slide holds.
        Auto = "auto",
        /// The opening slide: title and subtitle.
        Title = "title",
        /// The start of a section.
        Section = "section",
        /// One sentence, large and alone: the title.
        Statement = "statement",
        /// A title and text.
        Text = "text",
        /// A title and two columns.
        TwoColumns = "two_columns",
        /// A title, text and a large picture.
        Picture = "picture",
        /// Two things side by side, each with its own heading.
        Comparison = "comparison",
        /// A quotation.
        Quote = "quote",
        /// Key figures.
        Numbers = "numbers",
        /// A timeline.
        Timeline = "timeline",
        /// A table.
        Table = "table",
        /// A chart.
        Chart = "chart",
        /// People.
        Team = "team",
        /// The last slide: thanks, contact, next steps.
        Closing = "closing",
        /// Only a title; everything else is placed as elements.
        TitleOnly = "title_only",
        /// Nothing but the elements placed on it.
        Blank = "blank",
    }
}

words! {
    /// Whether a slide is light or dark.
    pub enum Tone {
        /// As the design has it.
        Auto = "auto",
        /// Dark text on a light ground.
        Light = "light",
        /// Light text on a dark ground.
        Dark = "dark",
    }
}

object! {
    /// A picture behind everything on a slide.
    pub struct BackdropSpec {
        /// The name of the picture among the files handed over, or a
        /// `data:` address.
        pub src: String,
        /// How strongly the colour of the background is laid over the
        /// picture, so that text reads: from 0, not at all, to 1. It is
        /// strongest where the text stands. Chosen by Kheru when left out.
        pub shade: Option<f64>,
    }
    required(src)
}

/// A picture behind a slide: its name alone, or an object.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Backdrop(pub BackdropSpec, pub bool);

impl Decode for Backdrop {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::String(src) => Some(Self(
                BackdropSpec {
                    src: src.clone(),
                    shade: None,
                },
                true,
            )),
            other => BackdropSpec::decode(other, cx).map(|b| Self(b, false)),
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        json!({ "anyOf": [{ "type": "string" }, BackdropSpec::schema(defs)] })
    }
}

object! {
    /// A slide.
    pub struct Slide {
        /// What the slide is for. Chosen by its content when left out.
        pub layout: Layout,
        /// The title. Every slide should have one, even if hidden layouts do not show it.
        pub title: Inline,
        /// A second line under the title of a title, section, statement or
        /// closing slide.
        pub subtitle: Inline,
        /// The body: text and elements, one below the other.
        pub content: Content,
        /// A shortcut for a bulleted list as the body.
        pub bullets: Vec<Content>,
        /// The left column of a two-column or comparison slide.
        pub left: Content,
        /// The right column.
        pub right: Content,
        /// The heading of the left side of a comparison.
        pub left_title: Inline,
        /// The heading of the right side of a comparison.
        pub right_title: Inline,
        /// The picture of a picture slide; on a title slide it fills the
        /// coloured area.
        pub picture: Option<Picture>,
        /// The chart of a chart slide.
        pub chart: Option<ChartEl>,
        /// A diagram that fills the slide: its Mermaid text, or an object
        /// with `source` and `alt`.
        pub diagram: Option<DiagramShort>,
        /// Program code that fills the slide: its text, or an object with
        /// `text`, `language` and the other settings of a `code` element.
        pub code: Option<CodeShort>,
        /// A formula that fills the slide, in the notation of LaTeX, or an
        /// object with `tex` and `alt`.
        pub equation: Option<EquationShort>,
        /// The table of a table slide.
        pub table: Option<TableEl>,
        /// The figures of a numbers slide.
        pub numbers: Vec<NumberItem>,
        /// The steps of a timeline slide.
        pub timeline: Vec<TimelineItem>,
        /// The people of a team slide.
        pub team: Vec<Member>,
        /// The quotation of a quote slide.
        pub quote: Option<Quote>,
        /// One line under the content that sums the slide up.
        pub takeaway: Inline,
        /// Where the figures of the slide come from: a small line under the
        /// content, such as "Source: annual accounts 2026".
        pub source: Inline,
        /// Elements placed freely, on top of what the layout holds.
        pub elements: Content,
        /// Speaker notes.
        pub notes: Content,
        /// Comments for the people who work on the presentation. They are
        /// not shown when presenting.
        pub comments: Vec<Comment>,
        /// The background of this slide.
        pub background: Option<FillSpec>,
        /// A picture behind everything on this slide: its name, or an object
        /// with `src` and `shade`. A veil keeps the text on it readable.
        pub background_picture: Option<Backdrop>,
        /// Turns the colours of this slide around: a dark slide in a light
        /// presentation, or the other way round.
        pub tone: Tone,
        /// Whether the slide is skipped when presenting.
        pub hidden: bool,
        /// Starts a section of this name at this slide.
        pub section: Option<String>,
        /// Whether the footer and slide number show on this slide.
        pub footer: Option<bool>,
        /// How the slide appears when presenting: a word such as "fade",
        /// or an object. Without it the slide takes what the presentation says.
        pub transition: Option<Transition>,
        /// Builds the body of the slide up step by step: an effect such as
        /// "fade". Text comes paragraph by paragraph, cards and figures one
        /// after the other, everything else as a whole, each with a click.
        pub build: Option<EffectSpec>,
        /// The name of a layout of the template to use for this slide,
        /// instead of the one Kheru would pick. Only with a template.
        pub layout_name: Option<String>,
        /// The slide master of the template this slide uses, by the name of
        /// its theme or by its number. Only with a template that has several.
        pub master: Option<String>,
    }
}

object! {
    /// Information about the presentation, stored in the file.
    pub struct Info {
        /// The title.
        pub title: Option<String>,
        /// The authors.
        pub author: OneOrMany<String>,
        /// What the presentation is about.
        pub subject: Option<String>,
        /// Keywords.
        pub keywords: OneOrMany<String>,
        /// The date as "2026-01-31" or "2026-01-31T12:00:00Z". No date is
        /// stored by default, so that the same input gives the same file.
        pub date: Option<String>,
    }
}

object! {
    /// The line at the bottom of the slides.
    pub struct Footer {
        /// The text, such as the name of the company or "Confidential".
        pub text: Option<String>,
        /// Whether slides are numbered; they are if nothing is said.
        pub number: Option<bool>,
        /// A date shown as given, such as "March 2026".
        pub date: Option<String>,
    }
}

object! {
    /// The colours of a theme. What is left out comes from the base theme.
    pub struct ThemeColors {
        /// Text.
        pub text: Option<Paint>,
        /// The background.
        pub background: Option<Paint>,
        /// A second, softer text colour, also used for dark backgrounds.
        pub text2: Option<Paint>,
        /// A second background for cards and bands.
        pub background2: Option<Paint>,
        /// The main accent colour.
        pub accent1: Option<Paint>,
        /// The second accent colour.
        pub accent2: Option<Paint>,
        /// The third accent colour.
        pub accent3: Option<Paint>,
        /// The fourth accent colour.
        pub accent4: Option<Paint>,
        /// The fifth accent colour.
        pub accent5: Option<Paint>,
        /// The sixth accent colour.
        pub accent6: Option<Paint>,
        /// Links.
        pub link: Option<Paint>,
    }
}

object! {
    /// The fonts of a theme.
    pub struct ThemeFonts {
        /// The font of titles and headings.
        pub heading: Option<String>,
        /// The font of everything else.
        pub body: Option<String>,
        /// The font of program code, with letters of one width.
        pub code: Option<String>,
    }
}

object! {
    /// A theme with changes.
    pub struct ThemeParts {
        /// The built-in theme to start from.
        pub base: Option<String>,
        /// Colours that differ from the base.
        pub colors: ThemeColors,
        /// Fonts that differ from the base.
        pub fonts: ThemeFonts,
        /// The shadow of the theme, and what casts it.
        pub effects: ThemeEffects,
    }
}

object! {
    /// The effects of a theme.
    pub struct ThemeEffects {
        /// How the shadow looks that `"shadow": true` gives an element.
        pub shadow: Option<ShadowSpec>,
        /// Whether the cards of numbers, figures and similar parts cast it.
        pub cards: bool,
    }
}

/// A theme: the name of a built-in one, or an object that changes one.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ThemeSpec(pub ThemeParts);

impl Decode for ThemeSpec {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::String(s) => Some(Self(ThemeParts {
                base: Some(s.clone()),
                ..ThemeParts::default()
            })),
            other => ThemeParts::decode(other, cx).map(Self),
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        let parts = ThemeParts::schema(defs);
        json!({
            "description": "A theme: the name of a built-in one, or an object with base, colors, fonts and effects.",
            "anyOf": [{ "enum": crate::design::THEMES }, parts]
        })
    }
}

/// The size of the slides.
///
/// In JSON: `"16:9"`, `"4:3"`, `"16:10"`, `"a4"`, `"letter"`, or
/// `{"width": ..., "height": ...}`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlideSize {
    /// The width in points.
    pub width: f64,
    /// The height in points.
    pub height: f64,
}

impl Default for SlideSize {
    fn default() -> Self {
        Self {
            width: 960.0,
            height: 540.0,
        }
    }
}

const SIZES: &[(&str, f64, f64)] = &[
    ("16:9", 960.0, 540.0),
    ("4:3", 720.0, 540.0),
    ("16:10", 720.0, 450.0),
    ("a4", 841.89, 595.28),
    ("letter", 792.0, 612.0),
];

object! {
    /// A slide size by its sides.
    pub struct SizeParts {
        /// The width.
        pub width: Length,
        /// The height.
        pub height: Length,
    }
    required(width, height)
}

impl Decode for SlideSize {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::String(s) => {
                let name = s.trim().to_lowercase();
                match SIZES.iter().find(|(n, _, _)| *n == name) {
                    Some((_, width, height)) => Some(Self {
                        width: *width,
                        height: *height,
                    }),
                    None => {
                        let names: Vec<&str> = SIZES.iter().map(|(n, _, _)| *n).collect();
                        cx.error(format!("\"{s}\" is not a slide size"), suggest(s, &names));
                        None
                    }
                }
            }
            other => {
                let p = SizeParts::decode(other, cx)?;
                // PowerPoint accepts slides from 1 to 56 inches.
                if !(72.0..=4032.0).contains(&p.width.0) || !(72.0..=4032.0).contains(&p.height.0) {
                    cx.error("a slide is 1 to 56 inches wide and high", None);
                    return None;
                }
                Some(Self {
                    width: p.width.0,
                    height: p.height.0,
                })
            }
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        let names: Vec<&str> = SIZES.iter().map(|(n, _, _)| *n).collect();
        json!({ "anyOf": [{ "enum": names }, SizeParts::schema(defs)] })
    }
}

object! {
    /// A paragraph that is put into a text box of an existing slide.
    pub struct Line {
        /// The text. A line end in it starts a new line in the same paragraph.
        pub text: String,
        /// The list level, from 0 for the outermost to 8.
        pub level: u8,
    }
    required(text)
}

/// One or more paragraphs for a text box of an existing slide: a text, or a
/// list whose entries are texts or objects with `text` and `level`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Lines(pub Vec<Line>);

impl Decode for Lines {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        let one = |v: &Value, cx: &mut Cx| match v {
            Value::String(_) | Value::Number(_) => Some(Line {
                text: String::decode(v, cx)?,
                level: 0,
            }),
            Value::Object(_) => Line::decode(v, cx),
            other => {
                cx.expected("a text, or an object with \"text\" and \"level\"", other);
                None
            }
        };
        match v {
            Value::Array(items) => Some(Self(
                items
                    .iter()
                    .enumerate()
                    .filter_map(|(i, v)| cx.index(i, |cx| one(v, cx)))
                    .collect(),
            )),
            other => one(other, cx).map(|l| Self(vec![l])),
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        let line = json!({ "anyOf": [{ "type": "string" }, Line::schema(defs)] });
        json!({ "anyOf": [line.clone(), { "type": "array", "items": line }] })
    }
}

object! {
    /// An answer to a comment.
    pub struct Reply {
        /// What is said.
        pub comment: String,
        /// Who says it. By default the first author of the presentation.
        pub author: Option<String>,
        /// The initials of the author. By default made from the name.
        pub initials: Option<String>,
        /// When it was said: `"2026-01-31"` or `"2026-01-31T12:00:00Z"`.
        /// By default the date of the presentation.
        pub date: Option<String>,
    }
    required(comment)
}

object! {
    /// A comment with all it can say.
    pub struct CommentParts {
        /// What is said.
        pub comment: String,
        /// Who says it. By default the first author of the presentation.
        pub author: Option<String>,
        /// The initials of the author. By default made from the name.
        pub initials: Option<String>,
        /// When it was said: `"2026-01-31"` or `"2026-01-31T12:00:00Z"`.
        /// By default the date of the presentation.
        pub date: Option<String>,
        /// Where the mark of the comment sits, from the left edge of the slide.
        pub x: Option<Dim>,
        /// Where the mark of the comment sits, from the top of the slide.
        pub y: Option<Dim>,
        /// Answers, in their order.
        pub replies: Vec<Reply>,
        /// Whether the matter is settled: PowerPoint folds the comment away.
        pub settled: bool,
    }
    required(comment)
}

/// A comment on a slide, for the people who work on the presentation; it
/// is not shown when presenting. A string, or an object that also says who
/// wrote it, when, where it sits and what was answered.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Comment(pub CommentParts);

impl Decode for Comment {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::String(_) => Some(Self(CommentParts {
                comment: String::decode(v, cx)?,
                ..CommentParts::default()
            })),
            Value::Object(_) => CommentParts::decode(v, cx).map(Self),
            other => {
                cx.expected("a text, or an object with \"comment\"", other);
                None
            }
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        json!({ "anyOf": [{ "type": "string" }, CommentParts::schema(defs)] })
    }
}

object! {
    /// A picture that takes the place of another, with its description.
    pub struct PictureParts {
        /// The name of a file handed over, or a `data:` address.
        pub src: String,
        /// For an SVG: a PNG or JPEG of your own for programs that cannot show
        /// SVG; without one Kheru draws it.
        pub fallback: Option<String>,
        /// What the picture shows, for people who cannot see it.
        pub alt: Option<String>,
    }
    required(src)
}

/// A picture that takes the place of the picture of a shape: its source, or
/// an object with `src` and `alt`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NewPicture {
    /// The name of a file handed over, or a `data:` address.
    pub src: String,
    /// For an SVG: a bitmap of it, named like `src`.
    pub fallback: Option<String>,
    /// What the picture shows. The description of the old picture does not
    /// stay: it would describe what is no longer there.
    pub alt: Option<String>,
}

impl Decode for NewPicture {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::String(_) => Some(Self {
                src: String::decode(v, cx)?,
                fallback: None,
                alt: None,
            }),
            Value::Object(_) => PictureParts::decode(v, cx).map(|p| Self {
                src: p.src,
                fallback: p.fallback,
                alt: p.alt,
            }),
            other => {
                cx.expected("a file name, or an object with \"src\" and \"alt\"", other);
                None
            }
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        json!({ "anyOf": [{ "type": "string" }, PictureParts::schema(defs)] })
    }
}

object! {
    /// One series of new data for a chart of an existing slide. What is
    /// left out stays.
    pub struct SeriesData {
        /// The name, shown in the legend.
        pub name: Option<String>,
        /// The values, one per category; null leaves a gap. In scatter and
        /// bubble charts these are the y values.
        pub values: Option<Vec<Option<f64>>>,
        /// The x values of a scatter or bubble chart.
        pub x: Option<Vec<Option<f64>>>,
        /// The sizes of the bubbles of a bubble chart.
        pub sizes: Option<Vec<Option<f64>>>,
    }
}

object! {
    /// New data for a chart of an existing slide. The look of the chart stays.
    pub struct ChartData {
        /// The categories along the axis, or the slices of a pie. Left out,
        /// they stay.
        pub categories: Option<Vec<String>>,
        /// The series in the order of the legend: the first takes the look of the first
        /// one of the chart, and so on. A series of the chart that is not
        /// listed goes; one more is drawn like the last, in another colour.
        /// Left out, all stay.
        pub series: Option<Vec<SeriesData>>,
        /// The parts of a sunburst or a treemap, in place of the old ones.
        /// Those that stay keep their colours.
        pub tree: Option<Vec<TreeNode>>,
        /// Another title, where the chart has one.
        pub title: Option<String>,
        /// A new description for people who cannot see the chart.
        pub alt: Option<String>,
    }
}

object! {
    /// New text for a table of an existing slide. A cell is a text, a list
    /// of paragraphs, or null to leave it as it is.
    pub struct TableData {
        /// Rows at the top that name the columns. Left out, they stay.
        pub header: Vec<Vec<Option<Lines>>>,
        /// The rows between header and footer, in place of those that are
        /// there. New rows look like the last ones. Left out, they stay.
        pub rows: Option<Vec<Vec<Option<Lines>>>>,
        /// Rows at the bottom, such as totals. Left out, they stay.
        pub footer: Vec<Vec<Option<Lines>>>,
        /// A new description for people who cannot see the table.
        pub alt: Option<String>,
    }
}

object! {
    /// A box of a SmartArt graphic with the boxes below it.
    pub struct BoxParts {
        /// The text. A line end starts a new paragraph.
        pub name: String,
        /// The boxes below it.
        pub children: Vec<BoxNode>,
        /// Whether it is an assistant, which an organisation chart sets
        /// beside the line. Left out, a box stays what it was.
        pub assistant: Option<bool>,
    }
    required(name)
}

/// A box of a SmartArt graphic: its text, or an object.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BoxNode {
    /// The text of the box.
    pub name: String,
    /// The boxes below it.
    pub children: Vec<BoxNode>,
    /// Whether it is an assistant.
    pub assistant: Option<bool>,
}

impl Decode for BoxNode {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::String(s) => Some(Self {
                name: s.clone(),
                ..Self::default()
            }),
            other => BoxParts::decode(other, cx).map(|p| Self {
                name: p.name,
                children: p.children,
                assistant: p.assistant,
            }),
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        json!({ "anyOf": [{ "type": "string" }, BoxParts::schema(defs)] })
    }
}

object! {
    /// What is new in a diagram of an existing slide.
    pub struct DiagramParts {
        /// The whole diagram, as for a new one. Left out, the source it was
        /// drawn from stays, which diagrams made by Kheru keep in the file.
        pub source: Option<DiagramSource>,
        /// Texts to replace in the source, old to new.
        pub replace: BTreeMap<String, String>,
        /// For a SmartArt graphic: all its boxes as they are to be. Those
        /// whose text was there keep how they look, those not listed go.
        pub tree: Option<Vec<BoxNode>>,
        /// A new description. Left out, what the diagram says about itself.
        pub alt: Option<String>,
    }
}

/// A diagram of an existing slide that is drawn anew: its source, or an
/// object.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DiagramData {
    /// The whole diagram, if it is new.
    pub source: Option<DiagramSource>,
    /// Texts to replace in the source.
    pub replace: BTreeMap<String, String>,
    /// The boxes of a SmartArt graphic as they are to be.
    pub tree: Option<Vec<BoxNode>>,
    /// A description for people who cannot see the diagram.
    pub alt: Option<String>,
}

impl Decode for DiagramData {
    fn decode(v: &Value, cx: &mut Cx) -> Option<Self> {
        match v {
            Value::String(_) => Some(Self {
                source: Some(DiagramSource::decode(v, cx)?),
                ..Self::default()
            }),
            other => DiagramParts::decode(other, cx).map(|p| Self {
                source: p.source,
                replace: p.replace,
                tree: p.tree,
                alt: p.alt,
            }),
        }
    }
    fn schema(defs: &mut Defs) -> Value {
        json!({ "anyOf": [{ "type": "string" }, DiagramParts::schema(defs)] })
    }
}

object! {
    /// One change to a presentation that exists. Slides are always named by
    /// the number they have in the file as it was handed over, counted from
    /// 1, whatever other changes remove, move or add.
    pub struct Change {
        /// The slide the change is for. Left out, `replace` is done on every slide.
        pub slide: Option<u32>,
        /// Texts to replace: every name is replaced by its value wherever
        /// it stands in the text of the slide, also in tables.
        pub replace: BTreeMap<String, String>,
        /// Fills the placeholders `{{ ... }}` that stand in the text of the
        /// slide with the data of the document, as in a new presentation.
        /// Left without `slide`, on every slide.
        pub fill: bool,
        /// A new title for the slide.
        pub title: Option<Lines>,
        /// A new subtitle for the slide.
        pub subtitle: Option<Lines>,
        /// New text for the body of the slide: one paragraph per entry.
        pub body: Option<Lines>,
        /// New text for shapes, by the name PowerPoint shows for them in
        /// its selection pane.
        pub texts: BTreeMap<String, Lines>,
        /// New pictures for picture shapes, by the name of the shape: the
        /// name of a file handed over or a `data:` address, or an object
        /// with `src` and `alt`. Place and size of the shape stay.
        pub pictures: BTreeMap<String, NewPicture>,
        /// New data for charts, by the name of their shape. How a chart
        /// looks stays; "Edit data" in PowerPoint shows the new data.
        pub charts: BTreeMap<String, ChartData>,
        /// New rows for tables, by the name of their shape.
        pub tables: BTreeMap<String, TableData>,
        /// Diagrams drawn anew, by the name of their shape: the new source,
        /// or an object with `source` or `replace`.
        pub diagrams: BTreeMap<String, DiagramData>,
        /// Does the change on a new copy of the slide and leaves the slide
        /// itself as it is. The copy stands behind the slide, or where
        /// `after` says.
        pub copy: bool,
        /// Values by name that `fill` can use on this slide besides the
        /// data, such as the entry of a list the slide is copied for.
        pub with: BTreeMap<String, serde_json::Value>,
        /// New speaker notes for the slide; they take the place of the old ones.
        pub notes: Option<Content>,
        /// Comments to add to the slide; those it has stay.
        pub comments: Vec<Comment>,
        /// Whether the slide is skipped when presenting.
        pub hidden: Option<bool>,
        /// How the slide appears, in place of what it has; "none" takes the
        /// transition away. Left without `slide`, on every slide.
        pub transition: Option<Transition>,
        /// Takes the effects off the slide, so that everything is there at
        /// once. Sounds and films then start with a click on them. Left
        /// without `slide`, on every slide.
        pub still: bool,
        /// Effects for shapes the slide holds, by the name PowerPoint shows
        /// for them in its selection pane. They play behind what the slide
        /// plays already, in the order the shapes lie on the slide.
        pub animate: BTreeMap<String, Animate>,
        /// Builds the body of the slide up step by step, as in a new slide:
        /// everything that has no effect yet.
        pub build: Option<EffectSpec>,
        /// Takes the slide out of the presentation.
        pub remove: bool,
        /// Moves the slide behind this slide; 0 moves it to the start.
        pub move_after: Option<u32>,
        /// A new slide. It is laid out with the layouts, colours and fonts
        /// of the file.
        pub add: Option<Box<Slide>>,
        /// The slide behind which a new slide or a copy stands; 0 for the
        /// start. Left out, a new slide is added at the end.
        pub after: Option<u32>,
    }
}

object! {
    /// A presentation.
    pub struct Document {
        /// The version of the format. Must be 1.
        pub kheru: u32,
        /// Information about the presentation.
        pub info: Info,
        /// The language of the text as a code such as "en-US" or "de-DE".
        pub lang: Option<String>,
        /// The size of the slides. "16:9" by default.
        pub size: SlideSize,
        /// The theme: colours and fonts.
        pub theme: ThemeSpec,
        /// The name of a PPTX, POTX or THMX among the files handed over whose
        /// layouts, colours and fonts are used instead of a built-in theme.
        pub template: Option<String>,
        /// Which variant of the design is used, where the template is a
        /// design saved by itself (.thmx): its number, counted from 1.
        pub variant: Option<u32>,
        /// The slide master of the template, or of the file that is changed,
        /// that slides use which name none: the name of its theme or its
        /// number. The first one by default.
        pub master: Option<String>,
        /// The line at the bottom of the slides.
        pub footer: Footer,
        /// What happens when text does not fit its box, unless a box says otherwise.
        pub fit: Fit,
        /// How every slide appears that does not say it for itself.
        pub transition: Option<Transition>,
        /// Icons of your own, by name: they are used like those of Kheru.
        pub icons: OwnIcons,
        /// The slides. Required unless a file is changed with `edit`.
        pub slides: Vec<Slide>,
        /// The name of a PPTX among the files handed over that is changed
        /// instead of making a new presentation. Everything in it stays as
        /// it is, except for what `changes` says.
        pub edit: Option<String>,
        /// The changes to the file named by `edit`, done in their order.
        pub changes: Vec<Change>,
    }
    required(kheru)
}

/// The JSON Schema of a presentation.
pub fn schema() -> Value {
    let mut defs = Defs::default();
    let mut root = object_body::<Document>(&mut defs);
    root.insert(
        "$schema".into(),
        json!("https://json-schema.org/draft/2020-12/schema"),
    );
    root.insert("title".into(), json!("Kheru presentation"));
    // What the data words leave behind is described here: the schema is
    // that of the filled document, and these three only announce it.
    if let Some(Value::Object(properties)) = root.get_mut("properties") {
        properties.insert(
            "data".into(),
            json!({"type": "object", "description": "Values for the placeholders `{{name}}` in the strings of the document. With `data`, `let` or `components` the document is filled first (`each`, `if`, `use`), and this schema describes what comes out. Expanding the document (`expand`) shows it."}),
        );
        properties.insert(
            "let".into(),
            json!({"type": "object", "additionalProperties": {"type": "string"}, "description": "Names for values that are calculated once from the data, such as `{\"total\": \"sum(items.*.price)\"}`."}),
        );
        properties.insert(
            "components".into(),
            json!({"type": "object", "description": "Pieces written once and put in with `{\"type\": \"use\", \"component\": name, \"with\": {...}}`. A component has `content` and may have `params` with their defaults."}),
        );
    }
    root.insert("$defs".into(), Value::Object(defs.into_map()));
    Value::Object(root)
}
